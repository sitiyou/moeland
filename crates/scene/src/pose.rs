use crate::{Command, assets::Manifest, physics::Rig, playback::Playback};
use crate::{
    assets,
    interaction::{Behavior, Contact, InteractionSettings},
};
use anyhow::{Context, Result, ensure};
use ayagami::core::{Model, Param};
use glam::Vec2;
use serde::Serialize;
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Default)]
pub struct Layers {
    pub tracking: f32,
    pub motion: f32,
    pub expression: f32,
    pub interaction: f32,
    pub physics: f32,
}

/// A snapshot in model units. A pinned value takes priority over automatic animation.
#[derive(Clone, Debug, Serialize)]
pub struct Parameter {
    pub id: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub value: f32,
    pub pinned: bool,
    pub layers: Layers,
    #[serde(skip)]
    dirty: bool,
}

impl Parameter {
    pub(crate) fn new(id: String, min: f32, max: f32, default: f32) -> Result<Self> {
        ensure!(
            min.is_finite() && max.is_finite() && (min..=max).contains(&default),
            "invalid bounds or default for {id}"
        );
        Ok(Self {
            id,
            min,
            max,
            default,
            value: default,
            pinned: false,
            layers: Layers {
                tracking: default,
                motion: default,
                expression: default,
                interaction: default,
                physics: default,
            },
            dirty: false,
        })
    }

    fn update(&mut self, value: f32) -> bool {
        let changed = self.value != value;
        self.dirty |= changed;
        self.value = value;
        changed
    }

    fn gaze_value(&self, base: f32, direction: Vec2) -> Option<f32> {
        let amount = match self.id.as_str() {
            "ParamAngleX" => direction.x * 0.65,
            "ParamAngleY" => direction.y * 0.65,
            "ParamBodyAngleX" => direction.x * 0.25,
            "ParamBodyAngleY" => direction.y * 0.25,
            "ParamEyeBallX" => direction.x,
            "ParamEyeBallY" => direction.y,
            _ => return None,
        };
        Some(self.toward(base, amount).clamp(self.min, self.max))
    }

    /// A static expression can specify where to look at rest. Move from
    /// that pose toward the available limit, without adding gaze twice.
    fn follow(&self, base: f32, look: Vec2, blink: f32) -> f32 {
        match self.id.as_str() {
            "ParamEyeOpen" | "ParamEyeLOpen" | "ParamEyeROpen" if base > 0. => {
                // Zero and negative values can select closed or stylized eyes.
                base * (1. - blink) + 0_f32.clamp(self.min, self.max) * blink
            }
            _ => self.gaze_value(base, look).unwrap_or(base),
        }
    }

    pub(crate) fn toward(&self, base: f32, direction: f32) -> f32 {
        let limit = if direction < 0. { self.min } else { self.max };
        base + (limit - base) * direction.abs()
    }
}

/// Host-controlled clock and pose. No GPU calls, system clock or event loop.
#[derive(Clone)]
pub struct Pose {
    parameters: Vec<Parameter>,
    elapsed: f64,
    look: Vec2,
    target: Vec2,
    paused: bool,
    tick: u64,
    playback: Playback,
    pub(crate) behavior: Behavior,
    rig: Option<Rig>,
    values: Vec<f32>,
    parts: Vec<f32>,
}

impl Pose {
    /// Read model metadata without allocating a GPU device or decoding textures.
    pub fn from_model(model: &impl Model) -> Result<Self> {
        let mut ids = std::collections::HashSet::new();
        let mut parameters = Vec::new();
        for p in model.params() {
            let id = p.id().to_string();
            ensure!(ids.insert(id.clone()), "duplicate parameter {id}");
            parameters.push(Parameter::new(id, p.min(), p.max(), p.default())?);
        }
        Ok(Self::new(parameters))
    }

    fn new(parameters: Vec<Parameter>) -> Self {
        Self {
            parameters,
            elapsed: 0.,
            look: Vec2::ZERO,
            target: Vec2::ZERO,
            paused: false,
            tick: 0,
            playback: Playback::default(),
            behavior: Behavior::default(),
            rig: None,
            values: vec![],
            parts: vec![],
        }
    }

    /// The bundle begins with the manifest followed by companions() in order.
    pub fn from_bundle(model: &impl Model, bundle: &[Vec<u8>]) -> Result<Self> {
        let mut pose = Self::from_model(model)?;
        let (manifest, extra) = bundle.split_first().context("missing manifest")?;
        let m = Manifest::load(manifest)?;
        let names = m.companions();
        ensure!(
            names.len() == extra.len(),
            "expected {} companion files",
            names.len()
        );
        let files: std::collections::HashMap<_, _> = names
            .into_iter()
            .zip(extra.iter().map(Vec::as_slice))
            .collect();
        if let Some(path) = &m.file_references.physics {
            pose.rig = Some(
                Rig::load(model, &pose.parameters, files[path]).with_context(|| path.clone())?,
            );
        }
        pose.playback = Playback::load(model, &pose.parameters, &m, &files)?;
        let profile = match &m.file_references.moeland_interaction {
            Some(path) => assets::parse(files[path]).with_context(|| path.clone())?,
            None => Default::default(),
        };
        pose.behavior.load(
            Arc::make_mut(&mut pose.playback.commands).as_mut_slice(),
            profile,
            m.hit_areas,
        )?;
        for id in &pose.behavior.eyes {
            ensure!(
                pose.parameters.iter().any(|p| &p.id == id),
                "unknown eye parameter {id}"
            );
        }
        pose.values = pose.playback.defaults.clone();
        pose.parts = vec![f32::NAN; pose.playback.parts.len()];
        pose.playback.express(&mut pose.values, 0., |_, v| v);
        Ok(pose)
    }
    pub fn enable_interactions(&mut self, settings: InteractionSettings, seed: u32) -> Result<()> {
        self.behavior.enable(settings, seed)
    }
    pub fn interaction_settings(&self) -> InteractionSettings {
        self.behavior.settings
    }
    pub fn block_interactions(&mut self, blocked: bool) {
        self.behavior.block(blocked);
    }
    pub fn interaction(&self) -> Option<&str> {
        self.behavior.state()
    }
    pub fn contact_zone(&self) -> Option<crate::Zone> {
        self.behavior.zone()
    }
    pub fn bindings(&self) -> &std::collections::BTreeMap<String, String> {
        &self.behavior.bindings
    }
    pub fn bind(&mut self, name: &str, id: Option<&str>) -> Result<()> {
        self.behavior.bind(name, id, &self.playback.commands)
    }
    pub fn contact(&mut self, event: Contact) -> Result<()> {
        if self.paused || self.playback.manual_motion() {
            return Ok(());
        }
        self.behavior.contact(event, &self.playback.commands)
    }
    pub fn commands(&self) -> &[Command] {
        &self.playback.commands
    }
    pub fn selected(&self) -> Vec<&str> {
        self.playback.selected()
    }
    pub fn warnings(&self) -> &[String] {
        &self.playback.warnings
    }
    pub fn has_physics(&self) -> bool {
        self.rig.is_some()
    }
    pub fn play(&mut self, id: &str, priority: u32) -> Result<()> {
        self.playback.play(id, priority)?;
        self.sample(0.)
    }
    pub(crate) fn choose(&mut self, id: &str, preview: Option<&Self>) -> Result<()> {
        self.playback
            .choose(id, preview.map(|p| &p.playback), self.paused)?;
        self.sample(0.)
    }

    pub(crate) fn clear_choice(&mut self, kind: &str) -> Result<()> {
        self.playback.clear_choice(kind, self.paused)?;
        self.sample(0.)
    }

    pub fn stop(&mut self, kind: &str) -> Result<()> {
        self.playback.stop(kind)?;
        self.sample(0.)
    }
    pub fn part_opacities(&self) -> impl Iterator<Item = (&str, f32)> {
        self.playback
            .parts
            .iter()
            .map(String::as_str)
            .zip(self.values.iter().skip(self.parameters.len()).copied())
    }
    pub(crate) fn apply_parts(
        &mut self,
        mut set: impl FnMut(&str, f32) -> Result<()>,
    ) -> Result<()> {
        for (i, (id, old)) in self.playback.parts.iter().zip(&mut self.parts).enumerate() {
            let value = self.values[self.parameters.len() + i];
            if *old != value {
                set(id, value)?;
                *old = value;
            }
        }
        Ok(())
    }

    pub fn invalidate(&mut self) {
        self.parts.fill(f32::NAN);
        for p in &mut self.parameters {
            p.dirty = true;
        }
    }
    pub fn parameters(&self) -> &[Parameter] {
        &self.parameters
    }

    fn by_id(&mut self, id: &str) -> Result<&mut Parameter> {
        self.parameters
            .iter_mut()
            .find(|p| p.id == id)
            .with_context(|| format!("unknown parameter {id}"))
    }

    pub fn set_parameter(&mut self, id: &str, value: f32) -> Result<()> {
        let p = self.by_id(id)?;
        ensure!(
            (p.min..=p.max).contains(&value),
            "{id} expects {}..={}, got {value}",
            p.min,
            p.max
        );
        p.pinned = true;
        p.update(value);
        if let Some(rig) = &mut self.rig {
            rig.wake();
        }
        Ok(())
    }

    pub fn reset_parameter(&mut self, id: &str) -> Result<()> {
        let p = self.by_id(id)?;
        p.pinned = false;
        p.update(p.default);
        p.layers.tracking = p.default;
        if let Some(rig) = &mut self.rig {
            rig.wake();
        }
        Ok(())
    }

    /// Positive X is right, positive Y is up. Zero returns the gaze to neutral.
    pub fn look_at(&mut self, x: f32, y: f32) -> Result<()> {
        let target = Vec2::new(x, y);
        ensure!(
            target.is_finite() && target.abs().max_element() <= 1.,
            "gaze must be in [-1, 1]"
        );
        if !self.paused && !self.playback.manual_motion() {
            self.behavior.pointer(target, &self.playback.commands);
        }
        self.target = target;
        Ok(())
    }

    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn set_paused(&mut self, paused: bool) {
        if paused && !self.paused {
            self.behavior.cancel();
        }
        self.paused = paused;
    }
    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }

    pub fn tracks_cursor(&self) -> bool {
        self.behavior.settings.gaze
            && self.parameters.iter().any(|p| {
                !p.pinned && p.min < p.max && p.gaze_value(p.default, Vec2::ZERO).is_some()
            })
    }

    fn gaze_target(&self) -> Vec2 {
        if self.behavior.settings.gaze {
            self.target
        } else {
            Vec2::ZERO
        }
    }
    pub fn needs_tick(&self) -> bool {
        !self.paused
            && (self.behavior.active()
                || self.playback.active()
                || self.rig.as_ref().is_some_and(Rig::active)
                || self.parameters.iter().any(|p| {
                    !p.pinned
                        && p.min < p.max
                        && match p.id.as_str() {
                            "ParamBreath" | "ParamEyeOpen" | "ParamEyeLOpen" | "ParamEyeROpen" => {
                                true
                            }
                            _ => p
                                .gaze_value(p.default, self.gaze_target())
                                .is_some_and(|v| {
                                    self.look != self.gaze_target() || v != p.layers.tracking
                                }),
                        }
                }))
    }

    /// Returns whether automatic parameters changed. Ignore suspended time beyond 100 ms.
    pub fn advance(&mut self, seconds: f64) -> Result<bool> {
        ensure!(
            seconds.is_finite() && seconds >= 0.,
            "expected finite nonnegative seconds"
        );
        if self.paused || seconds == 0. {
            return Ok(false);
        }
        self.elapsed += seconds.min(0.1);
        let until = (self.elapsed * 120. + 1e-8).floor() as u64;
        let mut changed = false;
        while self.tick < until {
            self.tick += 1;
            self.sample(1. / 120.)?;
            changed |= self.parameters.iter().any(|p| p.dirty)
                || self
                    .parts
                    .iter()
                    .zip(self.values.iter().skip(self.parameters.len()))
                    .any(|(a, b)| a != b);
        }
        Ok(changed)
    }

    fn sample(&mut self, dt: f32) -> Result<()> {
        let target = self.gaze_target();
        self.look = self.look.lerp(target, -(-dt * 12.).exp_m1());
        if self.look.distance_squared(target) < 1e-8 {
            self.look = target;
        }
        let t = self.tick as f64 / 120.;
        let breath = (0.5 - 0.5 * (t * std::f64::consts::TAU / 4.).cos()) as f32;
        let blink = self.behavior.blink(dt, blink_amount(t));
        self.values.clone_from(&self.playback.defaults);
        if self.values.is_empty() {
            self.values.resize(self.parameters.len(), 0.);
        }
        for (p, v) in self.parameters.iter_mut().zip(&mut self.values) {
            *v = if p.id == "ParamBreath" {
                p.toward(p.default, breath)
            } else {
                p.follow(p.default, self.look, blink)
            };
            p.layers.tracking = *v;
        }
        self.playback.animate(&mut self.values, dt);
        for (p, &v) in self.parameters.iter_mut().zip(&self.values) {
            p.layers.motion = v
        }
        self.playback.express(&mut self.values, dt, |idx, base| {
            self.parameters[idx].follow(base, self.look, blink)
        });
        for (p, v) in self.parameters.iter_mut().zip(&mut self.values) {
            *v = v.clamp(p.min, p.max);
            p.layers.expression = *v;
        }
        self.behavior
            .step(dt, &self.playback, &self.parameters, &mut self.values);
        for (p, v) in self.parameters.iter_mut().zip(&mut self.values) {
            *v = v.clamp(p.min, p.max);
            p.layers.interaction = *v;
        }
        if let Some(rig) = &mut self.rig {
            rig.step(&self.parameters, &mut self.values, dt)?;
        }
        for (p, &v) in self.parameters.iter_mut().zip(&self.values) {
            ensure!(v.is_finite(), "nonfinite {} output", p.id);
            p.layers.physics = v;
            if !p.pinned {
                p.update(v.clamp(p.min, p.max));
            }
        }
        Ok(())
    }

    pub(crate) fn apply(&mut self, mut set: impl FnMut(&str, f32) -> Result<()>) -> Result<()> {
        for p in &mut self.parameters {
            if p.dirty {
                set(&p.id, p.value)?;
                p.dirty = false;
            }
        }
        Ok(())
    }
}

pub(crate) fn blink_amount(seconds: f64) -> f32 {
    let t = seconds % 4.3 - 3.0;
    let x = if t < 0.09 {
        t / 0.09
    } else {
        (0.26 - t) / 0.14
    };
    let x = x.clamp(0., 1.) as f32;
    x * x * (3. - 2. * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Pose {
        Pose::new(vec![
            Parameter::new("ParamAngleY".into(), -15., 30., 0.).unwrap(),
            Parameter::new("ParamEyeOpen".into(), -4., 2., 1.).unwrap(),
            Parameter::new("ParamBreath".into(), 0., 1., 0.).unwrap(),
        ])
    }

    #[test]
    fn gaze_uses_remaining_range_from_the_expression_pose() {
        let eye = Parameter::new("ParamEyeBallX".into(), -1., 1., 0.).unwrap();
        assert_eq!(eye.follow(0.5, Vec2::ZERO, 0.), 0.5);
        assert_eq!(eye.follow(0.5, Vec2::new(0.5, 0.), 0.), 0.75);
        assert_eq!(eye.follow(0.5, Vec2::new(-0.5, 0.), 0.), -0.25);
        assert_eq!(eye.follow(-1., Vec2::X, 0.), 1.);
        let pose = sample();
        let head = &pose.parameters()[0];
        assert_eq!(head.follow(-10., Vec2::Y, 0.), 16.);
        assert_eq!(head.follow(-10., -Vec2::Y, 0.), -13.25);
    }

    #[test]
    fn blink_respects_expression_openness_and_special_eyes() {
        let pose = sample();
        let eye = &pose.parameters()[1];
        assert_eq!(eye.follow(0.5, Vec2::X, 0.5), 0.25);
        assert_eq!(eye.follow(0.5, Vec2::X, 1.), 0.);
        assert_eq!(eye.follow(0., Vec2::Y, 0.), 0.);
        assert_eq!(eye.follow(-1., Vec2::Y, 1.), -1.);
    }

    #[test]
    fn equal_time_at_different_rates() {
        for hz in [30, 60, 120] {
            let mut pose = sample();
            pose.look_at(0., 1.).unwrap();
            for _ in 0..hz / 10 {
                pose.advance(1. / hz as f64).unwrap();
            }
            let expected = 19.5 * (1. - (-1.2_f32).exp());
            assert!((pose.parameters()[0].value - expected).abs() < 0.0001);
            for _ in 0..hz * 3 {
                pose.advance(1. / hz as f64).unwrap();
            }
            assert_eq!(pose.parameters()[1].value, 0.);
            assert!((pose.parameters()[2].value - 0.421783).abs() < 0.0001);
        }
    }

    #[test]
    fn manual_override_pause_and_long_frame() {
        let mut pose = sample();
        pose.set_parameter("ParamAngleY", 5.).unwrap();
        pose.look_at(0., -1.).unwrap();
        pose.set_paused(true);
        assert!(!pose.needs_tick());
        assert!(!pose.advance(5.).unwrap());
        assert_eq!(pose.elapsed(), 0.);
        pose.set_paused(false);
        assert!(pose.advance(20.).unwrap());
        assert_eq!(pose.elapsed(), 0.1);
        assert_eq!(pose.parameters()[0].value, 5.);
        pose.reset_parameter("ParamAngleY").unwrap();
        assert_eq!(pose.parameters()[0].value, 0.);
        pose.advance(0.1).unwrap();
        assert!(pose.parameters()[0].value < 0.);
    }

    #[test]
    fn invalid_input_does_not_mutate_pose() {
        let mut pose = sample();
        for value in [f32::INFINITY, f32::NAN, -20., 31.] {
            assert!(pose.set_parameter("ParamAngleY", value).is_err());
            assert!(pose.look_at(value, 0.).is_err());
        }
        assert!(pose.set_parameter("Unknown", 0.).is_err());
        assert!(pose.advance(-1.).is_err());
        assert!(pose.advance(f64::NAN).is_err());
        assert_eq!(pose.elapsed(), 0.);
        assert!(!pose.parameters()[0].pinned);
    }

    #[test]
    fn static_pose_stops_requesting_frames() {
        let mut pose = Pose::new(vec![
            Parameter::new("ParamEyeBallX".into(), -1., 1., 0.).unwrap(),
        ]);
        assert!(!pose.needs_tick());
        pose.look_at(1., 0.).unwrap();
        assert!(pose.needs_tick());
        for _ in 0..60 {
            pose.advance(1. / 60.).unwrap();
        }
        assert!(!pose.needs_tick());
        assert_eq!(pose.parameters()[0].value, 1.);
        pose.set_parameter("ParamEyeBallX", -0.75).unwrap();
        assert!(!pose.needs_tick());
        pose.reset_parameter("ParamEyeBallX").unwrap();
        assert!(pose.needs_tick());
        assert!(pose.advance(0.01).unwrap());
        assert_eq!(pose.parameters()[0].value, 1.);
    }
}
