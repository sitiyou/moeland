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
}
