//! Deterministic CPU reference for the WASM integration test and physics audit.
use anyhow::{Context, Result};
use moeland::ModelFiles;
use serde_json::json;
use std::path::Path;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let files = ModelFiles::read(Path::new(args.get(1).context("trace <model> [command]")?))?;
    let mut pose = files.data().pose()?;
    if let Some(id) = args.get(2) {
        pose.play(id, 1)?;
    }
    for i in 0..360 {
        match i {
            0 => pose.look_at(0.9, 0.65)?,
            30 => pose.look_at(-0.9, -0.65)?,
            60 => pose.look_at(0., 0.)?,
            _ => (),
        }
        pose.advance(1. / 60.)?;
        println!("{}", json!({"frame":i,"parameters":pose.parameters()}));
    }
    Ok(())
}
