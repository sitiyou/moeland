//! Temporary character responses. Driven solely by the pose clock and host input.
use crate::{Command, Parameter, playback::Playback};
use anyhow::{Context, Result, bail, ensure};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Area {
    pub id: String,
    pub name: String,
    pub motion: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Profile {
    pub labels: BTreeMap<String, String>,
    pub reactions: BTreeMap<String, Vec<String>>,
    pub eyes: Vec<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct InteractionSettings {
    pub idle: bool,
    pub touch: bool,
    pub stroke: bool,
    pub drag: bool,
    pub gaze: bool,
    pub activity: u8,
}

impl Default for InteractionSettings {
    fn default() -> Self {
        Self {
            idle: true,
            touch: true,
            stroke: true,
            drag: true,
            gaze: true,
            activity: 2,
        }
    }
}
impl InteractionSettings {
    pub fn validate(&self) -> Result<()> {
        ensure!((1..=3).contains(&self.activity), "activity must be 1..3");
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Zone {
    Head,
    Face,
    Body,
}

#[derive(Clone, Copy, Debug)]
pub enum Contact {
    Hover(Zone, [f32; 2], f32),
    Tap(Zone),
    Drag([f32; 2]),
    Release,
    Leave,
}

#[derive(Clone)]
struct Response {
    name: String,
    index: Option<usize>,
    age: f32,
    length: f32,
}

#[derive(Default, Clone)]
struct Hover {
    point: Option<Vec2>,
    zone: Option<Zone>,
    still: f32,
    last_move: f32,
    direction: f32,
    distance: f32,
    turns: u8,
}

#[derive(Default, Clone)]
pub(crate) struct Behavior {
    pub settings: InteractionSettings,
    pub areas: Vec<Area>,
    pub eyes: Vec<String>,
    candidates: BTreeMap<String, Vec<usize>>,
    pub bindings: BTreeMap<String, String>,
    enabled: bool,
    blocked: bool,
    rng: u32,
    recent: [Option<usize>; 2],
    response: Option<Response>,
    hover: Hover,
    strokes: f32,
    drag: Vec2,
    velocity: Vec2,
    holding: bool,
    silence: f32,
    next_idle: f32,
    idle_loop: Option<(usize, f32)>,
    idle_time: f64,
    taps: u8,
    mood: f32,
    orbit: f32,
    orbit_age: f32,
    last_direction: Vec2,
    next_gesture: f32,
    next_blink: f32,
    carry: Vec<f32>,
    blend_age: f32,
    interrupt: bool,
}

pub const REACTIONS: &[&str] = &[
    "happy", "shy", "nod", "surprise", "curious", "annoyed", "greet", "idle", "stroke", "dizzy",
];

fn command(commands: &[Command], id: &str) -> Result<usize> {
    commands
        .iter()
        .position(|c| c.id == id && c.kind != "outfit")
        .with_context(|| format!("unknown interaction motion or expression {id}"))
}

impl Behavior {
    pub fn load(
        &mut self,
        commands: &mut [Command],
        profile: Profile,
        areas: Vec<Area>,
    ) -> Result<()> {
        self.idle_loop = commands.iter().enumerate().find_map(|(i, cmd)| {
            (cmd.id == "motion/Idle/0" && cmd.looping).then_some((i, cmd.duration?))
        });
        self.eyes = profile.eyes;
        for (id, label) in profile.labels {
            ensure!(!label.trim().is_empty(), "empty interaction label for {id}");
            let i = command(commands, &id)?;
            commands[i].label = label;
        }
        for (name, ids) in profile.reactions {
            ensure!(
                REACTIONS.contains(&name.as_str()) && !ids.is_empty(),
                "invalid reaction {name}"
            );
            let indices = ids
                .iter()
                .map(|id| command(commands, id))
                .collect::<Result<Vec<_>>>()?;
            self.candidates.insert(name, indices);
        }
        for a in &areas {
            let key = match a.name.to_ascii_lowercase().as_str() {
                "head" | "hair" => "happy",
                "face" => "shy",
                "body" => "nod",
                _ => continue,
            };
            if self.candidates.contains_key(key) {
                continue;
            }
            let prefix = format!(
                "motion/{}/",
                a.motion.clone().unwrap_or_else(|| format!("Tap{}", a.name))
            );
            let ids: Vec<_> = commands
                .iter()
                .enumerate()
                .filter(|(_, c)| c.id.starts_with(&prefix))
                .map(|(i, _)| i)
                .collect();
            ensure!(
                a.motion.is_none() || !ids.is_empty(),
                "unknown hit area motion group {prefix}"
            );
            if !ids.is_empty() {
                self.candidates.insert(key.into(), ids);
            }
        }
        self.areas = areas;
        Ok(())
    }
    pub fn bind(&mut self, name: &str, id: Option<&str>, commands: &[Command]) -> Result<()> {
        ensure!(REACTIONS.contains(&name), "unknown reaction {name}");
        if let Some(id) = id {
            command(commands, id)?;
            self.bindings.insert(name.into(), id.into());
        } else {
            self.bindings.remove(name);
        }
        Ok(())
    }
    fn random(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.rng >> 8) as f32 / 16777216.
    }
    fn schedule(&mut self) {
        let speed = [1.7, 1., 0.62][self.settings.activity as usize - 1];
        let quiet = if self.silence > 180. { 1.8 } else { 1. };
        self.next_idle = (11. + self.random() * 15.) * speed * quiet;
    }
    pub fn enable(&mut self, settings: InteractionSettings, seed: u32) -> Result<()> {
        settings.validate()?;
        self.enabled = true;
        self.settings = settings;
        self.rng = seed;
        self.next_blink = 3. + self.random() * 4.;
        self.next_gesture = (45. + self.random() * 75.) * 2. / settings.activity as f32;
        self.cancel();
        self.schedule();
        Ok(())
    }
    pub fn cancel(&mut self) {
        self.response = None;
        self.hover = Hover::default();
        self.strokes = 0.;
        self.holding = false;
        self.drag = Vec2::ZERO;
        self.velocity = Vec2::ZERO;
        self.taps = 0;
        self.orbit = 0.;
        self.last_direction = Vec2::ZERO;
        self.carry.clear();
        self.interrupt = false;
    }
    pub fn block(&mut self, value: bool) {
        if self.blocked != value {
            self.blocked = value;
            self.cancel();
            if !value {
                self.schedule()
            }
        }
    }
    pub fn active(&self) -> bool {
        self.enabled
            && !self.blocked
            && (self.settings.idle
                || self.response.is_some()
                || self.hover.zone.is_some()
                || self.drag != Vec2::ZERO
                || self.velocity != Vec2::ZERO
                || self.strokes > 0.)
    }
    pub fn state(&self) -> Option<&str> {
        if self.holding {
            Some("drag")
        } else if self.strokes > 0.05 {
            Some("stroke")
        } else {
            self.response.as_ref().map(|r| r.name.as_str())
        }
    }
    pub fn zone(&self) -> Option<Zone> {
        self.hover.zone
    }
    fn start(&mut self, name: &str, commands: &[Command]) {
        self.orbit = 0.;
        self.last_direction = Vec2::ZERO;
        self.interrupt = self.response.is_some();
        let roll = self.random();
        let index = if let Some(id) = self.bindings.get(name) {
            commands.iter().position(|c| &c.id == id)
        } else if let Some(pool) = self.candidates.get(name) {
            let mut i = (roll * pool.len() as f32) as usize;
            for _ in 0..pool.len() {
                if !self.recent[..(pool.len() - 1).min(2)].contains(&Some(pool[i])) {
                    break;
                }
                i = (i + 1) % pool.len();
            }
            Some(pool[i])
        } else {
            None
        };
        if index.is_some() && name != "stroke" {
            self.recent = [index, self.recent[0]];
        }
        let length = index
            .and_then(|i| commands[i].duration)
            .unwrap_or(1.25)
            .min(if name == "idle" { 6. } else { 3. });
        self.response = Some(Response {
            name: name.into(),
            age: 0.,
            index,
            length,
        });
    }
    // Unwrap consecutive gaze angles. Ignore jumps across the centre,
    // reversals and slow passes. No button or global input grab is needed.
    pub fn pointer(&mut self, dir: Vec2, commands: &[Command]) {
        if !self.enabled
            || self.blocked
            || !self.settings.touch
            || self.holding
            || self.strokes > 0.
            || self.response.is_some()
        {
            return;
        }
        let previous = std::mem::replace(&mut self.last_direction, dir);
        if previous.length() < 0.18 || dir.length() < 0.18 || self.orbit_age > 1.9 {
            self.orbit = 0.;
            self.orbit_age = 0.;
            return;
        }
        let angle = previous.perp_dot(dir).atan2(previous.dot(dir));
        if angle.abs() > 1.25 {
            self.orbit = 0.;
            self.orbit_age = 0.;
            return;
        }
        self.orbit += angle;
        if self.orbit.abs() >= std::f32::consts::TAU * 1.9 {
            self.orbit = 0.;
            self.start("dizzy", commands);
            self.silence = 0.;
            self.schedule();
        }
    }

    pub fn blink(&mut self, dt: f32, base: f32) -> f32 {
        if !self.enabled {
            return base;
        }
        self.next_blink -= dt;
        if self.next_blink < -0.26 {
            self.next_blink = 3. + self.random() * 4.;
        }
        crate::pose::blink_amount(3. - self.next_blink as f64)
    }

    pub fn contact(&mut self, event: Contact, commands: &[Command]) -> Result<()> {
        if !self.enabled || self.blocked {
            return Ok(());
        }
        match event {
            Contact::Tap(zone) if self.settings.touch => {
                if self.strokes > 0.05 || (self.taps > 0 && self.silence < 0.12) {
                    return Ok(());
                }
                self.taps = if self.silence < 1.6 {
                    self.taps.saturating_add(1)
                } else {
                    1
                };
                let name = if self.taps >= 3 {
                    self.mood = -1.;
                    "annoyed"
                } else if self.taps == 2 {
                    "surprise"
                } else if self.silence > 120. {
                    "greet"
                } else {
                    match zone {
                        Zone::Head => "happy",
                        Zone::Face => "shy",
                        Zone::Body if self.mood < -0.35 => "curious",
                        Zone::Body => "nod",
                    }
                };
                self.start(name, commands);
                self.silence = 0.;
                self.schedule();
                self.hover = Hover::default();
                self.strokes = 0.;
            }
            Contact::Hover(zone, xy, width) => {
                let p = Vec2::from_array(xy);
                if !p.is_finite() || !width.is_finite() || width <= 0. {
                    bail!("invalid contact coordinates")
                }
                let h = &mut self.hover;
                if h.zone != Some(zone) {
                    *h = Hover {
                        zone: Some(zone),
                        point: Some(p),
                        ..Default::default()
                    };
                    return Ok(());
                }
                let delta = (p - h.point.replace(p).unwrap()) / width;
                if delta.length_squared() < 0.000001 {
                    return Ok(());
                }
                h.still = 0.;
                if !self.settings.stroke || zone != Zone::Head {
                    return Ok(());
                }
                if h.last_move > 0.32 || delta.length() > 0.75 {
                    h.distance = 0.;
                    h.turns = 0;
                    h.direction = 0.;
                }
                h.last_move = 0.;
                if delta.x.abs() < delta.y.abs() * 0.65 {
                    return Ok(());
                }
                if h.direction * delta.x < 0. && h.direction.abs() > 0.1 {
                    h.turns = h.turns.saturating_add(1);
                    h.direction = 0.;
                }
                h.direction += delta.x;
                h.distance += delta.x.abs();
                if h.turns >= 2 && h.distance > 0.65 {
                    self.mood = 1.;
                    self.taps = 0;
                    if self.strokes == 0. {
                        self.start("stroke", commands);
                    }
                    self.silence = 0.;
                }
            }
            Contact::Drag(delta) if self.settings.drag => {
                let d = Vec2::from_array(delta);
                ensure!(d.is_finite(), "invalid drag");
                if !self.holding {
                    self.cancel();
                    self.holding = true;
                }
                self.velocity = (self.velocity + d * 0.09).clamp_length_max(9.);
                self.silence = 0.;
            }
            Contact::Leave => self.hover = Hover::default(),
            Contact::Release => {
                self.hover = Hover::default();
                self.holding = false;
            }
            _ => (),
        }
        Ok(())
    }
    pub fn step(&mut self, dt: f32, playback: &Playback, params: &[Parameter], values: &mut [f32]) {
        if !self.enabled || self.blocked || dt == 0. {
            return;
        }
        if playback.manual_motion() {
            self.cancel();
            return;
        }
        if self.settings.idle
            && let Some((index, duration)) = self.idle_loop
        {
            self.idle_time = (self.idle_time + f64::from(dt)) % f64::from(duration);
            playback.sample_idle(index, self.idle_time as f32, params, values);
        }
        self.silence += dt;
        self.orbit_age += dt;
        self.next_gesture -= dt;
        if self.interrupt {
            self.carry = params
                .iter()
                .map(|p| p.layers.interaction - p.layers.expression)
                .collect();
            self.blend_age = 0.;
            self.interrupt = false;
        }
        self.mood *= (-dt * 0.12).exp();
        self.hover.last_move += dt;
        self.hover.still += dt;
        let stroking = self.settings.stroke
            && self.hover.turns >= 2
            && self.hover.distance > 0.65
            && self.hover.last_move < 0.29;
        if stroking {
            self.strokes = (self.strokes + dt * 2.).min(1.);
        } else {
            self.strokes = (self.strokes - dt * 2.6).max(0.);
        }
        let spring = if self.holding { 10. } else { 6. };
        self.velocity -= (self.drag * 105. + self.velocity * spring) * dt;
        self.drag += self.velocity * dt;
        if self.velocity.length_squared() + self.drag.length_squared() < 1e-5 {
            self.velocity = Vec2::ZERO;
            self.drag = Vec2::ZERO;
        }
        self.next_idle -= dt;
        if !self.holding && self.strokes == 0. && self.response.is_none() {
            if self.settings.touch
                && self.hover.zone == Some(Zone::Face)
                && self.hover.still > 1.5
                && self.silence > 3.
            {
                self.hover.still = f32::NEG_INFINITY;
                self.start("curious", &playback.commands);
            } else if self.settings.idle && self.next_idle <= 0. {
                self.schedule();
                let name = if self.next_gesture <= 0. && self.silence < 180. {
                    self.next_gesture =
                        (45. + self.random() * 75.) * 2. / self.settings.activity as f32;
                    if self.random() < 0.5 {
                        "glance"
                    } else {
                        "tilt"
                    }
                } else {
                    "idle"
                };
                self.start(name, &playback.commands);
            }
        }
        // For a sustained pat, sample the smile from the authored face.
        // Hold the mouth and brows without looping a whole-body motion.
        if self.strokes > 0.
            && !self.bindings.contains_key("stroke")
            && let Some(&id) = self.candidates.get("stroke").and_then(|pool| pool.first())
        {
            let time = playback.commands[id].duration.unwrap_or(0.) * 0.5;
            playback.react(id, time, self.strokes, params, values, true);
        }
        let mut tilt = self.drag.x * 0.55;
        let mut nod = -self.drag.y * 0.33;
        let mut close = self.strokes;
        let mut blush = self.strokes * 0.52;
        let mut turn = 0.;
        tilt += self.strokes * 0.2;
        if let Some(r) = &mut self.response {
            r.age += dt;
            let t = (r.age / r.length).min(1.);
            let w = (t * 6.).min((1. - t) * 4.).min(1.);
            let w = w * w * (3. - 2. * w);
            let pulse = (std::f32::consts::PI * t).sin();
            if r.name == "stroke" && !self.bindings.contains_key("stroke") {
                if !stroking && self.strokes == 0. {
                    r.age = r.length;
                }
            } else if let Some(i) = r.index {
                playback.react(
                    i,
                    r.age,
                    w * if r.name == "idle" { 0.28 } else { 0.85 },
                    params,
                    values,
                    false,
                );
            } else {
                match r.name.as_str() {
                    "happy" => {
                        close += pulse * 0.85;
                        tilt += pulse * 0.28;
                    }
                    "shy" => {
                        nod -= pulse * 0.32;
                        blush += pulse * 0.52;
                        turn -= pulse * 0.24;
                    }
                    "nod" => nod -= pulse * 0.38,
                    "surprise" => nod += pulse * 0.4,
                    "annoyed" | "dizzy" => turn += (t * 12.).sin() * w * 0.46,
                    "curious" => tilt -= pulse * 0.32,
                    "idle" => nod += pulse * 0.08,
                    "glance" => turn += pulse * 0.17,
                    "tilt" => tilt += pulse * 0.15,
                    "greet" => {
                        tilt += pulse * 0.27;
                        nod -= pulse * 0.18;
                    }
                    _ => (),
                }
            }
            if r.age >= r.length {
                self.response = None
            }
        }
        if !self.carry.is_empty() {
            self.blend_age += dt;
            let k = (1. - self.blend_age / 0.15).max(0.);
            for (v, delta) in values.iter_mut().zip(&self.carry) {
                *v += delta * k * k;
            }
            if k == 0. {
                self.carry.clear();
            }
        }
        for (p, v) in params.iter().zip(values) {
            let amount = match p.id.as_str() {
                "ParamAngleZ" => tilt,
                "ParamBodyAngleZ" => tilt * 0.46,
                "ParamAngleY" => nod,
                "ParamBodyAngleY" => nod * 0.35,
                "ParamAngleX" => turn,
                "ParamEyeBallX" => turn * 0.5,
                "ParamCheek" => blush,
                "ParamEyeOpen" | "ParamEyeLOpen" | "ParamEyeROpen" if *v > 0. => {
                    *v *= 1. - close.min(1.);
                    continue;
                }
                _ => continue,
            };
            *v = p.toward(*v, amount.clamp(-1., 1.));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Behavior {
        let mut b = Behavior::default();
        b.enable(InteractionSettings::default(), 17).unwrap();
        b
    }
    fn advance(b: &mut Behavior, seconds: f32) {
        let playback = Playback::default();
        for _ in 0..(seconds * 120.).round() as u32 {
            b.step(1. / 120., &playback, &[], &mut []);
        }
    }
    fn tap(b: &mut Behavior) {
        b.contact(Contact::Tap(Zone::Head), &[]).unwrap();
    }
    #[test]
    fn taps_have_a_cooldown_and_no_backlog() {
        let mut b = ready();
        tap(&mut b);
        tap(&mut b);
        assert_eq!(b.state(), Some("happy"));
        advance(&mut b, 0.22);
        tap(&mut b);
        assert_eq!(b.state(), Some("surprise"));
        advance(&mut b, 0.22);
        tap(&mut b);
        assert_eq!(b.state(), Some("annoyed"));
        advance(&mut b, 1.7);
        assert_eq!(b.state(), None);
        tap(&mut b);
        assert_eq!(b.state(), Some("happy"));
        b.block(true);
        tap(&mut b);
        advance(&mut b, 90.);
        assert_eq!(b.state(), None);
    }

    #[test]
    fn stroking_needs_reversals_and_releases_without_leaving() {
        for scale in [0.5, 1., 3., 10.] {
            let mut b = ready();
            let sweep = |b: &mut Behavior, x: f32| {
                b.contact(
                    Contact::Hover(Zone::Head, [x * scale, 0.], 100. * scale),
                    &[],
                )
                .unwrap();
                advance(b, 0.04);
            };
            for x in [0., 20., 40., 60., 80.] {
                sweep(&mut b, x);
            }
            assert_eq!(b.state(), None);
            for x in [60., 40., 20., 40., 60., 80.] {
                sweep(&mut b, x);
            }
            assert_eq!(b.state(), Some("stroke"));
            advance(&mut b, 1.);
            assert_eq!(b.state(), None);
            assert_eq!(b.strokes, 0.);
        }
    }
    #[test]
    fn idle_pauses_and_long_absence_gives_a_greeting() {
        let mut b = ready();
        let wait = b.next_idle + 0.05;
        advance(&mut b, wait);
        assert_eq!(b.state(), Some("idle"));
        b.settings.idle = false;
        advance(&mut b, 125.);
        assert_eq!(b.state(), None);
        tap(&mut b);
        assert_eq!(b.state(), Some("greet"));
    }
    #[test]
    fn orbit_requires_two_quick_turns() {
        let mut b = ready();
        for i in 0..=64 {
            b.pointer(
                Vec2::from_angle(i as f32 * std::f32::consts::TAU / 32.) * 0.7,
                &[],
            );
            if i < 60 {
                assert_eq!(b.state(), None);
            }
            advance(&mut b, 1. / 60.);
        }
        assert_eq!(b.state(), Some("dizzy"));
    }
    #[test]
    fn drag_spring_settles_and_invalid_inputs_surface() {
        let mut b = ready();
        b.contact(Contact::Drag([96., -20.]), &[]).unwrap();
        advance(&mut b, 0.1);
        assert!(b.drag.x > 0.);
        assert_eq!(b.state(), Some("drag"));
        b.contact(Contact::Release, &[]).unwrap();
        advance(&mut b, 3.);
        assert_eq!(b.drag, Vec2::ZERO);
        assert!(b.contact(Contact::Drag([f32::NAN, 0.]), &[]).is_err());
        assert!(b.bind("unknown", None, &[]).is_err());
        assert!(b.bind("happy", Some("missing"), &[]).is_err());
        assert!(
            b.enable(
                InteractionSettings {
                    activity: 0,
                    ..Default::default()
                },
                0
            )
            .is_err()
        );
    }
    #[test]
    fn declared_bindings_are_checked_and_choices_do_not_repeat() {
        let mut b = ready();
        let mut commands: Vec<_> = (0..3)
            .map(|i| Command {
                id: format!("motion/Test/{i}"),
                kind: "motion",
                duration: Some(1.),
                label: i.to_string(),
                looping: false,
            })
            .collect();
        let mut p = Profile::default();
        p.reactions.insert(
            "happy".into(),
            commands.iter().map(|c| c.id.clone()).collect(),
        );
        b.load(&mut commands, p, vec![]).unwrap();
        for _ in 0..30 {
            let previous = b.recent;
            b.start("happy", &commands);
            assert!(!previous.contains(&b.recent[0]));
        }
        b.bind("happy", Some(&commands[0].id), &commands).unwrap();
        b.start("happy", &commands);
        assert_eq!(b.response.unwrap().index, Some(0));
    }
}
