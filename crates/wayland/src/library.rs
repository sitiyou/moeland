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
        xdg_dir("XDG_CONFIG_HOME", ".config")
    }
    fn library_root(&self, selected: Option<&Path>) -> Result<PathBuf> {
        if let Some(dir) = &self.library {
            return canonical(dir);
        }

        let dir = xdg_dir("XDG_DATA_HOME", ".local/share")?.join("models");
        fs::create_dir_all(&dir)
            .with_context(|| format!("creating model library {}", dir.display()))?;
        // Resolve both sides before comparing a linked library with a saved model.
        let root = canonical(&dir)?;
        if let Some(path) = selected
            && !path.starts_with(&root)
        {
            let parent = path.parent().context("model parent")?;
            eprintln!(
                "Opening a standalone model outside {}. Browsing {}",
                dir.display(),
                parent.display()
            );
            return Ok(parent.to_path_buf());
        }
        Ok(root)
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

fn xdg_dir(variable: &str, default: &str) -> Result<PathBuf> {
    let base = match env::var_os(variable).filter(|p| !p.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(env::var_os("HOME").context("HOME required")?).join(default),
    };
    ensure!(
        base.is_absolute(),
        "{variable} must resolve to an absolute path"
    );
    Ok(base.join("moeland"))
}

fn canonical(path: &Path) -> Result<PathBuf> {
    path.canonicalize()
        .with_context(|| path.display().to_string())
}

/// Only inspect manifests while indexing. Textures and animations are opened on selection.
pub struct Library {
    root: PathBuf,
    pub models: BTreeMap<String, PathBuf>,
}
impl Library {
    pub fn startup(config: &Config, selected: Option<&Path>) -> Result<(Self, PathBuf)> {
        let selected = selected.map(canonical).transpose()?;
        if let Some(path) = &selected {
            ensure!(
                path.metadata()?.is_file(),
                "expected a model file at {}",
                path.display()
            );
        }
        let root = config.library_root(selected.as_deref())?;
        let library = Self::open(&root)
            .with_context(|| format!("indexing model library {}", root.display()))?;
        let path = match selected {
            Some(path) => {
                ensure!(
                    library.models.values().any(|p| *p == path),
                    "model outside indexed library {}: {}",
                    root.display(),
                    path.display()
                );
                path
            }
            None => library.models.values().next().cloned().with_context(|| {
                format!(
                    "No models in {}. Add a folder with a .model3.json file or pass a manifest path.",
                    root.display()
                )
            })?,
        };
        Ok((library, path))
    }

    fn open(root: &Path) -> Result<Self> {
        let mut models = BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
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
                    .strip_prefix(root)?
                    .to_str()
                    .context("non UTF-8 model name")?
                    .to_owned();
                models.insert(id, path);
            }
        }
        Ok(Self {
            root: root.to_path_buf(),
            models,
        })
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
