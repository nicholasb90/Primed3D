use crate::{Face, History, Mesh, Rgb, quantize};
use anyhow::{Result, ensure};
use glam::DVec3;
use std::collections::HashMap;

pub struct ColourReduction {
    changes: Vec<(usize, Face)>,
    pub colours: usize,
}

impl Mesh {
    /// Prepare the colour edit without changing the current mesh.
    pub fn reduce_colours(&self, limit: usize, progress: impl Fn(f32)) -> Result<ColourReduction> {
        ensure!(
            matches!(limit, 4 | 5 | 8 | 16 | 32 | 64 | 128),
            "Unsupported colour count"
        );
        let (palette, lookup) = cluster_colours(self.faces.iter().map(|f| quantize(f.rgb)), limit);
        progress(0.5);
        let mut changes = Vec::new();
        if lookup.len() > limit {
            for (i, &face) in self.faces.iter().enumerate() {
                let next = face.paint(palette[lookup[&quantize(face.rgb)] as usize]);
                if next != face {
                    changes.try_reserve(1)?;
                    changes.push((i, next));
                }
                if i % 16384 == 0 {
                    progress(0.5 + 0.5 * i as f32 / self.faces.len() as f32);
                }
            }
        }
        progress(1.);
        Ok(ColourReduction {
            changes,
            colours: palette.len(),
        })
    }
}

impl History {
    /// Apply one undoable operation. The prepared changes become the undo record.
    pub fn apply_reduction(
        &mut self,
        mesh: &mut Mesh,
        mut reduction: ColourReduction,
    ) -> Result<bool> {
        if reduction.changes.is_empty() {
            return Ok(false);
        }
        ensure!(
            reduction
                .changes
                .last()
                .is_some_and(|(i, _)| *i < mesh.faces.len()),
            "The model changed before the palette could be applied"
        );
        self.commit();
        self.undo.try_reserve(1)?;
        for (i, face) in &mut reduction.changes {
            std::mem::swap(&mut mesh.faces[*i], face);
        }
        self.pending = Some(crate::Change {
            states: reduction.changes,
            photo: mesh.photo.clone(),
        });
        self.commit();
        Ok(true)
    }
}

pub fn cluster_colours(
    samples: impl Iterator<Item = Rgb>,
    k: usize,
) -> (Vec<Rgb>, HashMap<Rgb, u32>) {
    let mut counts = HashMap::new();
    let mut colours = vec![];
    for sample in samples {
        let count = counts.entry(sample).or_insert(0usize);
        if *count == 0 {
            colours.push(sample)
        }
        *count += 1;
    }
    if k == 0 || colours.len() <= k {
        return (
            colours.clone(),
            colours
                .into_iter()
                .enumerate()
                .map(|(i, c)| (c, i as u32))
                .collect(),
        );
    }
    colours.sort_by_key(|c| std::cmp::Reverse(counts[c]));
    let point = |c: Rgb| DVec3::from_array(c.map(f64::from));
    let nearest = |p: DVec3, centres: &[DVec3]| {
        centres
            .iter()
            .enumerate()
            .map(|(i, &v)| (i, p.distance_squared(v)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap()
    };
    let mut centres = vec![point(colours[0])];
    while centres.len() < k {
        let score = |c: &Rgb| nearest(point(*c), &centres).1 * counts[c] as f64;
        let best = colours
            .iter()
            .rev()
            .max_by(|a, b| score(a).total_cmp(&score(b)))
            .unwrap();
        centres.push(point(*best));
    }
    for _ in 0..40 {
        let mut sums = vec![(DVec3::ZERO, 0.); k];
        for &c in &colours {
            let p = point(c);
            let w = counts[&c] as f64;
            let s = &mut sums[nearest(p, &centres).0];
            s.0 += p * w;
            s.1 += w;
        }
        let mut moved = false;
        for (v, (s, n)) in centres.iter_mut().zip(sums) {
            if n > 0. {
                let mean = s / n;
                moved |= (*v - mean).abs().max_element() > 0.4;
                *v = mean;
            }
        }
        if !moved {
            break;
        }
    }
    let palette: Vec<Rgb> = centres
        .iter()
        .map(|c| c.to_array().map(|v| v.round() as u8))
        .collect();
    let centres: Vec<_> = palette.iter().copied().map(point).collect();
    let map = colours
        .into_iter()
        .map(|c| (c, nearest(point(c), &centres).0 as u32))
        .collect();
    (palette, map)
}
