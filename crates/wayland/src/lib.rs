pub mod ipc;
use anyhow::{Context, Result, ensure};
use moeland_scene::{ModelData, references};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct ModelFiles {
    pub bundle: Vec<Vec<u8>>,
    moc: Vec<u8>,
    textures: Vec<Vec<u8>>,
}

pub fn asset_path(root: &Path, name: &str) -> Result<PathBuf> {
    let file = root
        .join(name)
        .canonicalize()
        .with_context(|| name.to_owned())?;
    ensure!(
        file.starts_with(root),
        "asset escapes model directory: {name}"
    );
    Ok(file)
}

pub fn read_relative(root: &Path, name: &str, remaining: &mut u64) -> Result<Vec<u8>> {
    let file = asset_path(root, name)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= *remaining,
        "not a regular file or asset budget exceeded: {name}"
    );
    *remaining -= meta.len();
    fs::read(file).with_context(|| name.to_owned())
}

impl ModelFiles {
    pub fn read(path: &Path) -> Result<Self> {
        let path = path
            .canonicalize()
            .with_context(|| path.display().to_string())?;
        let root = path.parent().context("manifest has no parent")?;
        ensure!(
            path.metadata()?.len() <= 8 * 1024 * 1024,
            "manifest exceeds 8 MiB"
        );
        let manifest = fs::read(&path)?;
        let mut remaining = 512 * 1024 * 1024;
        let mut files = references(&manifest)?
            .into_iter()
            .map(|name| read_relative(root, &name, &mut remaining));
        let moc = files.next().context("missing MOC3")??;
        let textures = files.collect::<Result<Vec<_>>>()?;
        let names = moeland_scene::companions(&manifest)?;
        let mut bundle = vec![manifest];
        for name in names {
            bundle.push(read_relative(root, &name, &mut remaining)?);
        }
        Ok(Self {
            bundle,
            moc,
            textures,
        })
    }
    pub fn data(&self) -> ModelData<'_> {
        ModelData {
            bundle: Some(&self.bundle),
            moc: &self.moc,
            textures: &self.textures,
        }
    }
}
