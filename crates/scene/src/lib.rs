#![recursion_limit = "256"]
//! Ayagami renderer with no windowing, UI, filesystem or scheduling dependencies of its own.
mod assets;
mod hit;
mod interaction;
pub use interaction::{Contact, InteractionSettings, REACTIONS, Zone};
mod motion;
mod physics;
mod playback;
mod pose;
pub use assets::{companions, references};
pub use playback::Command;
pub use pose::{Parameter, Pose};

use anyhow::{Context, Result, ensure};
use ayagami::{
    core::{ArtMesh, CanvasProperties, Item, Model},
    file::ParsedModel,
};
use ayagami_render::{ModelRenderer, RenderColorspace, RenderOptions};
use glam::{Affine2, UVec2, Vec2, vec2};
use std::sync::Arc;

pub struct ModelData<'a> {
    pub bundle: Option<&'a [Vec<u8>]>,
    pub moc: &'a [u8],
    pub textures: &'a [Vec<u8>],
}

impl ModelData<'_> {
    pub fn pose(&self) -> Result<Pose> {
        let mut moc = self.moc;
        let model = ParsedModel::load(&mut moc)?;
        match self.bundle {
            Some(b) => Pose::from_bundle(&model, b),
            None => Pose::from_model(&model),
        }
    }
}

/// Virtual canvas dimensions and displacement from the target centre,
/// in fractions of the target size. Positive displacement moves right/down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub extent: [f32; 2],
    pub offset: [f32; 2],
}

impl Camera {
    pub fn centered(zoom: f32) -> Self {
        Self {
            extent: [zoom; 2],
            offset: [0.; 2],
        }
    }

    fn transform(self, canvas: &CanvasProperties, viewport: Vec2) -> Affine2 {
        let extent = Vec2::from_array(self.extent);
        let fit = (viewport / canvas.dimensions * extent).min_element();
        let ndc = 2. * fit / viewport;
        let offset = (canvas.center - canvas.dimensions * 0.5) * vec2(1., -1.);
        let pan = Vec2::from_array(self.offset) * vec2(2., -2.);
        Affine2::from_translation(offset * ndc + pan) * Affine2::from_scale(canvas.scale * ndc)
    }
}

pub struct Scene {
    renderer: ModelRenderer<ParsedModel, Arc<ParsedModel>>,
    canvas: CanvasProperties,
    hits: hit::Hits,
    model: Arc<ParsedModel>,
    pose: Pose,
    preview: Option<(String, Pose)>,
}

impl Scene {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, data: ModelData<'_>) -> Result<Self> {
        let ModelData {
            mut moc,
            textures,
            bundle,
        } = data;
        assets::texture_budget(textures, device.limits().max_texture_dimension_2d)?;
        let model = ParsedModel::load(&mut moc).context("loading MOC3")?;
        let canvas = model.canvas_properties();
        ensure!(
            canvas.dimensions.is_finite()
                && canvas.dimensions.min_element() > 0.
                && canvas.center.is_finite()
                && canvas.scale.is_finite()
                && canvas.scale > 0.,
            "invalid canvas"
        );
        for mesh in model.artmeshes() {
            ensure!(
                (mesh.texture() as usize) < textures.len(),
                "missing texture {} for {}",
                mesh.texture(),
                mesh.id()
            );
        }
        let pose = match bundle {
            Some(b) => Pose::from_bundle(&model, b)?,
            None => Pose::from_model(&model)?,
        };
        let mut renderer = ModelRenderer::new(device.clone(), queue.clone())?;
        let textures = textures.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let model = Arc::new(model);
        renderer.load_model(model.clone(), &textures)?;

        let hits = hit::Hits::new(&model, &pose.behavior)?;
        Ok(Self {
            hits,
            pose,
            preview: None,
            renderer,
            canvas,
            model,
        })
    }

    pub fn clipped_meshes(&self) -> usize {
        self.model
            .artmeshes()
            .into_iter()
            .filter(|m| m.clips().into_iter().next().is_some())
            .count()
    }

    pub fn into_pose(self) -> Pose {
        self.pose
    }
    pub fn pose(&self) -> &Pose {
        &self.pose
    }
    pub fn pose_mut(&mut self) -> &mut Pose {
        &mut self.pose
    }

    /// Both poses follow the same pointer, even while a preview owns the renderer.
    pub fn look_at(&mut self, x: f32, y: f32) -> Result<()> {
        self.pose.look_at(x, y)?;
        if let Some((_, pose)) = &mut self.preview {
            pose.look_at(x, y)?;
        }
        Ok(())
    }

    /// Preview against an independent clock and physics state. The model,
    /// GPU textures and decoded clips stay shared, and the real pose keeps
    /// its selection, locks and pause state throughout.
    pub fn preview(&mut self, id: Option<&str>) -> Result<bool> {
        if self.preview_id() == id {
            return Ok(false);
        }
        if let Some(id) = id {
            let mut pose = self.pose.clone();
            pose.block_interactions(true);
            pose.set_paused(false);
            pose.play(id, 1)?;
            pose.invalidate();
            self.preview = Some((id.to_owned(), pose));
        } else {
            self.preview = None;
            self.pose.invalidate();
        }
        Ok(true)
    }

    /// Apply a picker selection, continuing a matching preview if still active.
    pub fn choose(&mut self, id: &str) -> Result<()> {
        let trial = self.preview.as_ref().filter(|(current, _)| current == id);
        self.pose.choose(id, trial.map(|(_, pose)| pose))?;
        self.preview(None)?;
        Ok(())
    }

    pub fn clear_choice(&mut self, kind: &str) -> Result<()> {
        self.pose.clear_choice(kind)?;
        self.preview(None)?;
        Ok(())
    }

    pub fn preview_id(&self) -> Option<&str> {
        self.preview.as_ref().map(|(id, _)| id.as_str())
    }

    pub fn advance_preview(&mut self, dt: f64) -> Result<bool> {
        match &mut self.preview {
            Some((_, pose)) => pose.advance(dt),
            None => Ok(false),
        }
    }

    pub fn preview_needs_tick(&self) -> bool {
        self.preview.as_ref().is_some_and(|(_, p)| p.needs_tick())
    }

    pub fn set_parameter(&mut self, id: &str, value: f32) -> Result<()> {
        self.pose.set_parameter(id, value)
    }

    /// Inverse of the render camera, including the canvas origin and the Y flip.
    pub fn model_point(&self, size: [u32; 2], zoom: f32, position: [f32; 2]) -> [f32; 2] {
        let viewport = UVec2::from_array(size).as_vec2();
        let ndc = (Vec2::from_array(position) * 2. / viewport - Vec2::ONE) * vec2(1., -1.);
        (Camera::centered(zoom)
            .transform(&self.canvas, viewport)
            .inverse()
            .transform_point2(ndc)
            * vec2(1., -1.))
        .to_array()
    }

    /// Approximate hit rectangles for the last pose in top-left pixel coordinates.
    /// Texture alpha and clipping masks can make some of these pixels transparent.
    pub fn mesh_bounds(&mut self, size: [u32; 2], zoom: f32) -> Vec<[i32; 4]> {
        let viewport = UVec2::from_array(size).as_vec2();
        let camera = Camera::centered(zoom).transform(&self.canvas, viewport);
        let driver = self.renderer.driver();
        self.model
            .artmeshes()
            .into_iter()
            .filter_map(|mesh| {
                let state = driver.artmesh_state(mesh.uid())?;
                if !state.visual.visible || state.visual.opacity <= 0. {
                    return None;
                }
                let mut lo = viewport;
                let mut hi = Vec2::ZERO;
                for &v in state.vertices {
                    let p = camera.transform_point2(v * vec2(1., -1.));
                    let screen = (Vec2::ONE + p * vec2(1., -1.)) * viewport * 0.5;
                    lo = lo.min(screen);
                    hi = hi.max(screen);
                }
                let a = lo.max(Vec2::ZERO).floor().as_ivec2();
                let b = hi.min(viewport).ceil().as_ivec2();
                (b.x > a.x && b.y > a.y).then_some([a.x, a.y, b.x - a.x, b.y - a.y])
            })
            .collect()
    }

    /// Records one transparent frame. The caller submits the encoder and owns presentation.
    pub fn encode(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        zoom: f32,
    ) -> Result<()> {
        self.encode_camera(encoder, target, Camera::centered(zoom))
    }

    /// Render the confirmed pose at full canvas size without advancing animation
    /// or publishing an unconfirmed picker preview. Submit before the next camera.
    pub fn encode_committed(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
    ) -> Result<()> {
        let Some((id, mut preview)) = self.preview.take() else {
            return self.encode(encoder, target, 1.);
        };
        // Both poses cache deltas against the same Ayagami driver.
        self.pose.invalidate();
        let result = self.encode(encoder, target, 1.);
        preview.invalidate();
        self.preview = Some((id, preview));
        result
    }

    pub fn encode_camera(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        camera: Camera,
    ) -> Result<()> {
        ensure!(
            camera.extent.iter().all(|&v| v.is_finite() && v > 0.)
                && camera.offset.iter().all(|v| v.is_finite()),
            "invalid camera"
        );
        ensure!(
            matches!(
                target.format(),
                wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
            ) && target.sample_count() == 1
                && target
                    .usage()
                    .contains(wgpu::TextureUsages::RENDER_ATTACHMENT),
            "expected a single-sample RGBA8/BGRA8 render attachment"
        );
        let dims = UVec2::new(target.width(), target.height());
        let view = target.create_view(&Default::default());
        let options = RenderOptions {
            transform: camera.transform(&self.canvas, dims.as_vec2()),
            mask_dimensions: dims,
            colorspace: RenderColorspace::SRgb,
        };
        let driver = self.renderer.driver();
        let pose = match &mut self.preview {
            Some((_, preview)) => preview,
            None => &mut self.pose,
        };
        pose.apply(|id, value| Ok(driver.set_param_by_id(id, value)?))?;
        pose.apply_parts(|id, v| Ok(driver.set_part_opacity_by_id(id, v)?))?;
        self.renderer.prepare(encoder, &options);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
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
            self.renderer.render(&mut pass, target.format());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn virtual_canvas_preserves_pixel_scale_when_only_height_is_clipped() {
        let c = CanvasProperties {
            dimensions: vec2(420., 600.),
            center: vec2(210., 300.),
            scale: 1.,
        };
        let target = vec2(840., 900.);
        let camera = Camera {
            extent: [1., 1200. / 900.],
            offset: [0., 0.1],
        };
        let projection = camera.transform(&c, target);
        let pixels = |point| projection.transform_point2(point) * target * vec2(0.5, -0.5);
        assert!(pixels(Vec2::ZERO).abs_diff_eq(vec2(0., 90.), 1e-4));
        assert!(pixels(vec2(50., 50.)).abs_diff_eq(vec2(100., -10.), 1e-4));
    }

    #[test]
    fn tall_canvas_fits_without_stretch() {
        let c = CanvasProperties {
            dimensions: vec2(100., 200.),
            center: vec2(50., 100.),
            scale: 100.,
        };
        let fit = Camera::centered(1.).transform(&c, Vec2::splat(400.));
        assert_eq!(fit.transform_point2(vec2(0.5, 1.)), vec2(0.5, 1.));
    }
}
