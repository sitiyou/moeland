use anyhow::{Context, Result, ensure};
use ayagami::core::{Model, Param};
use glam::Vec2;
use serde::Serialize;

/// A snapshot in model units. A pinned value takes priority over automatic animation.
#[derive(Clone, Debug, Serialize)]
pub struct Parameter {
    pub id: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub value: f32,
    pub pinned: bool,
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
            dirty: false,
        })
    }

    fn update(&mut self, value: f32) -> bool {
        let changed = self.value != value;
        self.dirty |= changed;
        self.value = value;
        changed
    }

    fn gaze_value(&self, direction: Vec2) -> Option<f32> {
        let amount = match self.id.as_str() {
            "ParamAngleX" => direction.x * 0.65,
            "ParamAngleY" => direction.y * 0.65,
            "ParamEyeBallX" => direction.x,
            "ParamEyeBallY" => direction.y,
            _ => return None,
        };
        Some(self.toward(amount).clamp(self.min, self.max))
    }

    fn toward(&self, direction: f32) -> f32 {
        let limit = if direction < 0. { self.min } else { self.max };
        self.default + (limit - self.default) * direction.abs()
    }
}

/// Host-controlled clock and pose. No GPU calls, system clock or event loop.
pub struct Pose {
    parameters: Vec<Parameter>,
    elapsed: f64,
    look: Vec2,
    target: Vec2,
    paused: bool,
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
        Ok(())
    }

    pub fn reset_parameter(&mut self, id: &str) -> Result<()> {
        let p = self.by_id(id)?;
        p.pinned = false;
        p.update(p.default);
        Ok(())
    }

    /// Positive X is right, positive Y is up. Zero returns the gaze to neutral.
    pub fn look_at(&mut self, x: f32, y: f32) -> Result<()> {
        let target = Vec2::new(x, y);
        ensure!(
            target.is_finite() && target.abs().max_element() <= 1.,
            "gaze must be in [-1, 1]"
        );
        self.target = target;
        Ok(())
    }

    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }
    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }

    pub fn needs_tick(&self) -> bool {
        !self.paused
            && self.parameters.iter().any(|p| {
                !p.pinned
                    && p.min < p.max
                    && match p.id.as_str() {
                        "ParamBreath" | "ParamEyeOpen" | "ParamEyeLOpen" | "ParamEyeROpen" => true,
                        _ => p
                            .gaze_value(self.target)
                            .is_some_and(|v| self.look != self.target || v != p.value),
                    }
            })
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
        let dt = seconds.min(0.1);
        self.elapsed += dt;
        self.look = self.look.lerp(self.target, -(-dt * 12.).exp_m1() as f32);
        if self.look.distance_squared(self.target) < 1e-8 {
            self.look = self.target;
        }
        let breath = (0.5 - 0.5 * (self.elapsed * std::f64::consts::TAU / 4.).cos()) as f32;
        let blink = blink_amount(self.elapsed);
        let mut changed = false;
        for p in &mut self.parameters {
            if p.pinned {
                continue;
            }
            let v = match p.id.as_str() {
                "ParamBreath" => p.toward(breath),
                // Converted models use negative eye values for special expressions.
                "ParamEyeOpen" | "ParamEyeLOpen" | "ParamEyeROpen" => {
                    p.default * (1. - blink) + 0_f32.clamp(p.min, p.max) * blink
                }
                _ => match p.gaze_value(self.look) {
                    Some(v) => v,
                    None => continue,
                },
            };
            changed |= p.update(v.clamp(p.min, p.max));
        }
        Ok(changed)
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

fn blink_amount(seconds: f64) -> f32 {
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
