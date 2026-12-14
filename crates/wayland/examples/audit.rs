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

type Frame = (Vec<[u8; 4]>, Vec<[i32; 4]>, f64);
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

    fn frame(&mut self, scene: &mut Scene) -> Result<Frame> {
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
        let waited = wait.elapsed().as_secs_f64() * 1000.;
        rx.recv()??;
        let mask = self.mask.poll(&self.device)?.context("missing mask")?;
        let rgba = self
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
                    .copied()
            })
            .collect();
        self.pixels.unmap();
        Ok((rgba, mask, waited))
    }
    fn motions(&mut self, scene: &mut Scene, mut previous: Vec<[u8; 4]>) -> Result<Vec<Value>> {
        let mut records = vec![];
        for cmd in scene.pose().commands().to_owned() {
            let Some(duration) = cmd.duration else {
                continue;
            };
            let mut frames = vec![];
            let count = (duration * 120.).ceil() as u32;
            let mut time = 0;
            for (name, end) in [
                ("before", 0),
                ("first", 0),
                ("middle", count / 2),
                ("last", count.saturating_sub(1)),
                ("after", count + 1),
            ] {
                if name == "first" {
                    scene.pose_mut().play(&cmd.id, 1)?;
                }
                while time < end {
                    let step = (end - time).min(12);
                    scene.pose_mut().advance(step as f64 / 120.)?;
                    time += step;
                }
                let (frame, _, _) = self.frame(scene)?;
                let mut cells = [0u32; 9];
                for (i, (a, b)) in frame.iter().zip(&previous).enumerate() {
                    if a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > 2) {
                        let x = i as u32 % WIDTH;
                        let y = i as u32 / WIDTH;
                        cells[(y * 3 / HEIGHT * 3 + x * 3 / WIDTH) as usize] += 1;
                    }
                }
                let params: std::collections::BTreeMap<_, _> = scene
                    .pose()
                    .parameters()
                    .iter()
                    .map(|p| (&p.id, p.value))
                    .collect();
                frames.push(json!({"sample":name,"tick":time,"pixels":cells,"parameters":params,"parts":scene.pose().part_opacities().collect::<Vec<_>>()}));
                previous = frame;
            }
            records.push(json!({"id":cmd.id,"frames":frames}));
        }
        Ok(records)
    }

    fn interactions(&mut self, scene: &mut Scene, alpha: &[bool]) -> Result<Value> {
        use moeland_scene::{Contact, Zone};
        let mut zones = [0usize; 3];
        for y in (0..HEIGHT).step_by(10) {
            for x in (0..WIDTH).step_by(10) {
                if !alpha[(y * WIDTH + x) as usize] {
                    continue;
                }
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                if let Some((zone, _)) = scene.contact_at(SIZE, 1., p) {
                    let enlarged = scene.contact_at([WIDTH * 3, HEIGHT * 3], 1., p.map(|v| v * 3.));
                    ensure!(
                        enlarged.map(|e| e.0) == Some(zone),
                        "hit changed at 3x {p:?}"
                    );
                    zones[zone as usize] += 1;
                }
            }
        }
        let mut base = scene.pose().clone();
        base.enable_interactions(Default::default(), 42)?;
        *scene.pose_mut() = base.clone();
        for _ in 0..4 {
            scene.pose_mut().advance(0.1)?;
        }
        let (rest, _, _) = self.frame(scene)?;
        let mut changed = vec![];
        for zone in [Zone::Head, Zone::Face, Zone::Body] {
            let p = scene.pose_mut();
            *p = base.clone();
            p.invalidate();
            p.contact(Contact::Tap(zone))?;
            for _ in 0..4 {
                p.advance(0.1)?;
            }
            ensure!(p.interaction().is_some(), "missing reaction");
            let (rgba, _, _) = self.frame(scene)?;
            changed.push(
                rgba.iter()
                    .zip(&rest)
                    .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 4))
                    .count(),
            );
            let p = scene.pose_mut();
            for _ in 0..32 {
                p.advance(0.1)?;
            }
            ensure!(
                p.interaction().is_none()
                    && p.selected().is_empty()
                    && p.parameters()
                        .iter()
                        .all(|p| p.layers.interaction == p.layers.expression),
                "reaction did not finish"
            );
        }
        Ok(json!({"zones":zones,"changed":changed}))
    }

    fn render(&mut self, path: &Path, record: &mut Value) -> Result<()> {
        let start = Instant::now();
        moeland_scene::references(&std::fs::read(path)?)?;
        record["manifest"] = json!(true);
        let files = ModelFiles::read(path)?;
        let mut scene = Scene::new(&self.device, &self.queue, files.data())?;
        record["gpu"] = json!(true);
        record["load_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
        record["clipped_meshes"] = json!(scene.clipped_meshes());
        let (rgba, mask, waited) = self.frame(&mut scene)?;
        record["audit_wait_ms"] = json!(waited);
        let alpha: Vec<_> = rgba.iter().map(|pixel| pixel[3] > 20).collect();

        let opaque = alpha.iter().filter(|&&b| b).count();
        ensure!(opaque > 0, "empty frame");
        record["rendered"] = json!(true);
        record["opaque"] = json!(opaque);
        record["mask"] = compare(&mask, &alpha);
        record["mesh"] = compare(&scene.mesh_bounds(SIZE, 1.), &alpha);
        if std::env::var_os("MOELAND_AUDIT_INTERACTION").is_some() {
            record["interaction"] = self.interactions(&mut scene, &alpha)?;
            *scene.pose_mut() = files.data().pose()?;
            scene.pose_mut().invalidate();
        }
        let pose = scene.pose_mut();
        record["warnings"] = json!(pose.warnings());
        record["physics"] = json!(pose.has_physics());
        record["commands"] = json!(pose.commands().len());
        let mut other = files.data().pose()?;
        let id = pose
            .commands()
            .iter()
            .find(|c| c.kind == "motion")
            .map(|c| c.id.clone());
        for p in [&mut *pose, &mut other] {
            if let Some(id) = &id {
                p.play(id, 1)?;
            }
            p.look_at(0.9, 0.7)?;
        }
        for i in 0..60 {
            if i == 15 {
                pose.look_at(0., 0.)?;
                other.look_at(0., 0.)?;
            }
            pose.advance(1. / 30.)?;
            for _ in 0..4 {
                other.advance(1. / 120.)?;
            }
            for (a, b) in pose.parameters().iter().zip(other.parameters()) {
                ensure!(
                    (a.value - b.value).abs() < 1e-4 && (a.min..=a.max).contains(&a.value),
                    "time mismatch in {} frame {i}",
                    a.id
                );
            }
            ensure!(
                pose.part_opacities().eq(other.part_opacities()),
                "part mismatch"
            );
        }
        record["consistent"] = json!(true);
        if std::env::var_os("MOELAND_AUDIT_MOTIONS").is_some() {
            *scene.pose_mut() = files.data().pose()?;
            record["motions"] = Value::Array(self.motions(&mut scene, rgba)?);
        }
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
