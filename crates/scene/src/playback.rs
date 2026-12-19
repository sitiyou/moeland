use crate::{
    Parameter,
    assets::{self, Manifest},
    motion::{Motion, Target, Track},
};
use anyhow::{Context, Result, bail, ensure};
use ayagami::core::{Model, Part};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

#[derive(Serialize, Clone, Debug)]
pub struct Command {
    pub id: String,
    pub label: String,
    pub kind: &'static str,
    pub duration: Option<f32>,
    pub looping: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Expression {
    parameters: Vec<Operation>,
    fade_in_time: Option<f32>,
    fade_out_time: Option<f32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Operation {
    id: String,
    value: f32,
    #[serde(default)]
    blend: Blend,
}
#[derive(Deserialize, Default, Clone, Copy)]
enum Blend {
    #[default]
    Add,
    Multiply,
    Overwrite,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Groups {
    groups: Vec<Vec<Member>>,
    fade_in_time: Option<f32>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Member {
    id: String,
    #[serde(default)]
    link: Vec<String>,
}
#[derive(Clone)]
struct Slot {
    index: usize,
    links: Vec<usize>,
}
#[derive(Clone)]
struct Exclusive {
    members: Vec<Slot>,
    selected: usize,
    from: usize,
    age: f32,
    fade: f32,
}
#[derive(Clone)]
struct Channel {
    index: usize,
    track: Arc<Track>,
    blend: Blend,
    fade_in: f32,
    fade_out: f32,
}
#[derive(Clone)]
enum Content {
    Motion(Vec<Channel>),
    Expression(Vec<(usize, Blend, f32)>),
    Outfit(usize, usize),
}
#[derive(Clone)]
struct Clip {
    content: Content,
    fade_in: f32,
    fade_out: f32,
}
#[derive(Default, Clone)]
struct Layer {
    selected: Option<usize>,
    age: f64,
    priority: u32,
    // Snapshot the previous layer's affine transform. This also handles
    // interruption half way through a mix without freezing lower layers.
    initial: Vec<[f32; 2]>,
    current: Vec<[f32; 2]>,
    release: f32,
}
const IDENTITY: [f32; 2] = [1., 0.];
fn weight(t: f32, fade: f32) -> f32 {
    if fade <= 0. {
        return 1.;
    }
    0.5 - 0.5 * (std::f32::consts::PI * (t / fade).clamp(0., 1.)).cos()
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn transform(op: Blend, v: f32) -> [f32; 2] {
    match op {
        Blend::Add => [1., v],
        Blend::Overwrite => [0., v],
        Blend::Multiply => [v, 0.],
    }
}
impl Layer {
    fn start(&mut self, id: Option<usize>, priority: u32, clips: &[Clip]) -> Result<()> {
        ensure!(priority >= self.priority, "lower playback priority");
        if self.selected == id
            && id.is_some_and(|i| !matches!(clips[i].content, Content::Motion(_)))
        {
            return Ok(());
        }
        self.initial.clone_from(&self.current);
        self.release = self.selected.map_or(0., |i| clips[i].fade_out);
        self.selected = id;
        self.age = 0.;
        self.priority = if id.is_some() { priority } else { 0 };
        Ok(())
    }
    fn update(
        &mut self,
        values: &mut [f32],
        dt: f32,
        clips: &[Clip],
        commands: &[Command],
        expression_base: impl Fn(usize, f32) -> f32,
    ) {
        self.age += dt as f64;
        let age = self.age as f32;
        let k = weight(age, self.release);
        for (out, start) in self.current.iter_mut().zip(&self.initial) {
            *out = [mix(start[0], 1., k), mix(start[1], 0., k)]
        }
        if let Some(i) = self.selected {
            let clip = &clips[i];
            let mut apply = |index: usize, to: [f32; 2], alpha: f32| {
                let v = &mut self.current[index];
                for j in 0..2 {
                    // For an interrupted channel, interpolate directly from the
                    // previous transform. Unused channels fade back independently.
                    v[j] = mix(self.initial[index][j], to[j], alpha)
                }
            };
            match &clip.content {
                Content::Motion(curves) => {
                    let d = commands[i].duration.unwrap();
                    let looping = commands[i].looping;
                    let time = if looping { age % d } else { age.min(d) };
                    for c in curves {
                        let fade = if looping {
                            1.
                        } else {
                            weight(d - time, c.fade_out)
                        };
                        apply(
                            c.index,
                            {
                                let [scale, offset] = transform(c.blend, c.track.sample(time));
                                [mix(1., scale, fade), offset * fade]
                            },
                            weight(age, c.fade_in),
                        );
                    }
                    if !looping && age >= d {
                        self.selected = None;
                        self.priority = 0;
                        self.initial.fill(IDENTITY);
                    }
                }
                Content::Expression(ops) => {
                    for &(idx, blend, v) in ops {
                        // Add and Multiply already operate on the live value.
                        // Only a replacement needs its own tracked target.
                        let target = match blend {
                            Blend::Overwrite => expression_base(idx, v),
                            Blend::Add | Blend::Multiply => v,
                        };
                        apply(idx, transform(blend, target), weight(age, clip.fade_in));
                    }
                }
                Content::Outfit(..) => unreachable!(),
            }
        }
        for (value, [scale, offset]) in values.iter_mut().zip(&self.current) {
            *value = *value * scale + offset
        }
    }
    fn init(size: usize) -> Self {
        Self {
            initial: vec![IDENTITY; size],
            current: vec![IDENTITY; size],
            ..Default::default()
        }
    }
}
#[derive(Default, Clone)]
pub(crate) struct Playback {
    pub commands: Arc<Vec<Command>>,
    pub warnings: Vec<String>,
    clips: Arc<Vec<Clip>>,
    motion: Layer,
    expression: Layer,
    outfit: Option<(usize, usize)>,
    pub parts: Vec<String>,
    pub defaults: Vec<f32>,
    exclusive: Vec<Exclusive>,
    dirty: bool,
}
fn fade(value: Option<f32>) -> Result<f32> {
    let v = value.unwrap_or(0.2);
    ensure!(v.is_finite() && v >= 0., "invalid fade time {v}");
    Ok(v)
}
impl Playback {
    pub fn load(
        model: &impl Model,
        params: &[Parameter],
        m: &Manifest,
        files: &HashMap<String, &[u8]>,
    ) -> Result<Self> {
        let mut out = Self::default();
        let r = &m.file_references;
        let n = params.len();
        let mut parts = HashMap::new();
        let mut indices = HashMap::new();
        for (i, p) in params.iter().enumerate() {
            indices.insert(p.id.as_str(), i);
            out.defaults.push(p.default)
        }
        for part in model.parts() {
            let name = part.id().to_string();
            parts.insert(name.clone(), out.defaults.len());
            out.parts.push(name);
            out.defaults.push(1.);
        }
        for (group, items) in &r.motions {
            for (j, item) in items.iter().enumerate() {
                let file = &item.file;
                let motion: Motion = assets::parse(files[file]).with_context(|| file.clone())?;
                let d = motion.meta.duration;
                ensure!(
                    motion.version == 3
                        && d.is_finite()
                        && d > 0.
                        && motion.meta.curve_count == motion.curves.len(),
                    "invalid motion metadata: {file}"
                );
                let fi = item.fade_in_time.or(motion.fade_in_time);
                let fo = item.fade_out_time.or(motion.fade_out_time);
                let mut channels = vec![];
                for c in motion.curves {
                    let mut blend = Blend::Overwrite;
                    let targets: Vec<usize> = match c.target {
                        Target::Parameter => {
                            indices.get(c.id.as_str()).copied().into_iter().collect()
                        }
                        Target::PartOpacity => parts.get(&c.id).copied().into_iter().collect(),
                        Target::Model => match c.id.as_str() {
                            "Opacity" => {
                                blend = Blend::Multiply;
                                (n..out.defaults.len()).collect()
                            }
                            "EyeBlink" | "LipSync" => {
                                blend = if c.id == "EyeBlink" {
                                    Blend::Multiply
                                } else {
                                    Blend::Add
                                };
                                m.groups
                                    .iter()
                                    .filter(|g| g.name == c.id)
                                    .flat_map(|g| g.ids.iter())
                                    .filter_map(|k| indices.get(k.as_str()).copied())
                                    .collect()
                            }
                            _ => bail!("{file}: unsupported model curve {}", c.id),
                        },
                    };
                    if targets.is_empty() {
                        out.warnings.push(format!("{file}: unbound curve {}", c.id));
                    }
                    let track = Arc::new(c.segments);
                    for index in targets {
                        channels.push(Channel {
                            index,
                            track: track.clone(),
                            blend,
                            fade_in: fade(c.fade_in_time.or(fi))?,
                            fade_out: fade(c.fade_out_time.or(fo))?,
                        });
                    }
                }
                out.push(
                    Command {
                        id: format!("motion/{group}/{j}"),
                        label: format!("{group} {:02}", j + 1),
                        kind: "motion",
                        duration: Some(d),
                        looping: motion.meta.looping,
                    },
                    Clip {
                        content: Content::Motion(channels),
                        fade_in: fade(fi)?,
                        fade_out: fade(fo)?,
                    },
                );
            }
        }
        for (j, item) in r.expressions.iter().enumerate() {
            let file = &item.file;
            let exp: Expression = assets::parse(files[file]).with_context(|| file.clone())?;
            let mut ops = vec![];
            for op in exp.parameters {
                ensure!(op.value.is_finite(), "invalid expression {file}");
                if let Some(&idx) = indices.get(op.id.as_str()) {
                    ops.push((idx, op.blend, op.value))
                } else {
                    out.warnings
                        .push(format!("{file}: unbound expression {}", op.id))
                }
            }
            out.push(
                Command {
                    id: format!("expression/{j}"),
                    label: item.name.clone().unwrap_or_else(|| file.clone()),
                    kind: "expression",
                    duration: None,
                    looping: false,
                },
                Clip {
                    content: Content::Expression(ops),
                    fade_in: fade(item.fade_in_time.or(exp.fade_in_time))?,
                    fade_out: fade(item.fade_out_time.or(exp.fade_out_time))?,
                },
            );
        }
        if let Some(file) = &r.pose {
            let def: Groups = assets::parse(files[file]).with_context(|| file.clone())?;
            for group in def.groups {
                let index = |id: &String| {
                    parts
                        .get(id)
                        .copied()
                        .with_context(|| format!("{file}: unknown part {id}"))
                };
                let mut members = vec![];
                for member in group {
                    members.push(Slot {
                        index: index(&member.id)?,
                        links: member.link.iter().map(index).collect::<Result<_>>()?,
                    });
                }
                ensure!(!members.is_empty(), "empty pose group in {file}");
                for slot in members.iter().skip(1) {
                    out.defaults[slot.index] = 0.
                }
                out.exclusive.push(Exclusive {
                    members,
                    selected: 0,
                    from: 0,
                    age: 0.,
                    fade: fade(def.fade_in_time)?,
                });
            }
        }
        for (j, label) in m.waifuland.outfits.iter().enumerate() {
            let &idx = indices
                .get("ParamOutfit")
                .context("outfit table without ParamOutfit")?;
            ensure!(
                params[idx].min <= j as f32 && params[idx].max >= j as f32,
                "outfit {j} outside parameter range"
            );
            out.push(
                Command {
                    id: format!("outfit/{j}"),
                    label: label.clone(),
                    kind: "outfit",
                    duration: None,
                    looping: false,
                },
                Clip {
                    content: Content::Outfit(idx, j),
                    fade_in: 0.,
                    fade_out: 0.,
                },
            );
        }
        out.motion = Layer::init(out.defaults.len());
        out.expression = Layer::init(out.defaults.len());
        Ok(out)
    }
    fn push(&mut self, cmd: Command, clip: Clip) {
        Arc::make_mut(&mut self.commands).push(cmd);
        Arc::make_mut(&mut self.clips).push(clip)
    }
    pub fn selected(&self) -> Vec<&str> {
        let mut current = Vec::new();
        for i in [self.motion.selected, self.expression.selected]
            .into_iter()
            .flatten()
        {
            current.push(self.commands[i].id.as_str());
        }
        if let Some((_, outfit)) = self.outfit
            && let Some(cmd) = self
                .commands
                .iter()
                .filter(|c| c.kind == "outfit")
                .nth(outfit)
        {
            current.push(&cmd.id);
        }
        current
    }
    pub fn play(&mut self, id: &str, priority: u32) -> Result<()> {
        let i = self
            .commands
            .iter()
            .position(|c| c.id == id)
            .with_context(|| format!("unknown command {id}"))?;
        match self.clips[i].content {
            Content::Motion(_) => self.motion.start(Some(i), priority, &self.clips)?,
            Content::Expression(_) => self.expression.start(Some(i), priority, &self.clips)?,
            Content::Outfit(idx, j) => self.outfit = Some((idx, j)),
        }
        self.dirty = true;
        Ok(())
    }
    // Commit just the chosen layer. Keep its preview progress when possible,
    // without replacing the live clock, other layers or user overrides.
    pub fn choose(&mut self, id: &str, preview: Option<&Self>, paused: bool) -> Result<()> {
        self.play(id, 1)?;
        if let Some(i) = self
            .expression
            .selected
            .filter(|&i| self.commands[i].id == id)
        {
            if let Some(p) = preview {
                self.expression.clone_from(&p.expression);
            }
            if paused {
                self.expression.age = self.clips[i].fade_in.max(self.expression.release) as f64;
            }
        } else if let Some(i) = self.motion.selected.filter(|&i| self.commands[i].id == id) {
            if let Some(p) = preview.filter(|p| p.motion.selected == Some(i)) {
                self.motion.clone_from(&p.motion);
            } else if paused {
                self.motion.age = self.commands[i].duration.unwrap() as f64 * 0.5;
            }
        }
        Ok(())
    }

    pub fn clear_choice(&mut self, kind: &str, paused: bool) -> Result<()> {
        self.stop(kind)?;
        if paused {
            match kind {
                "motion" => self.motion.release = 0.,
                "expression" => self.expression.release = 0.,
                _ => (),
            }
        }
        Ok(())
    }

    pub fn stop(&mut self, kind: &str) -> Result<()> {
        match kind {
            "motion" => self.motion.start(None, u32::MAX, &self.clips)?,
            "expression" => self.expression.start(None, u32::MAX, &self.clips)?,
            "outfit" => self.outfit = None,
            _ => bail!("unknown command type {kind}"),
        }
        self.dirty = true;
        Ok(())
    }
    pub fn active(&self) -> bool {
        self.dirty
            || self.motion.selected.is_some()
            || self.motion.age < self.motion.release as f64
            || self.expression.age < self.expression.release as f64
            || self
                .expression
                .selected
                .is_some_and(|i| self.expression.age <= self.clips[i].fade_in as f64)
            || self.exclusive.iter().any(|g| g.age < g.fade)
    }
    pub fn manual_motion(&self) -> bool {
        self.motion.selected.is_some() || self.motion.age < self.motion.release as f64
    }

    // Only dedicated idle channels opt into continuous playback. The rest of
    // the clip (including gaze, blinks and part opacity) stays manual.
    pub fn sample_idle(&self, index: usize, time: f32, params: &[Parameter], values: &mut [f32]) {
        let Content::Motion(channels) = &self.clips[index].content else {
            unreachable!()
        };
        for c in channels {
            if matches!(c.blend, Blend::Overwrite)
                && params
                    .get(c.index)
                    .is_some_and(|p| p.id.starts_with("ParamIdle"))
            {
                values[c.index] = c.track.sample(time);
            }
        }
    }

    // Reactions sample a single pass of a shared clip, including authored loops.
    // Only drive the face and body. Never change outfit, opacity or stage position.
    pub fn react(
        &self,
        index: usize,
        time: f32,
        weight: f32,
        params: &[Parameter],
        values: &mut [f32],
        smile_only: bool,
    ) {
        let mut apply = |i: usize, op: Blend, value: f32| {
            let Some(p) = params.get(i) else { return };
            let id = p.id.as_str();
            if smile_only && !matches!(id, "ParamMouthType" | "ParamMouthForm" | "ParamBrowType") {
                return;
            }
            let gaze = matches!(id, "ParamEyeBallX" | "ParamEyeBallY");
            if ![
                "ParamAngle",
                "ParamBodyAngle",
                "ParamEye",
                "ParamBrow",
                "ParamMouth",
                "ParamCheek",
                "ParamBreath",
                "Param_face_",
            ]
            .iter()
            .any(|prefix| id.starts_with(prefix))
                && id != "Param_act_sp"
            {
                return;
            }
            let [a, b] = transform(op, value);
            let w = if gaze { weight * 0.38 } else { weight };
            values[i] = mix(values[i], values[i] * a + b, w);
        };
        match &self.clips[index].content {
            Content::Motion(channels) => {
                for c in channels {
                    apply(c.index, c.blend, c.track.sample(time))
                }
            }
            Content::Expression(ops) => {
                for &(i, op, v) in ops {
                    apply(i, op, v)
                }
            }
            Content::Outfit(..) => unreachable!(),
        }
    }
    pub fn animate(&mut self, values: &mut [f32], dt: f32) {
        self.dirty = false;
        self.motion
            .update(values, dt, &self.clips, &self.commands, |_, v| v);
    }
    pub fn express(
        &mut self,
        values: &mut [f32],
        dt: f32,
        expression_base: impl Fn(usize, f32) -> f32,
    ) {
        self.expression
            .update(values, dt, &self.clips, &self.commands, expression_base);
        if let Some((idx, i)) = self.outfit {
            values[idx] = i as f32;
        }
        for group in &mut self.exclusive {
            let wanted = group
                .members
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| values[a.index].total_cmp(&values[b.index]))
                .unwrap()
                .0;
            if wanted != group.selected {
                group.from = group.selected;
                group.selected = wanted;
                group.age = 0.;
            }
            group.age += dt;
            let k = if group.from == group.selected {
                1.
            } else {
                weight(group.age, group.fade)
            };
            // A two-stage dissolve avoids displaying both mutually exclusive arms.
            for (j, slot) in group.members.iter().enumerate() {
                let v = if j == group.selected {
                    (2. * k - 1.).max(0.)
                } else if j == group.from {
                    (1. - 2. * k).max(0.)
                } else {
                    0.
                };
                values[slot.index] = v;
                for &link in &slot.links {
                    values[link] = v;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn continuous_idle_preserves_gaze_and_parts_and_respects_controls() {
        use crate::interaction::{Behavior, Profile};
        let params = ["ParamIdleTail", "ParamEyeBallX"]
            .map(|id| Parameter::new(id.into(), -1., 1., 0.).unwrap());
        let curve: crate::motion::Curve =
            assets::parse(br#"{"Target":"Parameter","Id":"ParamIdleTail","Segments":[0,0,0,1,1]}"#)
                .unwrap();
        let track = Arc::new(curve.segments);
        let mut playback = Playback::default();
        playback.push(
            Command {
                id: "motion/Idle/0".into(),
                label: "Idle".into(),
                kind: "motion",
                duration: Some(1.),
                looping: true,
            },
            Clip {
                content: Content::Motion(
                    (0..3)
                        .map(|index| Channel {
                            index,
                            track: track.clone(),
                            blend: Blend::Overwrite,
                            fade_in: 0.,
                            fade_out: 0.,
                        })
                        .collect(),
                ),
                fade_in: 0.,
                fade_out: 0.,
            },
        );
        let mut behavior = Behavior::default();
        behavior
            .load(
                Arc::make_mut(&mut playback.commands).as_mut_slice(),
                Profile::default(),
                vec![],
            )
            .unwrap();
        behavior.enable(Default::default(), 42).unwrap();
        let sample = |b: &mut Behavior, p: &Playback| {
            let mut values = [0., 0.6, 1.];
            b.step(0.25, p, &params, &mut values);
            values
        };
        for v in [0.25, 0.5, 0.75, 0., 0.25] {
            assert_eq!(sample(&mut behavior, &playback), [v, 0.6, 1.]);
        }
        behavior.settings.idle = false;
        assert_eq!(sample(&mut behavior, &playback)[0], 0.);
        behavior.settings.idle = true;
        behavior.block(true);
        assert_eq!(sample(&mut behavior, &playback)[0], 0.);
        behavior.block(false);
        playback.motion.selected = Some(0);
        assert_eq!(sample(&mut behavior, &playback)[0], 0.);
    }

    #[test]
    fn expression_priority_interruption_and_wardrobe() {
        let mut p = Playback {
            expression: Layer::init(2),
            ..Default::default()
        };
        for (id, content) in [
            ("smile", Content::Expression(vec![(0, Blend::Add, 2.)])),
            ("sad", Content::Expression(vec![(0, Blend::Overwrite, -1.)])),
            ("winter", Content::Outfit(1, 3)),
        ] {
            p.push(
                Command {
                    id: id.into(),
                    label: "same label".into(),
                    kind: "test",
                    duration: None,
                    looping: false,
                },
                Clip {
                    content,
                    fade_in: 0.2,
                    fade_out: 0.2,
                },
            );
        }
        let sample = |p: &mut Playback, dt| {
            let mut v = [1., 0.];
            p.express(&mut v, dt, |_, v| v);
            v
        };
        p.play("smile", 3).unwrap();
        assert_eq!(sample(&mut p, 0.1), [2., 0.]);
        assert!(p.play("sad", 2).is_err());
        p.play("smile", 3).unwrap();
        p.play("winter", 1).unwrap();
        assert_eq!(sample(&mut p, 0.1), [3., 3.]);
        p.play("sad", 4).unwrap();
        assert_eq!(sample(&mut p, 0.), [3., 3.]);
        assert!((sample(&mut p, 0.1)[0] - 1.).abs() < 1e-5);
        assert_eq!(sample(&mut p, 0.1), [-1., 3.]);
        p.stop("expression").unwrap();
        assert_eq!(sample(&mut p, 0.2), [1., 3.]);
    }
    #[test]
    fn expression_overwrites_follow_live_targets_without_doubling_add_or_multiply() {
        let mut layer = Layer::init(3);
        let clips = [Clip {
            content: Content::Expression(vec![
                (0, Blend::Overwrite, 0.),
                (1, Blend::Add, 0.25),
                (2, Blend::Multiply, 0.5),
            ]),
            fade_in: 0.2,
            fade_out: 0.2,
        }];
        layer.start(Some(0), 1, &clips).unwrap();
        for look in [0.5, -0.5] {
            let mut values = [look; 3];
            layer.update(&mut values, 0.2, &clips, &[], |i, base| {
                assert_eq!(i, 0);
                base + look
            });
            assert_eq!(values, [look, look + 0.25, look * 0.5]);
        }
    }

    #[test]
    fn preview_keeps_its_fade_progress_and_paused_choices_take_effect() {
        let mut live = Playback {
            expression: Layer::init(1),
            ..Default::default()
        };
        live.push(
            Command {
                id: "smile".into(),
                label: "Smile".into(),
                kind: "expression",
                duration: None,
                looping: false,
            },
            Clip {
                content: Content::Expression(vec![(0, Blend::Add, 2.)]),
                fade_in: 0.2,
                fade_out: 0.2,
            },
        );
        let mut trial = live.clone();
        trial.play("smile", 1).unwrap();
        trial.express(&mut [0.], 0.1, |_, v| v);
        assert!(live.selected().is_empty());
        let sample = |p: &mut Playback| {
            let mut v = [0.];
            p.express(&mut v, 0., |_, v| v);
            v[0]
        };
        live.choose("smile", Some(&trial), false).unwrap();
        assert_eq!(sample(&mut live), 1.);
        live.clear_choice("expression", true).unwrap();
        assert_eq!(sample(&mut live), 0.);
        live.choose("smile", None, true).unwrap();
        assert_eq!(sample(&mut live), 2.);
    }

    #[test]
    fn exclusive_parts_and_links() {
        let mut p = Playback::default();
        p.exclusive.push(Exclusive {
            members: vec![
                Slot {
                    index: 0,
                    links: vec![2],
                },
                Slot {
                    index: 1,
                    links: vec![],
                },
            ],
            from: 0,
            selected: 0,
            fade: 0.3,
            age: 0.,
        });
        for i in 0..60 {
            let mut parts = [0., 1., 0.];
            p.express(&mut parts, 1. / 120., |_, v| v);
            assert_eq!(parts[0], parts[2]);
            assert_eq!(parts[0] * parts[1], 0.);
            if i == 59 {
                assert_eq!(parts[1], 1.);
            }
        }
    }
}
