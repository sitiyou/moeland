//! Surface and input adapter for the bundled viewers. Embedders can use moeland-scene alone.
mod menu;
use anyhow::{Context, Result, bail, ensure};
pub use menu::Controls;
use moeland_scene::{ModelData, Scene};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy)]
pub struct Capabilities {
    pub can_quit: bool,
    pub builtin_menu: bool,
}

pub struct Viewer<'a> {
    surface: wgpu::Surface<'a>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    scene: Scene,
    lost: Arc<OnceLock<String>>,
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
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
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
        config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
        // wgpu's web backend accepts premultiplied canvas alpha but only advertises opaque.
        #[cfg(not(target_arch = "wasm32"))]
        ensure!(
            caps.alpha_modes.contains(&config.alpha_mode),
            "surface lacks premultiplied alpha"
        );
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
            scene,
            lost,
            ui,
            capabilities,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let limit = self.device.limits().max_texture_dimension_2d;
        ensure!(
            width > 0 && height > 0 && width <= limit && height <= limit,
            "invalid viewport {width}x{height}"
        );
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        Ok(())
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

    pub fn draw(&mut self, controls: &mut Controls) -> Result<()> {
        self.check_device()?;
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex) => tex,
            error => bail!("acquiring frame: {error:?}"),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());

        let mut commands = Vec::new();
        let mut overlay = None;
        if let Some(ui) = &mut self.ui {
            let mut paused = self.scene.pose().paused();
            let output = controls.layout(
                self.config.width,
                self.config.height,
                self.capabilities.can_quit,
                &mut paused,
            );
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
        self.scene
            .encode(&mut encoder, &frame.texture, controls.zoom())?;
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
        Ok(())
    }
}
