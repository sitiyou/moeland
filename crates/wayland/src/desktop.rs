use crate::{
    App,
    library::{Config, Library},
};
use anyhow::{Context, Result, bail, ensure};
use moeland::{ModelFiles, ipc::Server};
use moeland_scene::Pose;
use moeland_viewer::Viewer;
use serde_json::{Value, json};
use std::{path::PathBuf, time::Instant};

pub struct Desktop {
    pub session: crate::session::Session,
    pub video: Option<crate::video::Output>,
    pub video_error: Option<String>,
    pub bindings: crate::bindings::Bindings,
    pub recovering: bool,
    pub config: Config,
    pub path: PathBuf,
    pub library: Library,
    pub hidden: bool,
    pub locked: bool,
    pub output: Option<String>,
    pub pose: Option<Pose>,
    pub zoom: i32,
    pub migration: Option<String>,
    pub switches: Vec<f64>,
    pub timings: Vec<f64>,
    pub first: Option<f64>,
    pub start: Instant,
}
impl Desktop {
    pub fn new(config: Config, path: PathBuf, session: crate::session::Session) -> Result<Self> {
        config.interaction.validate()?;
        config.pipewire.validate()?;
        let start = Instant::now();
        let path = path
            .canonicalize()
            .with_context(|| path.display().to_string())?;
        let library = Library::open(
            config
                .library
                .as_deref()
                .unwrap_or(path.parent().context("model parent")?),
        )?;
        ensure!(
            library.models.values().any(|p| *p == path),
            "model outside indexed library"
        );
        Ok(Self {
            video: session
                .pipewire()
                .unwrap_or(config.pipewire.enabled)
                .then(|| crate::video::Output::open(config.pipewire))
                .transpose()?,
            video_error: None,
            session,
            bindings: crate::bindings::Bindings::read(Config::directory()?.join("bindings.json"))?,
            recovering: false,
            library,
            path,
            hidden: false,
            locked: config.locked,
            output: config.output.clone(),
            pose: None,
            zoom: 0,
            config,
            migration: None,
            switches: vec![],
            timings: vec![],
            first: None,
            start,
        })
    }
    pub fn enable(&self, pose: &mut Pose) -> Result<()> {
        pose.enable_interactions(self.config.interaction, self.start.elapsed().subsec_nanos())
    }
    pub fn warn(&self, pose: &Pose) {
        for msg in pose.warnings() {
            eprintln!("{}: {msg}", self.path.display())
        }
    }
    pub fn load(&mut self, app: &mut App, viewer: &mut Viewer, path: PathBuf) -> Result<()> {
        let start = Instant::now();
        let assets = ModelFiles::read(&path)?;
        viewer.replace_with(assets.data(), |scene| {
            self.enable(scene.pose_mut())?;
            self.bindings.apply(&path, scene.pose_mut())?;
            self.session.restore_look(&path, scene)?;
            self.session.select(
                &path,
                self.output.as_deref().context("missing active output")?,
            )
        })?;
        if let Some(video) = &mut self.video {
            video.reset();
        }
        app.touch = Default::default();
        self.path = path;
        self.warn(viewer.scene().pose());
        app.controls.close();
        app.placement.reset_panel();
        app.controls.catalog = moeland_viewer::Catalog::default();
        app.dirty = true;
        self.switches.push(start.elapsed().as_secs_f64() * 1000.);
        if self.switches.len() > 100 {
            self.switches.remove(0);
        }
        Ok(())
    }
    pub fn request(
        &mut self,
        server: &Server,
        app: &mut App,
        viewer: &mut Viewer,
        args: Vec<String>,
    ) -> Result<Value> {
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        let preview = viewer.scene().preview_id().map(str::to_owned);
        let pose = viewer.scene_mut().pose_mut();
        match *args.as_slice() {
            ["status"] => {
                let menu = app.controls.menu_bounds().map(|[x, y, w, h]| {
                    let [ox, oy] = app.origin();
                    [x + ox, y + oy, w, h]
                });
                let mut times = self.timings.clone();
                times.sort_by(f64::total_cmp);
                let percentiles: Vec<_> = [50, 95, 99]
                    .into_iter()
                    .filter_map(|q| times.get(times.len() * q / 100))
                    .collect();
                return Ok(
                    json!({"model":self.path,"indexed":self.library.models.len(),"hidden":self.hidden,"locked":self.locked,
                    "session":self.session.file(),"remembered_pipewire":self.session.pipewire(),
                    "pipewire":self.video.as_ref().map(crate::video::Output::status), "pipewire_error":self.video_error,
                    "paused":pose.paused(),"elapsed":pose.elapsed(),"physics":pose.has_physics(),"warnings":pose.warnings(),"selected":pose.selected(),
                    "output":self.output,"migration":self.migration,"scale":app.scale,"origin":app.origin(),
                    "menu":menu,"preview":preview,"reaction":pose.interaction(),"contact":pose.contact_zone(),
                    "interaction":pose.interaction_settings(),"bindings":pose.bindings(),
                    "cursor_units":app.tracking.as_ref().map(|cursor| cursor.units()),
                    "gaze":app.tracking.as_ref().map_or("local", |cursor| cursor.status()),
                    "canvas":app.placement.canvas,"canvas_origin":app.placement.origin,
                    "logical":viewer.viewport().logical,"buffer":viewer.viewport().buffer(u32::MAX)?,"zoom":app.controls.zoom(),"zoom_steps":app.controls.steps(),"first_submit_ms":self.first,
                    "switch_ms":self.switches,"frame_ms":percentiles,"frames":times.len()}),
                );
            }
            ["list"] => return Ok(json!(self.library.search(""))),
            ["list", query] => return Ok(json!(self.library.search(query))),
            ["refresh"] => {
                self.library.refresh(&self.path)?;
                app.thumbnails.invalidate();
                self.catalog(app, pose)?;
                app.dirty = true;
                return Ok(json!(self.library.models.len()));
            }
            ["outputs"] => {
                return Ok(json!(
                    app.outputs
                        .values()
                        .map(|(_, name)| name)
                        .collect::<Vec<_>>()
                ));
            }
            ["output", name] => {
                ensure!(
                    app.outputs.values().any(|(_, s)| s == name),
                    "unknown output {name}"
                );
                if self.output.as_deref() != Some(name) {
                    self.output = Some(name.to_owned());
                    app.restart = true;
                }
            }
            ["load", id] => {
                let path = self
                    .library
                    .models
                    .get(id)
                    .context("unknown model, use list")?
                    .clone();
                self.load(app, viewer, path)?;
            }
            ["reload"] => self.load(app, viewer, self.path.clone())?,
            ["commands"] => return Ok(json!(pose.commands())),
            ["parameters"] => return Ok(json!(pose.parameters())),
            ["interaction", key, value] => {
                let mut next = self.config.interaction;
                match key {
                    "idle" => next.idle = value.parse()?,
                    "stroke" => next.stroke = value.parse()?,
                    "drag" => next.drag = value.parse()?,
                    "touch" => next.touch = value.parse()?,
                    "gaze" => next.gaze = value.parse()?,
                    "activity" => next.activity = value.parse()?,
                    _ => bail!("unknown interaction setting {key}"),
                }
                next.validate()?;
                self.session.set_interaction(next)?;
                self.config.interaction = next;
                self.enable(pose)?;
                self.catalog(app, pose)?;
            }
            ["bind", name, id] => {
                self.bindings
                    .save(&self.path, pose, name, (id != "default").then_some(id))?;
                self.catalog(app, pose)?;
            }
            ["play", id] | ["play", id, _] => {
                let priority = args.get(2).map(|s| s.parse()).transpose()?.unwrap_or(1);
                pose.play(id, priority)?;
                self.session.save_look(&self.path, pose)?;
            }
            ["stop", kind] => {
                pose.stop(kind)?;
                self.session.save_look(&self.path, pose)?;
            }
            ["set", id, v] => pose.set_parameter(id, v.parse()?)?,
            ["reset", id] => pose.reset_parameter(id)?,
            ["place", x, y, steps] => {
                let origin = [x.parse()?, y.parse()?];
                let steps = steps.parse()?;
                let previous = app.controls.steps();
                app.controls.set_steps(steps);
                if app.controls.steps() != steps {
                    app.controls.set_steps(previous);
                    bail!("zoom steps out of range");
                }
                if let Err(e) = app.placement.place(origin, app.controls.zoom()) {
                    app.controls.set_steps(previous);
                    return Err(e);
                }
                app.controls.close();
                app.touch = Default::default();
            }
            ["pipewire", value] => {
                let enabled = match value {
                    "on" => true,
                    "off" => false,
                    _ => bail!("expected pipewire on|off"),
                };
                let next = (enabled && self.video.is_none())
                    .then(|| crate::video::Output::open(self.config.pipewire))
                    .transpose()?;
                self.session.set_pipewire(enabled)?;
                if !enabled || next.is_some() {
                    self.video = next;
                }
                self.video_error = None;
                self.catalog(app, pose)?;
            }
            ["pause"] => pose.set_paused(true),
            ["resume"] => pose.set_paused(false),
            ["lock"] | ["hide"] => {
                server.available()?;
                app.controls.close();
                app.placement.end();
                app.gaze = Some([0., 0.]);
                if args[0] == "hide" {
                    self.hidden = true
                } else {
                    self.locked = true
                }
            }
            ["unlock"] => self.locked = false,
            ["show"] => self.hidden = false,
            ["restore"] => {
                app.placement.restore();
                self.hidden = false;
                self.locked = false;
            }
            ["quit"] => {
                self.session.flush()?;
                app.closed = true;
            }
            _ => bail!("invalid command or arguments, see moelandctl --help"),
        }
        app.dirty = true;
        Ok(json!(true))
    }
}

impl Desktop {
    pub fn catalog(&self, app: &mut App, pose: &Pose) -> Result<()> {
        let mut menu = moeland_viewer::Catalog::default();
        for (kind, title) in [
            ("expression", "Faces"),
            ("motion", "Moves"),
            ("outfit", "Outfits"),
        ] {
            let entries = pose
                .commands()
                .iter()
                .filter(|c| c.kind == kind)
                .map(|c| (c.label.clone(), vec!["play".into(), c.id.clone()]))
                .collect();
            menu.add(title, Some(kind), entries);
        }
        let models = self
            .library
            .models
            .keys()
            .map(|id| {
                let name = id.strip_suffix(".model3.json").unwrap_or(id);
                let label =
                    name.split_once('/').map_or(
                        name,
                        |(folder, stem)| if folder == stem { stem } else { name },
                    );
                (label.to_owned(), id.clone())
            })
            .collect();
        let current = self
            .library
            .models
            .values()
            .position(|path| path == &self.path)
            .context("current model missing from index")?;
        menu.add_models(models, current);
        menu.add(
            "Desktop",
            None,
            vec![
                ("Enable click-through".into(), vec!["lock".into()]),
                ("Hide character".into(), vec!["hide".into()]),
                ("Refresh library".into(), vec!["refresh".into()]),
                if self.video.is_some() {
                    (
                        "Stop OBS output".into(),
                        vec!["pipewire".into(), "off".into()],
                    )
                } else {
                    (
                        "Start OBS output".into(),
                        vec!["pipewire".into(), "on".into()],
                    )
                },
            ],
        );
        menu.add(
            "Displays",
            None,
            app.outputs
                .values()
                .map(|(_, name)| (name.clone(), vec!["output".into(), name.clone()]))
                .collect(),
        );
        let settings = self.config.interaction;
        let mut options = Vec::new();
        for (key, title, value) in [
            ("idle", "Idle animation", settings.idle),
            ("gaze", "Follow pointer", settings.gaze),
            ("touch", "Tap reactions", settings.touch),
            ("stroke", "Head pats", settings.stroke),
            ("drag", "Drag and bounce", settings.drag),
        ] {
            options.push((
                format!("{title}    {}", if value { "On" } else { "Off" }),
                vec!["interaction".into(), key.into(), (!value).to_string()],
            ));
        }
        let intensity = ["Quiet", "Natural", "Lively"][settings.activity as usize - 1];
        options.push((
            format!("Activity    {intensity}"),
            vec![
                "interaction".into(),
                "activity".into(),
                (settings.activity % 3 + 1).to_string(),
            ],
        ));
        menu.add("Interaction settings", None, options);
        let mut events = Vec::new();
        for (name, title) in [
            ("happy", "Head tap"),
            ("shy", "Cheek tap"),
            ("nod", "Body tap"),
            ("stroke", "Head pat"),
            ("curious", "Curiosity"),
            ("surprise", "Surprise"),
            ("annoyed", "Annoyance"),
            ("greet", "Greeting"),
            ("idle", "Idle"),
            ("dizzy", "Circles"),
        ] {
            let current = pose.bindings().get(name);
            let label = pose
                .commands()
                .iter()
                .find(|c| Some(&c.id) == current)
                .map_or("Automatic", |c| &c.label);
            events.push((
                format!("{title} · {label}"),
                vec!["assign".into(), name.into(), title.into()],
            ));
        }
        menu.add("Customize interactions", None, events);
        app.controls.catalog.reopen(menu);
        Ok(())
    }
    pub fn font(&self, app: &App) -> Result<()> {
        let (path, index) = if let Some(p) = &self.config.font {
            (p.clone(), 0)
        } else {
            let result = std::process::Command::new("fc-match")
                .args([
                    "-f",
                    "%{file}\n%{index}",
                    // egui supplies the UI font. Prefer broad coverage for model labels.
                    "sans-serif:charset=6a21 8863 4eba 3042 30b7",
                ])
                .output()
                .context("fc-match or a configured font is required for the desktop menu")?;
            ensure!(result.status.success(), "font lookup failed");
            let s = String::from_utf8(result.stdout)?;
            let (p, index) = s.split_once('\n').context("missing system font")?;
            (PathBuf::from(p), index.parse()?)
        };
        let bytes = std::fs::read(&path).with_context(|| path.display().to_string())?;
        ttf_parser::Face::parse(&bytes, index)
            .with_context(|| format!("invalid font {} face {index}", path.display()))?;
        app.controls.font(bytes, index);
        Ok(())
    }
}
