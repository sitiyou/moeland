//! Per-model interaction choices, separate from the user's model library.
use anyhow::{Context, Result};
use moeland_scene::Pose;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

type Rules = BTreeMap<String, String>;
pub struct Bindings {
    file: PathBuf,
    models: BTreeMap<PathBuf, Rules>,
}

impl Bindings {
    pub fn read(file: PathBuf) -> Result<Self> {
        let models = if file.try_exists()? {
            serde_json::from_slice(&fs::read(&file)?).with_context(|| file.display().to_string())?
        } else {
            BTreeMap::new()
        };
        Ok(Self { file, models })
    }

    pub fn apply(&self, model: &Path, pose: &mut Pose) -> Result<()> {
        if let Some(rules) = self.models.get(model) {
            for (event, id) in rules {
                pose.bind(event, Some(id)).with_context(|| {
                    format!("{}: {} for {}", self.file.display(), event, model.display())
                })?;
            }
        }
        Ok(())
    }

    pub fn save(
        &mut self,
        model: &Path,
        pose: &mut Pose,
        name: &str,
        id: Option<&str>,
    ) -> Result<()> {
        let mut next = pose.clone();
        next.bind(name, id)?;
        let mut models = self.models.clone();
        if next.bindings().is_empty() {
            models.remove(model);
        } else {
            models.insert(model.to_owned(), next.bindings().clone());
        }
        if models == self.models {
            return Ok(());
        }
        let bytes = serde_json::to_vec_pretty(&models)?;
        fs::create_dir_all(self.file.parent().context("bindings directory")?)?;
        let pending = self
            .file
            .with_extension(format!("{}.tmp", std::process::id()));
        let mut f = fs::File::create_new(&pending)?;
        if let Err(e) = f
            .write_all(&bytes)
            .and_then(|()| f.sync_all())
            .and_then(|()| fs::rename(&pending, &self.file))
        {
            fs::remove_file(&pending).with_context(|| format!("saving bindings failed: {e}"))?;
            return Err(e.into());
        }
        self.models = models;
        *pose = next;
        Ok(())
    }
}
