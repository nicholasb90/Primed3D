//! Local geometry benchmark. Keep rendering and file chooser overhead out of these numbers.
use anyhow::Result;
use primed_core::{Brush, History, center};
use std::{path::Path, time::Instant};
fn main() -> Result<()> {
    let path = std::env::args().nth(1).expect("fixture path");
    let start = Instant::now();
    let mut m = primed_io::load(Path::new(&path))?;
    let load = start.elapsed();
    let mut h = History::default();
    let mut times = Vec::new();
    let mut changes = 0;
    for n in 0..100 {
        let start = Instant::now();
        let id = (n * m.faces.len() / 100 + 16384) % m.faces.len();
        let pos = center(m.tris[id]);
        let before = m.faces[id];
        let paint = [32, 54, 175];
        let hits = m.query(id, Brush::Sphere(pos, 2.0));
        if n == 0 && m.faces.len() > 16384 {
            assert!(hits.iter().any(|&i| i < 16384) && hits.iter().any(|&i| i >= 16384))
        }
        changes += hits.len();
        for i in hits {
            let f = m.faces[i].paint(paint);
            h.edit(&mut m, i, f)?;
        }
        assert!(h.commit());
        assert_eq!(m.faces[id].rgb, paint);
        times.push(start.elapsed());
        h.step(&mut m, false)?;
        assert_eq!(m.faces[id], before);
        h.dirty.clear();
    }
    times.sort();
    println!(
        "{} faces, load {:?}, 100 stroke samples, {} hits, p50 {:?}, p95 {:?}",
        m.tris.len(),
        load,
        changes,
        times[49],
        times[94]
    );
    Ok(())
}
