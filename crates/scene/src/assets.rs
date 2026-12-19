use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct Wardrobe {
    pub outfits: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Group {
    pub name: String,
    pub ids: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Clip {
    pub file: String,
    pub name: Option<String>,
    pub fade_in_time: Option<f32>,
    pub fade_out_time: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Manifest {
    #[serde(default)]
    pub waifuland: Wardrobe,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub hit_areas: Vec<crate::interaction::Area>,
    version: u32,
    pub file_references: References,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct References {
    pub moeland_interaction: Option<String>,
    pub physics: Option<String>,
    pub pose: Option<String>,
    #[serde(default)]
    pub motions: BTreeMap<String, Vec<Clip>>,
    #[serde(default)]
    pub expressions: Vec<Clip>,
    moc: String,
    textures: Vec<String>,
}

pub(crate) fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    Ok(serde_json::from_slice(
        bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes),
    )?)
}

fn validate(path: &str) -> Result<String> {
    let name = path.trim_start_matches("./");
    ensure!(
        !name.contains([':', '\\', '\0']) && name.split('/').all(|p| !matches!(p, "" | "." | "..")),
        "invalid asset path {path:?}"
    );
    Ok(name.to_owned())
}

impl Manifest {
    pub fn load(json: &[u8]) -> Result<Self> {
        let mut m: Manifest = parse(json).context("invalid model3.json")?;
        ensure!(m.version == 3, "unsupported model version {}", m.version);
        let r = &mut m.file_references;
        ensure!(!r.textures.is_empty(), "missing textures");
        for p in std::iter::once(&mut r.moc)
            .chain(&mut r.textures)
            .chain(&mut r.physics)
            .chain(&mut r.moeland_interaction)
            .chain(&mut r.pose)
            .chain(
                r.motions
                    .values_mut()
                    .flatten()
                    .chain(&mut r.expressions)
                    .map(|c| &mut c.file),
            )
        {
            *p = validate(p)?;
        }
        Ok(m)
    }
    pub fn companions(&self) -> Vec<String> {
        let r = &self.file_references;
        let mut files: Vec<_> = r
            .physics
            .iter()
            .chain(&r.pose)
            .chain(&r.moeland_interaction)
            .chain(
                r.motions
                    .values()
                    .flatten()
                    .chain(&r.expressions)
                    .map(|c| &c.file),
            )
            .cloned()
            .collect();
        files.sort();
        files.dedup();
        files
    }
}

/// Ordered MOC and texture paths, relative to the model manifest.
pub fn references(json: &[u8]) -> Result<Vec<String>> {
    let r = Manifest::load(json)?.file_references;
    Ok(std::iter::once(r.moc).chain(r.textures).collect())
}

/// Distinct physics, pose, motion and expression JSON files in bundle order.
pub fn companions(json: &[u8]) -> Result<Vec<String>> {
    Ok(Manifest::load(json)?.companions())
}

/// Examine headers before Ayagami allocates any decoded images or GPU textures.
pub(crate) fn texture_budget(textures: &[Vec<u8>], device_limit: u32) -> Result<u64> {
    use image::ImageReader;
    use std::io::Cursor;
    let limit = device_limit.min(16384);
    let mut decoded = 0u64;
    ensure!(!textures.is_empty(), "missing model textures");
    for (i, bytes) in textures.iter().enumerate() {
        let (w, h) = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()?
            .into_dimensions()
            .with_context(|| format!("bad texture header at index {i}"))?;
        ensure!(
            w > 0 && h > 0 && w <= limit && h <= limit,
            "texture {i} is {w}×{h}, device limit {limit}"
        );
        decoded += u64::from(w) * u64::from(h) * 4;
        ensure!(
            decoded <= 512 * 1024 * 1024,
            "decoded RGBA textures exceed 512 MiB"
        );
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(name: &str) -> Result<Vec<String>> {
        let json = serde_json::json!({"Version":3, "FileReferences":{
            "Moc":name, "Textures":["b.png","tex/a.png"]}});
        references(json.to_string().as_bytes())
    }

    #[test]
    fn keeps_texture_indices() {
        assert_eq!(
            parse("./Café.moc3").unwrap(),
            ["Café.moc3", "b.png", "tex/a.png"]
        );
    }

    #[test]
    fn rejects_external_paths() {
        for path in ["", "../a", ".//a", "x/../a", "/a", "C:\\a", "https://a"] {
            assert!(parse(path).is_err(), "{path}");
        }
    }

    #[test]
    fn dimensions_are_checked_before_upload() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 8)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let files = [png.into_inner()];
        assert_eq!(texture_budget(&files, 8).unwrap(), 128);
        assert!(texture_budget(&files, 7).is_err());
        assert!(texture_budget(&[vec![1, 2, 3]], 8192).is_err());
    }
}
