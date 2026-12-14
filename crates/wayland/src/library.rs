use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub remember: Option<bool>,
    pub pipewire: crate::video::Settings,
    pub interaction: moeland_scene::InteractionSettings,
    pub model: Option<PathBuf>,
    pub library: Option<PathBuf>,
    pub output: Option<String>,
    pub tray: bool,
    pub paused: bool,
    pub locked: bool,
    pub local_gaze: bool,
    pub cursor_units: crate::tracking::Units,
    pub font: Option<PathBuf>,
}
impl Config {
    pub fn directory() -> Result<PathBuf> {
        let base = match env::var_os("XDG_CONFIG_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(env::var_os("HOME").context("HOME required")?).join(".config"),
        };
        Ok(base.join("moeland"))
    }
    pub fn read() -> Result<Self> {
        let path = Self::directory()?.join("config.toml");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let s = fs::read_to_string(&path)?;
        toml::from_str(&s).with_context(|| path.display().to_string())
    }
}

/// Only inspect manifests while indexing. Textures and animations are opened on selection.
pub struct Library {
    root: PathBuf,
    pub models: BTreeMap<String, PathBuf>,
}
impl Library {
    pub fn open(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let mut models = BTreeMap::new();
        let mut pending = vec![root.clone()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(&dir)? {
                let e = entry?;
                let ty = e.file_type()?;
                if ty.is_dir() {
                    pending.push(e.path());
                    continue;
                }
                if !ty.is_file() || !e.file_name().to_string_lossy().ends_with(".model3.json") {
                    continue;
                }
                let path = e.path();
                ensure!(
                    e.metadata()?.len() <= 8 * 1024 * 1024,
                    "manifest exceeds 8 MiB: {}",
                    path.display()
                );
                moeland_scene::references(&fs::read(&path)?)
                    .with_context(|| path.display().to_string())?;
                let id = path
                    .strip_prefix(&root)?
                    .to_str()
                    .context("non UTF-8 model name")?
                    .to_owned();
                models.insert(id, path);
            }
        }
        Ok(Self { root, models })
    }
    pub fn search(&self, query: &str) -> Vec<&String> {
        let needle = query.to_lowercase();
        self.models
            .keys()
            .filter(|k| k.to_lowercase().contains(&needle))
            .collect()
    }
    pub fn refresh(&mut self, selected: &Path) -> Result<()> {
        let next = Self::open(&self.root)?;
        ensure!(
            next.models.values().any(|p| p == selected),
            "current selection no longer indexed, load another model before refreshing"
        );
        *self = next;
        Ok(())
    }
}
