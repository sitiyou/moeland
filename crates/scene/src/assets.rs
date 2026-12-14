use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Manifest {
    version: u32,
    file_references: References,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct References {
    moc: String,
    textures: Vec<String>,
}

/// Ordered MOC and texture paths, relative to the model manifest.
pub fn references(json: &[u8]) -> Result<Vec<String>> {
    let manifest: Manifest = serde_json::from_slice(json).context("invalid model3.json")?;
    ensure!(
        manifest.version == 3,
        "unsupported model version {}",
        manifest.version
    );
    let References { moc, textures } = manifest.file_references;
    ensure!(!textures.is_empty(), "missing textures");
    std::iter::once(moc)
        .chain(textures)
        .map(|path| {
            let name = path.trim_start_matches("./");
            ensure!(
                !name.contains([':', '\\', '\0'])
                    && name.split('/').all(|part| !matches!(part, "" | "." | "..")),
                "invalid asset path {path:?}"
            );
            Ok(name.to_owned())
        })
        .collect()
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
            parse("./衣装.moc3").unwrap(),
            ["衣装.moc3", "b.png", "tex/a.png"]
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
