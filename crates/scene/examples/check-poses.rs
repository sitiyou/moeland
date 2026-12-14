//! Validate parameter metadata and sample poses without a graphics device.
use anyhow::{Context, Result, ensure};
use ayagami::file::ParsedModel;
use moeland_scene::Pose;
use std::{fs::File, io::BufReader, path::Path};

fn check(path: &Path) -> Result<usize> {
    let model = ParsedModel::load(&mut BufReader::new(File::open(path)?))?;
    let mut pose = Pose::from_model(&model)?;
    pose.look_at(1., -1.)?;
    for _ in 0..45 {
        pose.advance(0.1)?;
        for p in pose.parameters() {
            ensure!(
                (p.min..=p.max).contains(&p.value),
                "{} outside range: {}",
                p.id,
                p.value
            );
        }
    }
    Ok(pose.parameters().len())
}

fn main() -> Result<()> {
    let mut count = 0;
    let mut errors = 0;
    let mut parameters = 0;
    for file in std::env::args_os().skip(1) {
        let path = Path::new(&file);
        count += 1;
        match check(path).with_context(|| path.display().to_string()) {
            Ok(n) => parameters += n,
            Err(e) => {
                eprintln!("{e:#}");
                errors += 1;
            }
        }
    }
    ensure!(count > 0, "pass one or more .moc3 files");
    println!("{count} models, {parameters} parameters, {errors} failures");
    ensure!(errors == 0, "pose checks failed");
    Ok(())
}
