use crate::{Parameter, assets};
use anyhow::{Context, Result, ensure};
use ayagami::{
    core::Model,
    meta::Physics3,
    physics::{PhysicsEngine, PhysicsOptions},
    pose::{Key, Pose},
};

#[derive(Clone)]
pub(crate) struct Rig {
    engine: PhysicsEngine,
    state: Pose,
    outputs: Vec<usize>,
    quiet: f32,
}

impl Rig {
    pub fn load(model: &impl Model, params: &[Parameter], bytes: &[u8]) -> Result<Self> {
        let config: Physics3 = assets::parse(bytes)?;
        ensure!(
            config.version == 3 && config.meta.fps.is_none_or(|f| (1.0..=1000.).contains(&f)),
            "invalid physics version or rate"
        );
        let mut state = Pose::new(model);
        // Ayagami 0.2 supports X and Angle inputs and angular outputs.
        let raw: serde_json::Value = assets::parse(bytes)?;
        for (i, s) in config.physics_settings.iter().enumerate() {
            for input in &s.input {
                let id = &input.source.id;
                let p = params
                    .iter()
                    .find(|p| p.id == *id)
                    .with_context(|| format!("unknown physics source {id}"))?;
                ensure!(p.min < p.max, "constant physics input {id}");
            }
            for (j, o) in s.output.iter().enumerate() {
                ensure!(
                    raw["PhysicsSettings"][i]["Output"][j]["Type"] == "Angle",
                    "unsupported physics output in {}",
                    s.id
                );
                ensure!(
                    o.vertex_index > 0 && (o.vertex_index as usize) < s.vertices.len(),
                    "invalid vertex index in {}",
                    s.id
                );
                ensure!(
                    state.has_key(&Key::param(&o.destination.id)),
                    "unknown physics output {}",
                    o.destination.id
                );
            }
        }
        state.populate(1.);
        let mut engine = PhysicsEngine::new(config, PhysicsOptions::compatible(None));
        engine.settle(&state);
        let outputs = params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                engine
                    .output_key_set()
                    .contains(&Key::from_param(p.id.clone()))
                    .then_some(i)
            })
            .collect();
        Ok(Self {
            engine,
            state,
            outputs,
            quiet: 0.,
        })
    }
    pub fn active(&self) -> bool {
        self.quiet < 0.5
    }
    pub fn wake(&mut self) {
        self.quiet = 0.
    }
    pub fn step(&mut self, params: &[Parameter], values: &mut [f32], dt: f32) -> Result<()> {
        if dt == 0. {
            for &i in &self.outputs {
                values[i] = params[i].layers.physics;
            }
            return Ok(());
        }
        for (p, &v) in params.iter().zip(values.iter()) {
            self.state
                .set(&Key::param(&p.id), if p.pinned { p.value } else { v });
        }
        self.engine.update(&mut self.state, dt);
        self.quiet += dt;
        for &i in &self.outputs {
            let p = &params[i];
            let v = self
                .state
                .get_flattened(&Key::param(&p.id))
                .context("missing physics value")?;
            ensure!(v.is_finite(), "invalid physics value for {}", p.id);
            if !p.pinned && (p.value - v).abs() > 1e-5 {
                self.quiet = 0.;
            }
            values[i] = v;
        }
        Ok(())
    }
}
