//! Persist explicit desktop choices. No animation clock, preview, transient
//! interaction, or GPU state belongs in this file.
use crate::{App, Placement};
use anyhow::{Context, Result, ensure};
use moeland_scene::{InteractionSettings, Pose, Scene};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    model: Option<PathBuf>,
    output: Option<String>,
    interaction: Option<InteractionSettings>,
    looks: BTreeMap<PathBuf, Look>,
    screens: BTreeMap<String, View>,
    pipewire: Option<bool>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Look {
    expression: Option<Choice>,
    outfit: Option<Choice>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    id: String,
    label: String,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct View {
    origin: [i32; 2],
    steps: i32,
    work: [u32; 2],
}

#[derive(Default)]
pub struct Session {
    file: Option<PathBuf>,
    state: State,
    deadline: Option<Instant>,
}

impl Session {
    pub fn open(remember: bool) -> Result<Self> {
        if !remember {
            return Ok(Self::default());
        }
        let base = match env::var_os("XDG_STATE_HOME").filter(|p| !p.is_empty()) {
            Some(p) => PathBuf::from(p),
            None => {
                PathBuf::from(env::var_os("HOME").context("HOME required")?).join(".local/state")
            }
        };
        ensure!(base.is_absolute(), "state directory must be absolute");
        Self::read(base.join("moeland/session.json"))
    }

    fn read(file: PathBuf) -> Result<Self> {
        let state = if file.try_exists()? {
            serde_json::from_slice(&fs::read(&file)?).with_context(|| {
                format!("invalid {}, use --no-remember to bypass", file.display())
            })?
        } else {
            State::default()
        };
        Ok(Self {
            file: Some(file),
            state,
            deadline: None,
        })
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn model(&self) -> Option<PathBuf> {
        self.state.model.clone()
    }

    pub fn output(&self) -> Option<&str> {
        self.state.output.as_deref()
    }

    pub fn interaction(&self) -> Option<InteractionSettings> {
        self.state.interaction
    }

    pub fn set_interaction(&mut self, settings: InteractionSettings) -> Result<()> {
        self.edit(|state| state.interaction = Some(settings))
    }

    pub fn pipewire(&self) -> Option<bool> {
        self.state.pipewire
    }

    pub fn set_pipewire(&mut self, enabled: bool) -> Result<()> {
        self.edit(|state| state.pipewire = Some(enabled))
    }

    // Restore without a fade from the default expression, including on a
    // paused first frame. An ID alone can refer to a different item after export.
    pub fn restore_look(&self, path: &Path, scene: &mut Scene) -> Result<()> {
        let Some(look) = self.state.looks.get(path) else {
            return Ok(());
        };
        let paused = scene.pose().paused();
        scene.pose_mut().set_paused(true);
        for (kind, choice) in [("expression", &look.expression), ("outfit", &look.outfit)] {
            if let Some(choice) = choice {
                ensure!(
                    scene
                        .pose()
                        .commands()
                        .iter()
                        .any(|c| c.kind == kind && c.id == choice.id && c.label == choice.label),
                    "saved {kind} {} ({}) changed in {}. Check session.json or use --no-remember",
                    choice.id,
                    choice.label,
                    path.display()
                );
                scene.choose(&choice.id)?;
            }
        }
        scene.pose_mut().set_paused(paused);
        Ok(())
    }

    pub fn select(&mut self, path: &Path, output: &str) -> Result<()> {
        self.edit(|state| {
            state.model = Some(path.to_owned());
            state.output = Some(output.to_owned());
        })
    }

    pub fn save_look(&mut self, path: &Path, pose: &Pose) -> Result<()> {
        let mut look = Look::default();
        let selected = pose.selected();
        for cmd in pose
            .commands()
            .iter()
            .filter(|c| selected.contains(&c.id.as_str()))
        {
            let field = match cmd.kind {
                "expression" => &mut look.expression,
                "outfit" => &mut look.outfit,
                _ => continue,
            };
            *field = Some(Choice {
                id: cmd.id.clone(),
                label: cmd.label.clone(),
            });
        }
        self.edit(|state| {
            if look == Look::default() {
                state.looks.remove(path);
            } else {
                state.looks.insert(path.to_owned(), look);
            }
        })
    }

    pub fn restore_view(&self, output: &str, app: &mut App) -> Result<()> {
        if let Some(saved) = self.state.screens.get(output) {
            ensure!(
                saved
                    .work
                    .iter()
                    .all(|n| (1..=i32::MAX as u32 / 4).contains(n)),
                "invalid saved screen dimensions"
            );
            app.controls.set_steps(saved.steps);
            ensure!(app.controls.steps() == saved.steps, "invalid saved zoom");
            let mut placement = Placement::initial(saved.work);
            placement
                .place(saved.origin, app.controls.zoom())
                .context("invalid saved position")?;
            placement.resize(app.placement.work, app.controls.zoom());
            app.placement = placement;
        }
        Ok(())
    }

    // Coalesce wheel bursts and wait for button release. Wake the poll loop
    // for the final write even if animation is paused or hidden.
    pub fn track_view(&mut self, output: &str, app: &App) {
        if self.file.is_none() || app.placement.dragging() {
            return;
        }
        let view = View {
            origin: app.placement.origin,
            steps: app.controls.steps(),
            work: app.placement.work,
        };
        if self.state.screens.get(output) != Some(&view) {
            self.state.screens.insert(output.to_owned(), view);
            self.deadline = Some(Instant::now() + Duration::from_millis(250));
        }
    }

    pub fn delay(&self) -> Option<Duration> {
        self.deadline
            .map(|t| t.saturating_duration_since(Instant::now()))
    }

    pub fn flush(&mut self) -> Result<()> {
        if let (Some(file), Some(_)) = (&self.file, self.deadline) {
            write_json(file, &self.state)?;
            self.deadline = None;
        }
        Ok(())
    }

    fn edit(&mut self, change: impl FnOnce(&mut State)) -> Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut next = self.state.clone();
        change(&mut next);
        if next != self.state {
            write_json(file, &next)?;
            self.state = next;
            self.deadline = None;
        }
        Ok(())
    }
}

pub fn write_json(file: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    let save = || -> Result<()> {
        fs::create_dir_all(file.parent().context("missing parent directory")?)?;
        let pending = file.with_extension(format!("{}.tmp", std::process::id()));
        let mut out = fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&pending)?;
        if let Err(error) = out
            .write_all(&bytes)
            .and_then(|()| out.sync_all())
            .and_then(|()| fs::rename(&pending, file))
        {
            fs::remove_file(&pending).with_context(|| format!("saving failed: {error}"))?;
            return Err(error.into());
        }
        Ok(())
    };
    save().with_context(|| format!("saving {}", file.display()))
}
