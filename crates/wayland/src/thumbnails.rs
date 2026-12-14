//! At most one visible card is in flight. Scrolling never queues a backlog.
use crate::library::Library;
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, ImageReader, RgbaImage};
use moeland::{ModelFiles, asset_path};
use moeland_scene::{Scene, companions, references};
use moeland_viewer::{Controls, Viewer};
use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::mpsc,
    thread::{self, JoinHandle},
};

const WIDTH: u32 = 256;
const HEIGHT: u32 = 384;

#[derive(Default)]
pub struct Thumbnails {
    job: Option<(String, JoinHandle<Result<RgbaImage>>)>,
    stale: bool,
}

impl Thumbnails {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    // On refresh, finish the outstanding job but never display its old pixels.
    pub fn invalidate(&mut self) {
        self.stale = self.busy();
    }

    pub fn update(
        &mut self,
        library: &Library,
        viewer: &Viewer,
        controls: &mut Controls,
    ) -> Result<bool> {
        let mut repaint = false;
        if let Some((_, job)) = &self.job {
            if !job.is_finished() {
                return Ok(false);
            }
            let (id, job) = self.job.take().unwrap();
            let result = job
                .join()
                .map_err(|_| anyhow::anyhow!("thumbnail worker panicked for {id}"))?;
            if let Err(error) = &result {
                eprintln!("thumbnail {id}: {error:#}");
            }
            if !std::mem::take(&mut self.stale) && controls.missing_thumbnail() == Some(id.as_str())
            {
                controls.set_thumbnail(
                    id,
                    result.as_ref().ok().map(|img| {
                        (
                            [img.width() as usize, img.height() as usize],
                            img.as_raw().as_slice(),
                        )
                    }),
                );
                repaint = true;
            }
        }
        if let Some(id) = controls.missing_thumbnail() {
            let path = library
                .models
                .get(id)
                .context("unindexed thumbnail")?
                .clone();
            let (device, queue) = viewer.gpu();
            let job = thread::Builder::new()
                .name("moeland-thumbnail".into())
                .spawn(move || thumbnail(&path, &device, &queue))?;
            self.job = Some((id.to_owned(), job));
        }
        Ok(repaint)
    }
}

fn cache_file(path: &Path) -> Result<PathBuf> {
    let base = match env::var_os("XDG_CACHE_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env::var_os("HOME").context("HOME required")?).join(".cache"),
    };
    let root = path.parent().context("missing model directory")?;
    ensure!(
        path.metadata()?.len() <= 8 * 1024 * 1024,
        "manifest exceeds 8 MiB"
    );
    let manifest = fs::read(path)?;
    let mut key = DefaultHasher::new();
    path.hash(&mut key);
    manifest.hash(&mut key);
    for name in references(&manifest)?
        .into_iter()
        .chain(companions(&manifest)?)
    {
        let file = asset_path(root, &name)?;
        let meta = file.metadata()?;
        ensure!(meta.is_file(), "invalid asset {name}");
        file.hash(&mut key);
        meta.len().hash(&mut key);
        meta.modified()?.hash(&mut key);
    }
    Ok(base
        .join("moeland/previews")
        .join(format!("{:016x}.png", key.finish())))
}

fn thumbnail(path: &Path, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<RgbaImage> {
    let cache = cache_file(path)?;
    if cache.try_exists()? {
        let mut reader = ImageReader::open(&cache)?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(WIDTH);
        limits.max_image_height = Some(HEIGHT);
        reader.limits(limits);
        return Ok(reader
            .decode()
            .with_context(|| cache.display().to_string())?
            .into_rgba8());
    }

    let files = ModelFiles::read(path)?;
    let mut scene = Scene::new(device, queue, files.data())?;
    drop(files);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Model library preview"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let pixels = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (WIDTH * HEIGHT * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    scene.encode(&mut encoder, &target, 1.)?;
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &pixels,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: None,
            },
        },
        target.size(),
    );
    let (tx, rx) = mpsc::channel();
    encoder.map_buffer_on_submit(&pixels, wgpu::MapMode::Read, .., move |result| {
        let _ = tx.send(result);
    });
    let submission = queue.submit([encoder.finish()]);
    device.poll(wgpu::PollType::Wait {
        submission_index: Some(submission),
        timeout: None,
    })?;
    rx.recv()??;
    let rgba = pixels.slice(..).get_mapped_range().to_vec();
    pixels.unmap();
    let frame = RgbaImage::from_raw(WIDTH, HEIGHT, rgba).context("invalid preview size")?;
    let image = crop(frame)?;
    fs::create_dir_all(cache.parent().unwrap())?;
    let tmp = cache.with_extension(format!("{}.tmp", std::process::id()));
    image.save_with_format(&tmp, ImageFormat::Png)?;
    fs::rename(tmp, cache)?;
    Ok(image)
}

// The renderer emits premultiplied RGBA. PNG and egui's image loader expect straight alpha.
fn crop(mut frame: RgbaImage) -> Result<RgbaImage> {
    let (mut left, mut top) = frame.dimensions();
    let (mut right, mut bottom) = (0, 0);
    for (x, y, pixel) in frame.enumerate_pixels_mut() {
        let alpha = pixel[3] as u16;
        if alpha > 20 {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
        if (1..255).contains(&alpha) {
            for channel in &mut pixel.0[..3] {
                *channel = ((*channel as u16 * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    ensure!(right > left && bottom > top, "empty model preview");
    Ok(image::imageops::crop_imm(&frame, left, top, right - left, bottom - top).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crop_visible_bounds_and_convert_alpha() {
        let mut image = RgbaImage::new(8, 8);
        assert!(crop(image.clone()).is_err());
        image.put_pixel(2, 1, image::Rgba([64, 32, 0, 128]));
        image.put_pixel(4, 6, image::Rgba([255; 4]));
        let result = crop(image).unwrap();
        assert_eq!(result.dimensions(), (3, 6));
        assert_eq!(result[(0, 0)].0, [128, 64, 0, 128]);
        assert_eq!(result[(2, 5)].0, [255; 4]);
    }
}
