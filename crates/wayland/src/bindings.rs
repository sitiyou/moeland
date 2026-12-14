//! Per-model interaction choices, separate from the user's model library.
use anyhow::{Context, Result};
use moeland_scene::Pose;
use std::{
    collections::BTreeMap,
    fs,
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
        crate::session::write_json(&self.file, &models)?;
        self.models = models;
        *pose = next;
        Ok(())
    }
}
