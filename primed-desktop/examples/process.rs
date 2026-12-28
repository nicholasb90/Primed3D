use anyhow::{Context, Result};
use primed_export::{Mode, Settings};
use std::{path::Path, time::Instant};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let path = Path::new(args.get(1).context("Expect input model, mode, output")?);
    let timer = Instant::now();
    let mesh = primed_io::load(path)?;
    let load = timer.elapsed();
    let timer = Instant::now();
    let mode = Mode::ALL
        .into_iter()
        .find(|m| m.name().eq_ignore_ascii_case(&args[2]))
        .context("Unknown mode")?;
    let out = primed_export::process(
        &mesh,
        "colour",
        &Settings {
            mode,
            ..Default::default()
        },
        |_| {},
    )?;
    let elapsed = timer.elapsed();
    out.save(Path::new(&args[3]))?;
    println!(
        "{} faces in {load:?}, {} triangles in {elapsed:?}",
        mesh.faces.len(),
        out.triangles
    );
    Ok(())
}
