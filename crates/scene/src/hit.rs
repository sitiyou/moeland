//! Use posed geometry in model space, independent of viewport clipping.
use crate::{Scene, Zone, interaction::Behavior};
use anyhow::{Result, ensure};
use ayagami::{
    core::{ArtMesh, BlendFormMap, Item, Model, Param},
    file::ParsedModel,
};
use glam::Vec2;
use std::collections::HashSet;

pub(crate) struct Hits {
    eyes: HashSet<u32>,
    areas: Vec<(u32, Zone)>,
}

impl Hits {
    pub fn new(model: &ParsedModel, b: &Behavior) -> Result<Self> {
        let mut maps = HashSet::new();
        let mut blends = HashSet::new();
        for p in model.params() {
            if b.eyes.iter().any(|id| id == p.id())
                || matches!(
                    p.id(),
                    "ParamEyeOpen"
                        | "ParamEyeLOpen"
                        | "ParamEyeROpen"
                        | "ParamEyeBallX"
                        | "ParamEyeBallY"
                )
            {
                maps.extend(p.param_maps().into_iter().map(|m| m.uid()));
                blends.extend(p.blend_param_maps().into_iter().map(|m| m.uid()));
            }
        }
        let mut eyes = HashSet::new();
        let mut areas = Vec::new();
        for mesh in model.artmeshes() {
            if mesh
                .param_maps()
                .into_iter()
                .any(|m| maps.contains(&m.uid()))
                || mesh.blend_form_maps().is_some_and(|list| {
                    list.into_iter()
                        .any(|m| blends.contains(&m.param_map().uid()))
                })
            {
                eyes.insert(mesh.uid());
            }
            for area in b.areas.iter().filter(|a| a.id == mesh.id()) {
                let zone = match area.name.to_ascii_lowercase().as_str() {
                    "head" | "hair" => Zone::Head,
                    "face" => Zone::Face,
                    _ => Zone::Body,
                };
                areas.push((mesh.uid(), zone));
            }
        }
        for a in &b.areas {
            ensure!(
                model.artmeshes().into_iter().any(|m| m.id() == a.id),
                "missing hit mesh {}",
                a.id
            );
        }
        Ok(Self { eyes, areas })
    }
}

fn inside(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d = (b - a).perp_dot(c - a);
    if d == 0. {
        return false;
    }
    let u = (p - a).perp_dot(c - a) / d;
    let v = (b - a).perp_dot(p - a) / d;
    u >= 0. && v >= 0. && u + v <= 1.
}
impl Scene {
    /// Return the touched zone and estimated head width in logical pixels.
    pub fn contact_at(&mut self, size: [u32; 2], zoom: f32, xy: [f32; 2]) -> Option<(Zone, f32)> {
        if size.contains(&0) || !zoom.is_finite() || zoom <= 0. {
            return None;
        }
        let point = Vec2::from_array(self.model_point(size, zoom, xy));
        let driver = self.renderer.driver();
        let indices = self.model.index_buffer()?;
        let mut lo = Vec2::splat(f32::INFINITY);
        let mut hi = -lo;
        let mut eye_lo = lo;
        let mut eye_hi = hi;
        let mut touched = false;
        let mut zone = None;
        for mesh in self.model.artmeshes() {
            let Some(s) = driver.artmesh_state(mesh.uid()) else {
                continue;
            };
            let area = self.hits.areas.iter().find(|(id, _)| *id == mesh.uid());
            let visible = s.visual.visible && s.visual.opacity > 0.02;
            if !visible && area.is_none() {
                continue;
            }
            let mut a = Vec2::splat(f32::INFINITY);
            let mut b = -a;
            for &v in s.vertices {
                a = a.min(v);
                b = b.max(v);
            }
            if visible {
                lo = lo.min(a);
                hi = hi.max(b);
                if self.hits.eyes.contains(&mesh.uid()) {
                    eye_lo = eye_lo.min(a);
                    eye_hi = eye_hi.max(b);
                }
            }
            if (touched && area.is_none()) || !point.cmpge(a).all() || !point.cmple(b).all() {
                continue;
            }
            let r = mesh.index_range();
            if indices
                .get(r.start as usize..r.end as usize)?
                .as_chunks::<3>()
                .0
                .iter()
                .any(|t| {
                    let v = |i: usize| s.vertices[t[i] as usize];
                    inside(point, v(0), v(1), v(2))
                })
            {
                touched |= visible;
                if let Some((_, z)) = area {
                    zone = Some(*z);
                }
            }
        }
        if !touched {
            return None;
        }
        let height = hi.y - lo.y;
        let (center, w) = if eye_hi.x > eye_lo.x && eye_hi.y - eye_lo.y < height * 0.32 {
            (
                (eye_lo + eye_hi) * 0.5,
                ((eye_hi.x - eye_lo.x) * 1.5).clamp(height * 0.12, height * 0.62),
            )
        } else {
            (
                Vec2::new((lo.x + hi.x) * 0.5, lo.y + height * 0.16),
                height * 0.26,
            )
        };
        let delta = (point - center) / w;
        let zone = zone.unwrap_or(if delta.x.abs() > 0.63 || delta.y > 0.34 {
            Zone::Body
        } else if delta.y < -0.08 {
            Zone::Head
        } else {
            Zone::Face
        });
        let scale = (glam::UVec2::from_array(size).as_vec2() / self.canvas.dimensions)
            .min_element()
            * zoom
            * self.canvas.scale;
        Some((zone, (w * scale).max(1.)))
    }
}
