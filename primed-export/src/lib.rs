mod archive;
mod colour;
use anyhow::{Result, ensure};
pub use colour::{Mode, Settings};
use glam::DVec3;
use primed_core::{Mesh, Rgb, quantize};
use rayon::prelude::*;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub struct Output {
    pub file: NamedTempFile,
    pub triangles: u32,
    pub vertices: u32,
    pub layers: usize,
    pub counts: Vec<u32>,
}
impl Output {
    pub fn save(&self, path: &Path) -> Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut dst = NamedTempFile::new_in(parent)?;
        std::io::copy(&mut self.file.reopen()?, &mut dst)?;
        dst.as_file().sync_all()?;
        dst.persist(path)?;
        Ok(())
    }
}
const H: f64 = 0.08;
const LIMIT: u32 = i32::MAX as u32;
type Triangle = [DVec3; 3];

fn clip(t: Triangle, z: f64, mut emit: impl FnMut(Triangle)) {
    let mut a = [DVec3::ZERO; 6];
    a[..3].copy_from_slice(&t);
    let mut len = 3;
    for (plane, sign) in [(z, 1.), (z + H, -1.)] {
        let mut b = [DVec3::ZERO; 6];
        let mut n = 0;
        for i in 0..len {
            let p = a[i];
            let q = a[(i + 1) % len];
            let inside = |v: DVec3| (v.z - plane) * sign >= -1e-8;
            if inside(p) {
                b[n] = p;
                n += 1
            }
            if inside(p) != inside(q) {
                let d = q - p;
                let u = if d.z.abs() < 1e-12 {
                    0.
                } else {
                    (plane - p.z) / d.z
                };
                b[n] = DVec3::new(p.x + u * d.x, p.y + u * d.y, plane);
                n += 1;
            }
        }
        if n < 3 {
            return;
        }
        a = b;
        len = n;
    }
    for i in 1..len - 1 {
        emit([a[0], a[i], a[i + 1]])
    }
}

type Key = [i64; 3];
struct Weld {
    map: HashMap<Key, u32>,
    db: Option<rusqlite::Connection>,
    limit: usize,
}
impl Weld {
    fn id(&mut self, key: Key, fresh: u32) -> Result<u32> {
        if self.db.is_none() && self.map.len() >= self.limit {
            // SQLite's empty filename creates a private temporary database.
            let db = rusqlite::Connection::open("")?;
            db.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA cache_size=-16384;
                CREATE TABLE ids(x INTEGER,y INTEGER,z INTEGER,id INTEGER, PRIMARY KEY(x,y,z)) WITHOUT ROWID; BEGIN;")?;
            {
                let mut stmt = db.prepare("INSERT INTO ids VALUES (?,?,?,?)")?;
                for ([x, y, z], id) in self.map.drain() {
                    stmt.execute((x, y, z, id))?;
                }
            }
            self.map = HashMap::new();
            self.db = Some(db);
        }
        if let Some(db) = &self.db {
            let [x, y, z] = key;
            if db
                .prepare_cached("INSERT OR IGNORE INTO ids VALUES (?,?,?,?)")?
                .execute((x, y, z, fresh))?
                == 1
            {
                return Ok(fresh);
            }
            return Ok(db
                .prepare_cached("SELECT id FROM ids WHERE x=? AND y=? AND z=?")?
                .query_row(key, |r| r.get(0))?);
        }
        Ok(*self.map.entry(key).or_insert(fresh))
    }
}
struct Spool {
    weld: Weld,
    vertices: BufWriter<File>,
    triangles: BufWriter<File>,
    nv: u32,
    nt: u32,
    counts: Vec<u32>,
}
impl Spool {
    fn push(&mut self, t: Triangle, material: u32) -> Result<()> {
        let mut ids = [0; 3];
        for (i, p) in t.into_iter().enumerate() {
            ensure!(
                p.abs().max_element() < 9.22e12,
                "Coordinates exceed welding precision"
            );
            let key = p.to_array().map(|v| (v * 1e6 + 0.5).floor() as i64);
            ids[i] = self.weld.id(key, self.nv)?;
            if ids[i] == self.nv {
                ensure!(self.nv < LIMIT, "3MF vertex limit reached");
                for v in p.to_array() {
                    self.vertices.write_all(&v.to_le_bytes())?
                }
                self.nv += 1;
            }
        }
        let [a, b, c] = ids;
        if a != b && b != c && a != c {
            ensure!(self.nt < LIMIT, "3MF triangle limit reached");
            for v in [a, b, c, material] {
                self.triangles.write_all(&v.to_le_bytes())?
            }
            self.nt += 1;
            self.counts[material as usize] += 1;
        }
        Ok(())
    }
}
// A slicer can only assign one material to a triangle. Bisect long edges
// during export, not editing. Splitting by length on both sides of UV seams
// and painted boundaries gives neighbouring triangles the same edge vertices.
const TEXTURE_SPACING: f64 = 0.4;
fn print_faces(m: &Mesh, refine: bool) -> impl Iterator<Item = (usize, Triangle)> + '_ {
    let mut source = m.tris.iter().enumerate();
    let mut stack = Vec::new();
    std::iter::from_fn(move || {
        loop {
            let (face, t) = stack
                .pop()
                .or_else(|| source.next().map(|(i, tri)| (i, tri.map(|v| v.as_dvec3()))))?;
            if refine {
                let mut longest = TEXTURE_SPACING * TEXTURE_SPACING;
                let mut split = None;
                for j in 0..3 {
                    let len = t[j].distance_squared(t[(j + 1) % 3]);
                    if len > longest {
                        split = Some(j);
                        longest = len;
                    }
                }
                if let Some(j) = split {
                    let (a, b, c) = (t[j], t[(j + 1) % 3], t[(j + 2) % 3]);
                    let mid = (a + b) * 0.5;
                    stack.push((face, [mid, b, c]));
                    stack.push((face, [a, mid, c]));
                    continue;
                }
            }
            return Some((face, t));
        }
    })
}
fn surface_colour(m: &Mesh, face: usize, t: Triangle) -> Rgb {
    m.texture_sample(face, (t[0] + t[1] + t[2]) / 3.)
        .map(quantize)
        .unwrap_or(m.faces[face].print)
}
struct Work {
    tri: Triangle,
    face: usize,
    start: usize,
    end: usize,
    whole: bool,
    foot: bool,
}
fn generate(m: &Mesh, w: &Work, base: f64, solid: bool) -> Vec<(Triangle, Rgb, usize)> {
    let i = w.face;
    let f = m.faces[i];
    let tri = w.tri;
    let mut result = Vec::new();
    for layer in w.start..w.end {
        let mut add = |t: Triangle| {
            let mut c = surface_colour(m, i, t);
            if !solid
                && f.photo
                && let Some(photo) = &m.photo
                && let Some(rgb) = photo.sample(((t[0] + t[1] + t[2]) / 3.).as_vec3())
            {
                c = quantize(rgb)
            }
            result.push((t, c, layer))
        };
        if w.whole {
            add(tri)
        } else if w.foot {
            clip(tri, base - H, add)
        } else {
            clip(tri, base + layer as f64 * H, add)
        }
    }
    result
}

pub fn process(m: &Mesh, name: &str, opt: &Settings, progress: impl Fn(f32)) -> Result<Output> {
    run(m, name, opt, progress, 500_000, 16384)
}
fn run(
    m: &Mesh,
    name: &str,
    opt: &Settings,
    progress: impl Fn(f32),
    threshold: usize,
    budget: usize,
) -> Result<Output> {
    let solid = opt.mode == Mode::Solid;
    let refine = m.textures.is_some() && m.faces.iter().any(|f| f.textured);
    if refine {
        let max_edge = m.size().max_element() as f64;
        ensure!(max_edge.is_finite(), "Invalid mesh extent");
        let min_faces = m
            .tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|p| p.as_dvec3());
                (b - a).cross(c - a).length() / (TEXTURE_SPACING * TEXTURE_SPACING)
            })
            .sum::<f64>();
        ensure!(
            min_faces <= LIMIT as f64,
            "Textured output would exceed the 3MF mesh limit. Check the model size in millimetres."
        );
    }
    let (palette, lookup) = if solid {
        colour::solid(
            print_faces(m, refine).map(|(face, t)| surface_colour(m, face, t)),
            opt.palette,
        )
    } else {
        (opt.channels(), HashMap::new())
    };
    let mut dither = colour::Dither::new(opt);
    let mut out = Spool {
        weld: Weld {
            map: HashMap::new(),
            db: None,
            limit: threshold,
        },
        vertices: BufWriter::new(tempfile::tempfile()?),
        triangles: BufWriter::new(tempfile::tempfile()?),
        nv: 0,
        nt: 0,
        counts: vec![0; palette.len()],
    };
    let (low, high) = m.bounds();
    let min = low.z as f64;
    let base = min + H / 2.;
    let layers = if solid {
        1
    } else {
        (((high.z as f64 - min) / H).ceil() as usize).max(1)
    };
    ensure!(
        layers <= LIMIT as usize,
        "Layer count exceeds supported 3MF output range"
    );
    let mut batch = vec![];
    let mut size = 0;
    let mut flush = |batch: &mut Vec<Work>| -> Result<()> {
        // Indexed parallel iteration keeps the source order regardless of worker count.
        let rows: Vec<_> = batch
            .par_iter()
            .map(|w| generate(m, w, base, solid))
            .collect();
        for (t, c, layer) in rows.into_iter().flatten() {
            let material = if solid {
                lookup[&c]
            } else {
                dither.material(c, layer)
            };
            out.push(t, material)?;
        }
        batch.clear();
        Ok(())
    };
    for (face, tri) in print_faces(m, refine) {
        let z = tri.map(|p| p.z);
        let a = z[0].min(z[1]).min(z[2]);
        let b = z[0].max(z[1]).max(z[2]);
        let mut start = ((a - base) / H).floor() as usize;
        let last = (((b - base) / H).ceil() as usize).min(layers - 1);
        let whole = solid || start >= last;
        if whole {
            start = if solid {
                0
            } else {
                ((((a + b) * 0.5 - base) / H).floor() as usize).min(layers - 1)
            }
        }
        let end = if whole { start + 1 } else { last + 1 };
        // Preserve the web layer grid. Add the missing first half-layer independently.
        if !whole && a < base && b > base {
            batch.push(Work {
                tri,
                face,
                start: 0,
                end: 1,
                whole: false,
                foot: true,
            });
            size += 1;
        }
        while start < end {
            let stop = (start + 256).min(end);
            batch.push(Work {
                tri,
                face,
                start,
                end: stop,
                whole,
                foot: false,
            });
            size += stop - start;
            if size >= budget {
                flush(&mut batch)?;
                size = 0;
                progress(0.7 * face as f32 / m.tris.len() as f32);
            }
            start = stop;
        }
    }
    flush(&mut batch)?;
    ensure!(out.nt > 0, "Model contains no printable triangles");
    progress(0.7);
    let Spool {
        weld,
        vertices,
        triangles,
        nv,
        nt,
        counts,
    } = out;
    drop(weld);
    let mut file = NamedTempFile::new()?;
    let spool = [vertices, triangles].map(|w| -> Result<_> {
        let mut f = w.into_inner()?;
        f.rewind()?;
        Ok(BufReader::new(f))
    });
    let [v, t] = spool;
    let data = archive::Records {
        verts: v?,
        tris: t?,
        nv,
        nt,
    };
    archive::write(file.as_file_mut(), data, name, &palette, solid, &progress)?;
    file.as_file_mut().sync_all()?;
    progress(1.);
    Ok(Output {
        file,
        triangles: nt,
        vertices: nv,
        layers,
        counts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use primed_core::Face;
    fn tetrahedron() -> Mesh {
        let [a, b, c, d] = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z * 30.];
        Mesh::new(
            vec![[a, c, b], [a, b, d], [b, c, d], [c, a, d]],
            vec![Face::new(Some([128, 64, 255])); 4],
        )
        .unwrap()
    }
    fn xml(out: &Output) -> String {
        let mut zip = zip::ZipArchive::new(out.file.reopen().unwrap()).unwrap();
        let mut s = String::new();
        zip.by_name("3D/3dmodel.model")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        s
    }
    #[test]
    fn sqlite_and_batches_preserve_geometry() {
        let mesh = tetrahedron();
        for mode in Mode::ALL {
            let settings = Settings {
                mode,
                ..Default::default()
            };
            let make = |threads, n, b| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .unwrap()
                    .install(|| run(&mesh, "A&B", &settings, |_| {}, n, b).unwrap())
            };
            let a = make(1, 2, 1);
            let b = make(4, 100000, 4096);
            assert_eq!(xml(&a), xml(&b));
            assert!(xml(&a).contains("A&amp;B"));
            let reopened = primed_io::read_3mf(a.file.reopen().unwrap()).unwrap();
            let mut edges = HashMap::new();
            for tri in reopened.tris {
                for j in 0..3 {
                    let key = |p: Vec3| p.to_array().map(|v| (v * 1e6).round() as i64);
                    let x = key(tri[j]);
                    let y = key(tri[(j + 1) % 3]);
                    *edges.entry((x.min(y), x.max(y))).or_insert(0) += 1;
                }
            }
            assert!(
                edges.values().all(|&count| count == 2),
                "open surface for {mode:?}"
            );
        }
    }
    #[test]
    fn solid_round_trip_save_and_retry() {
        let mesh = tetrahedron();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("révision.3mf");
        let out = process(
            &mesh,
            "solid",
            &Settings {
                mode: Mode::Solid,
                ..Default::default()
            },
            |_| {},
        )
        .unwrap();
        assert!(out.save(&dir.path().join("absent/file.3mf")).is_err());
        for _ in 0..2 {
            out.save(&path).unwrap();
        }
        let loaded = primed_io::load(&path).unwrap();
        assert_eq!(mesh.tris, loaded.tris);
        assert_eq!(mesh.faces, loaded.faces);
    }
    #[test]
    fn calibrated_palette_does_not_change_mixing() {
        let a = Settings {
            mode: Mode::Wkcmy,
            ..Default::default()
        };
        let mut b = a.clone();
        b.colours[1] = [8, 9, 10];
        let mut x = colour::Dither::new(&a);
        let mut y = colour::Dither::new(&b);
        for i in 0..500 {
            assert_eq!(x.material([0, 28, 96], i), y.material([0, 28, 96], i))
        }
    }
    #[test]
    fn solid_palettes_are_bounded() {
        let m = Mesh::new(
            vec![[Vec3::ZERO, Vec3::X, Vec3::Y]; 32],
            (0..32).map(|i| Face::new(Some([i * 8, 128, 0]))).collect(),
        )
        .unwrap();
        for k in [4, 5, 8, 12, 16, 20, 24, 0] {
            let (palette, lookup) = colour::solid(m.faces.iter().map(|f| f.print), k);
            assert_eq!(palette.len(), if k == 0 { 32 } else { k });
            assert_eq!(lookup.len(), 32);
        }
    }
}
