//! Render without a window. Read full alpha only for measurement, never in the desktop loop.
use anyhow::{Context, Result, ensure};
use moeland::ModelFiles;
use moeland_scene::Scene;
use moeland_viewer::mask::AlphaMask;
use serde_json::{Value, json};
use std::{path::Path, sync::mpsc, time::Instant};
use wgpu::{BufferUsages as B, TextureUsages as T};

const WIDTH: u32 = 420;
const HEIGHT: u32 = 600;
const STRIDE: u32 = (WIDTH * 4).next_multiple_of(256);
const SIZE: [u32; 2] = [WIDTH, HEIGHT];

struct Audit {
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: wgpu::Texture,
    mask: AlphaMask,
    pixels: wgpu::Buffer,
}

fn compare(rectangles: &[[i32; 4]], alpha: &[bool]) -> Value {
    let mut seen = vec![false; alpha.len()];
    for &[x, y, w, h] in rectangles {
        for row in y..y + h {
            let start = (row * WIDTH as i32 + x) as usize;
            seen[start..start + w as usize].fill(true);
        }
    }
    let mut missed = 0;
    let mut blocked = 0;
    for (&hit, &opaque) in seen.iter().zip(alpha) {
        if hit && !opaque {
            blocked += 1;
        }
        if !hit && opaque {
            missed += 1;
        }
    }
    json!({"missed":missed,"blocked":blocked,"rectangles":rectangles.len()})
}

impl Audit {
    async fn new() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = instance.request_adapter(&Default::default()).await?;
        eprintln!("adapter {:?}", adapter.get_info());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await?;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: T::RENDER_ATTACHMENT | T::TEXTURE_BINDING | T::COPY_SRC,
            view_formats: &[],
        });
        let pixels = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (STRIDE * HEIGHT) as u64,
            usage: B::COPY_DST | B::MAP_READ,
            mapped_at_creation: false,
        });
        let mask = AlphaMask::new(&device, SIZE);
        Ok(Self {
            device,
            queue,
            mask,
            target,
            pixels,
        })
    }

    fn render(&mut self, path: &Path, record: &mut Value) -> Result<()> {
        let start = Instant::now();
        let files = ModelFiles::read(path)?;
        record["manifest"] = json!(true);
        let mut scene = Scene::new(&self.device, &self.queue, files.data())?;
        record["gpu"] = json!(true);
        record["load_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        scene.encode(&mut encoder, &self.target, 1.)?;
        self.mask.encode(
            &self.device,
            &mut encoder,
            &self.target.create_view(&Default::default()),
        );
        encoder.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.pixels,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(STRIDE),
                    rows_per_image: None,
                },
            },
            self.target.size(),
        );
        let (tx, rx) = mpsc::channel();
        encoder.map_buffer_on_submit(&self.pixels, wgpu::MapMode::Read, .., move |status| {
            let _ = tx.send(status);
        });
        self.queue.submit([encoder.finish()]);
        let wait = Instant::now();
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        record["audit_wait_ms"] = json!(wait.elapsed().as_secs_f64() * 1000.);
        rx.recv()??;
        let mask = self.mask.poll(&self.device)?.context("missing mask")?;
        let alpha: Vec<bool> = self
            .pixels
            .slice(..)
            .get_mapped_range()
            .as_chunks::<{ STRIDE as usize }>()
            .0
            .iter()
            .flat_map(|row| {
                row[..(WIDTH * 4) as usize]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|rgba| rgba[3] > 20)
            })
            .collect();
        self.pixels.unmap();
        let opaque = alpha.iter().filter(|&&b| b).count();
        ensure!(opaque > 0, "empty frame");
        record["rendered"] = json!(true);
        record["opaque"] = json!(opaque);
        record["mask"] = compare(&mask, &alpha);
        record["mesh"] = compare(&scene.mesh_bounds(SIZE, 1.), &alpha);
        Ok(())
    }
}

fn main() -> Result<()> {
    let mut audit = pollster::block_on(Audit::new())?;
    let mut errors = 0;
    let mut count = 0;
    for arg in std::env::args_os().skip(1) {
        let path = Path::new(&arg);
        let mut record = json!({"model":path.file_name().and_then(|s|s.to_str()),"manifest":false,"gpu":false,"rendered":false});
        if let Err(e) = audit.render(path, &mut record) {
            errors += 1;
            record["error"] = json!(format!("{e:#}"));
        }
        println!("{record}");
        count += 1;
    }
    ensure!(
        count > 0 && errors == 0,
        "{errors} failures, {count} models"
    );
    Ok(())
}
