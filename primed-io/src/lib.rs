use anyhow::{Context, Result, ensure};
use glam::{Affine3A, Vec3};
use primed_core::{Face, Mesh, Rgb, Tri};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read, Seek},
    path::Path,
};

mod obj;
pub fn load(path: &Path) -> Result<Mesh> {
    load_with_assets(path, &[])
}
pub fn load_with_assets(path: &Path, dropped: &[std::path::PathBuf]) -> Result<Mesh> {
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("obj"))
    {
        return obj::read_obj(path, dropped);
    }
    let mut file = BufReader::new(File::open(path)?);
    if file.fill_buf()?.starts_with(b"PK") {
        read_3mf(file)
    } else {
        read_stl(file)
    }
}

pub fn read_stl(mut r: impl BufRead + Seek) -> Result<Mesh> {
    let len = r.seek(std::io::SeekFrom::End(0))?;
    r.rewind()?;
    let mut header = [0; 84];
    let mut tris = vec![];
    let mut faces = vec![];
    let n = if len >= 84 {
        r.read_exact(&mut header)?;
        u32::from_le_bytes(header[80..].try_into()?) as usize
    } else {
        0
    };
    if n > 0 && 84 + n as u64 * 50 <= len {
        tris.try_reserve_exact(n)?;
        faces.try_reserve_exact(n)?;
        for _ in 0..n {
            let mut b = [0; 50];
            r.read_exact(&mut b)?;
            let t = std::array::from_fn(|j| {
                Vec3::from_array(std::array::from_fn(|k| {
                    let idx = 12 + 12 * j + 4 * k;
                    f32::from_le_bytes(b[idx..idx + 4].try_into().unwrap())
                }))
            });
            let c = u16::from_le_bytes([b[48], b[49]]);
            let rgb = (c & 32768 != 0)
                .then(|| [10, 5, 0].map(|s| ((((c >> s) & 31) * 255 + 15) / 31) as u8));
            let mut face = Face::new(rgb);
            if rgb.is_some() {
                face.print =
                    [10, 5, 0].map(|s| ((((c >> s) & 31) as f32 * 255. / 248.).round() * 8.) as u8);
            }
            tris.push(t);
            faces.push(face);
        }
    } else {
        r.rewind()?;
        let mut points = [Vec3::ZERO; 3];
        let mut count = 0;
        let mut line = String::new();
        while r.read_line(&mut line)? != 0 {
            let mut s = line.split_whitespace();
            if s.next().is_some_and(|v| v.eq_ignore_ascii_case("vertex")) {
                for value in points[count].as_mut() {
                    *value = s.next().context("Incomplete STL vertex")?.parse()?
                }
                count += 1;
                if count == 3 {
                    tris.try_reserve(1)?;
                    faces.try_reserve(1)?;
                    tris.push(points);
                    faces.push(Face::new(None));
                    count = 0
                }
            }
            line.clear()
        }
        ensure!(count == 0, "Incomplete STL triangle");
    }
    Mesh::new(tris, faces)
}

type Id = (usize, u32);
#[derive(Default)]
struct Obj {
    vertices: Vec<Vec3>,
    faces: Vec<Facet>,
    parts: Vec<(Id, Affine3A)>,
    pid: Option<u32>,
    idx: u32,
}
struct Facet {
    v: [u32; 3],
    pid: Option<u32>,
    idx: Option<u32>,
    paint: Option<usize>,
}
#[derive(Default)]
struct Config {
    filaments: Vec<Rgb>,
    extruders: HashMap<u32, usize>,
    skip: HashSet<u32>,
    ranges: HashMap<u32, Vec<(usize, u32)>>,
}
#[derive(Default)]
struct Scene {
    objects: HashMap<Id, Obj>,
    palette: HashMap<Id, Vec<Rgb>>,
    build: Vec<(Id, Affine3A)>,
    cfg: Config,
}
fn attr(e: &BytesStart, key: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == key)?
        .unescape_value()
        .ok()
        .map(|s| s.into_owned())
}
fn number(e: &BytesStart, k: &[u8]) -> Result<u32> {
    Ok(attr(e, k).context("Missing index")?.parse()?)
}
fn rgb(s: &str) -> Option<Rgb> {
    let c = u32::from_str_radix(s.trim_start_matches('#').get(..6)?, 16).ok()?;
    Some([(c >> 16) as u8, (c >> 8) as u8, c as u8])
}
fn matrix(e: &BytesStart) -> Result<Affine3A> {
    let Some(s) = attr(e, b"transform") else {
        return Ok(Affine3A::IDENTITY);
    };
    let v = s
        .split_ascii_whitespace()
        .map(str::parse)
        .collect::<std::result::Result<Vec<f32>, _>>()?;
    Ok(Affine3A::from_cols_array(v.as_slice().try_into()?))
}
fn filament(s: &str) -> Option<usize> {
    if s.len() <= 2 {
        return match usize::from_str_radix(s, 16).ok()? >> 2 {
            0 => None,
            n @ 1..=6 => Some((n - 1) % 3),
            n => Some(3 + (n - 7) / 4),
        };
    }
    let mut counts = [0usize; 3];
    let mut order = vec![];
    for c in s
        .chars()
        .filter_map(|c| c.to_digit(16))
        .filter(|v| *v > 0 && v % 4 == 0)
    {
        let i = (c / 4 - 1) as usize;
        if counts[i] == 0 {
            order.push(i)
        }
        counts[i] += 1;
    }
    order.into_iter().rev().max_by_key(|&i| counts[i])
}
fn elements(
    r: impl BufRead,
    mut visit: impl FnMut(&[u8], &BytesStart) -> Result<()>,
) -> Result<()> {
    let mut reader = Reader::from_reader(r);
    let mut buf = vec![];
    let mut level = 0usize;
    loop {
        let ev = reader.read_event_into(&mut buf)?;
        if matches!(ev, Event::Start(_)) {
            level += 1
        }
        match ev {
            Event::Empty(e) | Event::Start(e) => visit(e.local_name().as_ref(), &e)?,
            Event::End(_) => level = level.checked_sub(1).context("Invalid 3MF XML")?,
            Event::Eof => break,
            _ => {}
        }
        buf.clear()
    }
    ensure!(level == 0, "Truncated 3MF XML");
    Ok(())
}
impl Config {
    fn parse(&mut self, r: impl BufRead) -> Result<()> {
        let (mut obj, mut part) = (0, 0);
        elements(r, |tag, e| {
            match tag {
                b"object" => {
                    obj = number(e, b"id")?;
                    part = obj;
                }
                b"part" => {
                    part = number(e, b"id")?;
                    if attr(e, b"subtype").is_some_and(|v| v != "normal_part") {
                        self.skip.insert(part);
                    }
                    if let Some(&v) = self.extruders.get(&obj) {
                        self.extruders.insert(part, v);
                    }
                }
                b"metadata" if attr(e, b"key").as_deref() == Some("extruder") => {
                    self.extruders
                        .insert(part, number(e, b"value")?.saturating_sub(1) as usize);
                }
                _ => {}
            }
            if let Ok(n) = number(e, b"face_count") {
                let ranges = self.ranges.entry(obj).or_default();
                ranges.push((ranges.last().map_or(0, |r| r.0) + n as usize, part))
            }
            Ok(())
        })
    }
}
impl Scene {
    fn parse(
        &mut self,
        r: impl BufRead,
        file: usize,
        files: &HashMap<String, usize>,
    ) -> Result<()> {
        let (mut obj, mut pid) = (0, 0);
        elements(r, |tag, e| {
            match tag {
                b"colorgroup" | b"basematerials" => pid = number(e, b"id")?,
                b"color" | b"base" => {
                    let c = attr(e, b"color")
                        .or_else(|| attr(e, b"displaycolor"))
                        .and_then(|s| rgb(&s))
                        .context("Invalid 3MF colour")?;
                    self.palette.entry((file, pid)).or_default().push(c);
                }
                b"object" => {
                    obj = number(e, b"id")?;
                    self.objects.insert(
                        (file, obj),
                        Obj {
                            pid: number(e, b"pid").ok(),
                            idx: number(e, b"pindex").unwrap_or(0),
                            ..Default::default()
                        },
                    );
                }
                b"vertex" => {
                    let o = self
                        .objects
                        .get_mut(&(file, obj))
                        .context("Vertex outside object")?;
                    let mut p = Vec3::ZERO;
                    for a in e.attributes() {
                        let a = a?;
                        let k = match a.key.as_ref() {
                            b"x" => 0,
                            b"y" => 1,
                            b"z" => 2,
                            _ => continue,
                        };
                        p[k] = std::str::from_utf8(&a.value)?.parse()?;
                    }
                    o.vertices.try_reserve(1)?;
                    o.vertices.push(p);
                }
                b"triangle" => {
                    let o = self
                        .objects
                        .get_mut(&(file, obj))
                        .context("Triangle outside object")?;
                    let mut f = Facet {
                        v: [u32::MAX; 3],
                        pid: None,
                        idx: None,
                        paint: None,
                    };
                    for a in e.attributes() {
                        let a = a?;
                        let s = std::str::from_utf8(&a.value)?;
                        match a.key.local_name().as_ref() {
                            b"v1" => f.v[0] = s.parse()?,
                            b"v2" => f.v[1] = s.parse()?,
                            b"v3" => f.v[2] = s.parse()?,
                            b"pid" => f.pid = Some(s.parse()?),
                            b"p1" => f.idx = Some(s.parse()?),
                            b"paint_color" | b"mmu_segmentation" => f.paint = filament(s),
                            _ => {}
                        }
                    }
                    o.faces.try_reserve(1)?;
                    o.faces.push(f);
                }
                b"component" | b"item" => {
                    let mut target = file;
                    if let Some(path) = attr(e, b"path") {
                        let p = path.trim_start_matches('/').to_lowercase();
                        target = *files
                            .get(&p)
                            .or_else(|| files.get(&format!("3d/{p}")))
                            .context("Missing component file")?;
                    }
                    let entry = ((target, number(e, b"objectid")?), matrix(e)?);
                    if tag == b"item" {
                        self.build.push(entry)
                    } else {
                        self.objects
                            .get_mut(&(file, obj))
                            .context("Invalid component")?
                            .parts
                            .push(entry)
                    }
                }
                _ => {}
            }
            Ok(())
        })
    }
    fn flatten(
        &self,
        id: Id,
        x: Affine3A,
        stack: &mut HashSet<Id>,
        tris: &mut Vec<Tri>,
        faces: &mut Vec<Face>,
    ) -> Result<()> {
        ensure!(
            stack.len() < 256 && stack.insert(id),
            "Cyclic or excessively deep component tree"
        );
        let o = self.objects.get(&id).context("Missing component object")?;
        if !self.cfg.skip.contains(&id.1) {
            tris.try_reserve(o.faces.len())?;
            faces.try_reserve(o.faces.len())?;
            for (i, t) in o.faces.iter().enumerate() {
                let part = self
                    .cfg
                    .ranges
                    .get(&id.1)
                    .and_then(|r| r.iter().find(|r| i < r.0))
                    .map_or(id.1, |r| r.1);
                if self.cfg.skip.contains(&part) {
                    continue;
                }
                let mut p = [Vec3::ZERO; 3];
                for (j, v) in t.v.iter().enumerate() {
                    p[j] = x.transform_point3(
                        *o.vertices
                            .get(*v as usize)
                            .context("Missing triangle vertex")?,
                    );
                }
                let palette = t
                    .pid
                    .or(o.pid)
                    .and_then(|pid| self.palette.get(&(id.0, pid)));
                let ext = self.cfg.extruders.get(&part).copied().unwrap_or(0);
                let col = t
                    .paint
                    .and_then(|k| self.cfg.filaments.get(k))
                    .or_else(|| palette?.get(t.idx.unwrap_or(o.idx) as usize))
                    .or_else(|| self.cfg.filaments.get(ext))
                    .or_else(|| self.cfg.filaments.first());
                tris.push(p);
                faces.push(Face::new(col.copied()));
            }
            for &(part, mat) in &o.parts {
                self.flatten(part, x * mat, stack, tris, faces)?;
            }
        }
        stack.remove(&id);
        Ok(())
    }
}
pub fn read_3mf(r: impl Read + Seek) -> Result<Mesh> {
    let mut zip = zip::ZipArchive::new(r)?;
    let mut scene = Scene::default();
    let mut names = vec![];
    for i in 0..zip.len() {
        names.push(
            zip.by_index_raw(i)?
                .name()
                .replace('\\', "/")
                .to_lowercase(),
        )
    }
    let files = names
        .iter()
        .enumerate()
        .map(|(i, s)| (s.clone(), i))
        .collect();
    for (i, name) in names.iter().enumerate() {
        let mut r = BufReader::new(zip.by_index(i)?);
        if name.ends_with(".model") {
            scene.parse(r, i, &files)?
        } else if name.ends_with("project_settings.config") {
            if let Ok(v) = serde_json::from_reader::<_, serde_json::Value>(&mut r)
                && let Some(cols) = v["filament_colour"].as_array()
            {
                scene.cfg.filaments = cols.iter().filter_map(|v| rgb(v.as_str()?)).collect()
            }
        } else if name.ends_with("/model_settings.config") {
            scene.cfg.parse(r)?
        } else if name.ends_with("/slic3r_pe.config") && scene.cfg.filaments.is_empty() {
            for line in r.lines() {
                let line = line?;
                if line.contains("filament_colour")
                    && let Some((_, s)) = line.split_once('=')
                {
                    scene.cfg.filaments = s.split(';').filter_map(|s| rgb(s.trim())).collect();
                }
            }
        }
    }
    if scene.build.is_empty() {
        let mut ids = scene.objects.keys().copied().collect::<Vec<_>>();
        ids.sort_unstable();
        for id in ids {
            if !scene
                .objects
                .values()
                .any(|o| o.parts.iter().any(|p| p.0 == id))
            {
                scene.build.push((id, Affine3A::IDENTITY))
            }
        }
    }
    let (mut tris, mut faces) = (vec![], vec![]);
    for &(id, mat) in &scene.build {
        scene.flatten(id, mat, &mut HashSet::new(), &mut tris, &mut faces)?
    }
    drop(scene);
    Mesh::new(tris, faces)
}
