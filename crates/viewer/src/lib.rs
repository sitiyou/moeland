//! Surface and input adapter for the bundled viewers. Embedders can use moeland-scene alone.
mod catalog;
#[cfg(not(target_arch = "wasm32"))]
pub mod mask;
mod menu;
use anyhow::{Context, Result, bail, ensure};
pub use catalog::Catalog;
pub use menu::Controls;
use moeland_scene::{Camera, ModelData, Scene};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy)]
pub struct Capabilities {
    pub can_quit: bool,
    pub builtin_menu: bool,
}

/// UI and pointer coordinates are always logical. Only attachments are scaled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub logical: [u32; 2],
    pub scale: f32,
}
impl Viewport {
    pub fn buffer(self, limit: u32) -> Result<[u32; 2]> {
        ensure!(
            self.scale.is_finite() && self.scale > 0.,
            "invalid pixel ratio"
        );
        let size = self
            .logical
            .map(|v| (v as f64 * self.scale as f64).round() as u32);
        ensure!(
            size.iter().all(|v| (1..=limit).contains(v)),
            "viewport {size:?} outside 1..={limit}"
        );
        Ok(size)
    }
}

pub struct Viewer<'a> {
    surface: wgpu::Surface<'a>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    viewport: Viewport,
    scene: Scene,
    lost: Arc<OnceLock<String>>,
    #[cfg(not(target_arch = "wasm32"))]
    mask: mask::AlphaMask,
    ui: Option<egui_wgpu::Renderer>,
    capabilities: Capabilities,
}

impl<'a> Viewer<'a> {
    pub async fn new(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'a>,
        size: [u32; 2],
        data: ModelData<'_>,
        capabilities: Capabilities,
    ) -> Result<Self> {
        ensure!(!size.contains(&0), "empty viewport");
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .context("no compatible GPU")?;
        let webgl = cfg!(target_arch = "wasm32") && adapter.get_info().backend == wgpu::Backend::Gl;
        let limits = if webgl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::default()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: limits.using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await?;
        let lost = Arc::new(OnceLock::new());
        let signal = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            signal.get_or_init(|| format!("{reason:?} {message}"));
        });
        ensure!(
            size.into_iter().max().unwrap() <= device.limits().max_texture_dimension_2d,
            "viewport exceeds device limits"
        );
        let mut config = surface
            .get_default_config(&adapter, size[0], size[1])
            .context("unsupported surface")?;
        let caps = surface.get_capabilities(&adapter);
        config.format = caps
            .formats
            .into_iter()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .context("no RGBA8/BGRA8 presentation format")?;
        // WebGL 2 uses canvas context alpha and requires the surface default.
        // WebGPU accepts premultiplied alpha despite advertising only opaque.
        if !webgl {
            config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
        }
        #[cfg(not(target_arch = "wasm32"))]
        ensure!(
            caps.alpha_modes.contains(&config.alpha_mode),
            "surface lacks premultiplied alpha"
        );
        #[cfg(not(target_arch = "wasm32"))]
        let mask = {
            ensure!(
                caps.usages.contains(wgpu::TextureUsages::TEXTURE_BINDING),
                "surface cannot be sampled for pointer mask"
            );
            config.usage |= wgpu::TextureUsages::TEXTURE_BINDING;
            mask::AlphaMask::new(&device, size)
        };
        surface.configure(&device, &config);

        let scene = Scene::new(&device, &queue, data)?;
        let ui = capabilities
            .builtin_menu
            .then(|| egui_wgpu::Renderer::new(&device, config.format, Default::default()));
        Ok(Self {
            surface,
            device,
            queue,
            config,
            viewport: Viewport {
                logical: size,
                scale: 1.,
            },
            scene,
            #[cfg(not(target_arch = "wasm32"))]
            mask,
            lost,
            ui,
            capabilities,
        })
    }

    pub fn resize(&mut self, viewport: Viewport) -> Result<()> {
        self.check_device()?;
        let [width, height] = viewport.buffer(self.device.limits().max_texture_dimension_2d)?;
        if (self.config.width, self.config.height) != (width, height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.viewport.logical != viewport.logical {
            self.mask = mask::AlphaMask::new(&self.device, viewport.logical);
        }
        self.viewport = viewport;
        Ok(())
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    pub fn replace(&mut self, data: ModelData<'_>) -> Result<()> {
        self.replace_with(data, |_| Ok(()))
    }

    /// Commit the new scene only after validating model-specific host settings.
    pub fn replace_with(
        &mut self,
        data: ModelData<'_>,
        configure: impl FnOnce(&mut Scene) -> Result<()>,
    ) -> Result<()> {
        self.check_device()?;
        let mut scene = Scene::new(&self.device, &self.queue, data)?;
        configure(&mut scene)?;
        self.scene = scene;
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn gpu(&self) -> (wgpu::Device, wgpu::Queue) {
        (self.device.clone(), self.queue.clone())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn mask_pending(&self) -> bool {
        self.mask.pending()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll_mask(&mut self) -> Result<Option<Vec<[i32; 4]>>> {
        self.mask.poll(&self.device)
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    pub fn check_device(&self) -> Result<()> {
        if let Some(message) = self.lost.get() {
            bail!("GPU device lost: {message}");
        }
        Ok(())
    }

    pub fn into_pose(self) -> moeland_scene::Pose {
        self.scene.into_pose()
    }
    pub fn draw(&mut self, controls: &mut Controls) -> Result<()> {
        self.draw_with_camera(controls, None)
    }

    /// A host that resizes its surface to implement zoom supplies the
    /// remaining camera transform for that surface here.
    pub fn draw_with_camera(
        &mut self,
        controls: &mut Controls,
        camera: Option<Camera>,
    ) -> Result<()> {
        self.check_device()?;
        use wgpu::CurrentSurfaceTexture as Frame;
        let mut acquired = self.surface.get_current_texture();
        if matches!(acquired, Frame::Outdated | Frame::Lost) {
            self.check_device()?;
            self.surface.configure(&self.device, &self.config);
            acquired = self.surface.get_current_texture();
        }
        let (frame, reconfigure) = match acquired {
            Frame::Success(frame) => (frame, false),
            Frame::Suboptimal(frame) => (frame, true),
            Frame::Timeout | Frame::Occluded => bail!("retry frame: {acquired:?}"),
            error => bail!("recreate surface: {error:?}"),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());

        let mut commands = Vec::new();
        let mut overlay = None;
        if let Some(ui) = &mut self.ui {
            let mut paused = self.scene.pose().paused();
            if controls.is_open() && !controls.catalog.is_empty() {
                controls.catalog.sync(&self.scene.pose().selected());
            }
            let output = controls.layout(self.viewport, self.capabilities.can_quit, &mut paused);
            self.scene.pose_mut().set_paused(paused);
            let jobs = controls
                .context()
                .tessellate(output.shapes, output.pixels_per_point);
            let screen = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [self.config.width, self.config.height],
                pixels_per_point: output.pixels_per_point,
            };
            for (id, delta) in &output.textures_delta.set {
                ui.update_texture(&self.device, &self.queue, *id, delta);
            }
            commands = ui.update_buffers(&self.device, &self.queue, &mut encoder, &jobs, &screen);
            overlay = Some((ui, jobs, screen, output.textures_delta.free));
        }
        if controls.hidden {
            encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        } else {
            let camera = camera.unwrap_or_else(|| Camera::centered(controls.zoom()));
            self.scene
                .encode_camera(&mut encoder, &frame.texture, camera)?;
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.mask.encode(&self.device, &mut encoder, &view);
        if let Some((ui, jobs, screen, free)) = overlay {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });

            ui.render(&mut pass.forget_lifetime(), &jobs, &screen);
            for id in free {
                ui.free_texture(&id);
            }
        }
        self.queue
            .submit(commands.into_iter().chain([encoder.finish()]));
        frame.present();
        if reconfigure {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_sizes_round_only_once() {
        for (scale, buffer) in [
            (1., [421, 600]),
            (1.25, [526, 750]),
            (1.5, [632, 900]),
            (2., [842, 1200]),
        ] {
            assert_eq!(
                Viewport {
                    logical: [421, 600],
                    scale
                }
                .buffer(2048)
                .unwrap(),
                buffer
            );
        }
        for scale in [0., -1., f32::NAN, 4.] {
            assert!(
                Viewport {
                    logical: [421, 600],
                    scale
                }
                .buffer(2048)
                .is_err()
            );
        }
    }
}
