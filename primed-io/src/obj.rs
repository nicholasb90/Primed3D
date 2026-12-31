//! Wavefront geometry and local diffuse materials. Mesh coordinates stay in millimetres.
use anyhow::{Context, Result, bail, ensure};
use glam::{Vec2, Vec3};
use primed_core::{Face, Mapping, Mesh, Rgb, Texture, TextureSet};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader},
    path::{Component, Path, PathBuf},
    sync::Arc,
};

struct Files<'a> {
    root: PathBuf,
    dropped: &'a [PathBuf],
}
fn clean(s: &str) -> String {
    s.trim()
        .trim_matches('"')
        .replace("\\ ", " ")
        .replace('\\', "/")
}
impl Files<'_> {
    fn resolve(&self, base: &Path, name: &str, ext: &[&str]) -> Result<PathBuf> {
        let name = clean(name);
        let file = Path::new(&name);
        let leaf = file.file_name().context("Missing asset filename")?;
        ensure!(
            file.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| ext.iter().any(|x| s.eq_ignore_ascii_case(x))),
            "Unsupported asset {name}. Expected {}",
            ext.join(", ")
        );
        // Never follow an arbitrary absolute path or network share embedded in a model.
        // Exporters often leave a workstation path behind, so try the basename as well.
        if !file.is_absolute() && !name.contains(':') && !name.starts_with('/') {
            let mut dir = base.to_owned();
            for c in file.components() {
                match c {
                    Component::Normal(part) => dir.push(part),
                    Component::ParentDir if dir != self.root => {
                        dir.pop();
                    }
                    Component::CurDir => {}
                    _ => break,
                }
            }
            if let Ok(p) = dir.canonicalize()
                && p.starts_with(&self.root)
                && p.is_file()
            {
                return Ok(p);
            }
        }
        for dir in [base, &self.root] {
            if let Ok(p) = dir.join(leaf).canonicalize()
                && p.starts_with(&self.root)
                && p.is_file()
            {
                return Ok(p);
            }
        }
        if let Some(p) = self
            .dropped
            .iter()
            .find(|p| p.file_name().is_some_and(|s| s.eq_ignore_ascii_case(leaf)))
        {
            return Ok(p.clone());
        }
        bail!(
            "Missing {name}. Put it beside the OBJ or drop the OBJ, MTL and texture files together."
        )
    }
}
fn lines(path: &Path, mut process: impl FnMut(&str, &str) -> Result<()>) -> Result<()> {
    let mut input = BufReader::new(File::open(path)?);
    let mut line = String::new();
    let mut number = 0;
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        number += 1;
        while line.trim_end().ends_with('\\') {
            line.truncate(line.trim_end().len() - 1);
            line.push(' ');
            if input.read_line(&mut line)? == 0 {
                break;
            }
            number += 1;
        }
        let body = line
            .trim_start_matches('\u{feff}')
            .split('#')
            .next()
            .unwrap()
            .trim();
        let (key, rest) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
        process(key, rest.trim()).with_context(|| format!("{} line {number}", path.display()))?;
    }
    Ok(())
}
fn numbers<const N: usize>(s: &str) -> Result<[f32; N]> {
    let mut values = [0f32; N];
    let mut iter = s.split_whitespace();
    for v in &mut values {
        *v = iter.next().context("Incomplete vector")?.parse()?;
        ensure!(v.is_finite(), "Invalid coordinate")
    }
    Ok(values)
}
#[derive(Default)]
struct Material {
    colour: Option<Rgb>,
    image: Option<Source>,
    loaded: Option<u32>,
}
struct Source {
    base: PathBuf,
    name: String,
    offset: Vec2,
    scale: Vec2,
    clamp: bool,
}
fn map_options(base: &Path, mut s: &str) -> Result<Source> {
    let mut source = Source {
        base: base.to_path_buf(),
        name: String::new(),
        offset: Vec2::ZERO,
        scale: Vec2::ONE,
        clamp: false,
    };
    let token = |text: &mut &str| -> String {
        let (t, tail) = text.split_once(char::is_whitespace).unwrap_or((*text, ""));
        *text = tail.trim_start();
        t.to_owned()
    };
    while s.starts_with('-') {
        let opt = token(&mut s);
        match opt.as_str() {
            "-s" | "-o" | "-t" => {
                let mut v = if opt == "-s" { Vec2::ONE } else { Vec2::ZERO };
                for j in 0..3 {
                    let mut rest = s;
                    if let Ok(n) = token(&mut rest).parse::<f32>() {
                        ensure!(n.is_finite(), "Invalid texture transform");
                        s = rest;
                        if j < 2 {
                            v[j] = n
                        }
                    } else {
                        break;
                    }
                }
                if opt == "-s" {
                    source.scale = v
                } else if opt == "-o" {
                    source.offset = v
                }
            }
            "-clamp" => source.clamp = token(&mut s).eq_ignore_ascii_case("on"),
            "-mm" => {
                token(&mut s);
                token(&mut s);
            }
            "-blendu" | "-blendv" | "-boost" | "-texres" | "-imfchan" | "-bm" | "-type"
            | "-colorspace" | "-cc" => {
                token(&mut s);
            }
            _ => bail!("Unsupported map_Kd option {opt}"),
        }
    }
    source.name = clean(s);
    ensure!(!source.name.is_empty(), "Missing texture filename");
    Ok(source)
}
fn library(path: &Path, materials: &mut HashMap<String, Material>) -> Result<()> {
    let mut current = String::new();
    lines(path, |key, value| {
        if key.eq_ignore_ascii_case("newmtl") {
            current = value.trim_matches('"').to_owned();
            materials.insert(current.clone(), Material::default());
        } else if let Some(m) = materials.get_mut(&current) {
            if key.eq_ignore_ascii_case("Kd") {
                m.colour =
                    Some(numbers::<3>(value)?.map(|v| (v.clamp(0., 1.) * 255.).round() as u8));
            } else if key.eq_ignore_ascii_case("map_Kd") {
                m.image = Some(map_options(path.parent().unwrap(), value)?);
            }
        }
        Ok(())
    })
}
impl Material {
    fn map(&mut self, files: &Files<'_>, textures: &mut TextureSet) -> Result<u32> {
        if let Some(i) = self.loaded {
            return Ok(i);
        }
        let source = self.image.as_ref().unwrap();
        let path = files.resolve(&source.base, &source.name, &["png", "jpg", "jpeg", "webp"])?;
        let img = image::open(&path)
            .with_context(|| format!("Cannot decode texture {}", path.display()))?
            .into_rgba8();
        let (width, height) = img.dimensions();
        let mut rgba = img.into_raw();
        // Print materials are opaque. Composite transparent texels over the base material.
        let kd = self.colour.unwrap_or([255; 3]);
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            for k in 0..3 {
                let value = u32::from(pixel[k]) * alpha + 255 * (255 - alpha);
                pixel[k] = ((value * u32::from(kd[k]) + 32512) / 65025) as u8;
            }
            pixel[3] = 255;
        }
        Arc::get_mut(&mut textures.maps)
            .context("Textures are already shared")?
            .push(Texture {
                width: width as usize,
                height: height as usize,
                rgba,
                clamp: source.clamp,
            });
        let id = u32::try_from(textures.maps.len())?;
        self.loaded = Some(id);
        Ok(id)
    }
}
fn index(field: &str, len: usize) -> Result<usize> {
    let i = field.parse::<isize>()?;
    let j = if i < 0 {
        len.checked_add_signed(i)
    } else {
        (i as usize).checked_sub(1)
    };
    j.filter(|&n| n < len).context("OBJ index is out of range")
}
#[derive(Copy, Clone, PartialEq)]
struct Corner {
    p: Vec3,
    uv: Option<Vec2>,
}
fn triangulate(poly: &[Corner], triangles: &mut Vec<[usize; 3]>) -> Result<()> {
    triangles.clear();
    if poly.len() < 3 {
        return Ok(());
    }
    triangles.try_reserve(poly.len() - 2)?;
    if poly.len() == 3 {
        triangles.push([0, 1, 2]);
        return Ok(());
    }
    // Project onto the dominant plane and clip ears so concave faces keep their outline.
    let mut normal = Vec3::ZERO;
    for i in 1..poly.len() - 1 {
        normal += (poly[i].p - poly[0].p).cross(poly[i + 1].p - poly[0].p)
    }
    let n = normal.abs();
    let points: Vec<_> = poly
        .iter()
        .map(|v| {
            let p = v.p;
            if n.z >= n.y.max(n.x) {
                p.truncate()
            } else if n.y > n.x {
                Vec2::new(p.z, p.x)
            } else {
                Vec2::new(p.y, p.z)
            }
        })
        .collect();
    let sign = if n.z >= n.y.max(n.x) {
        normal.z
    } else if n.y > n.x {
        normal.y
    } else {
        normal.x
    }
    .signum();
    let turn = |a: usize, b: usize, c: usize| {
        (points[b] - points[a]).perp_dot(points[c] - points[a]) * sign
    };
    let mut ring: Vec<_> = (0..poly.len()).collect();
    while ring.len() > 3 {
        let count = ring.len();
        let mut found = false;
        for j in 0..count {
            let a = ring[j];
            let b = ring[(j + 1) % count];
            let c = ring[(j + 2) % count];
            if turn(a, b, c) <= 0. {
                continue;
            }
            if ring.iter().any(|&i| {
                i != a
                    && i != b
                    && i != c
                    && turn(a, b, i) >= 0.
                    && turn(b, c, i) >= 0.
                    && turn(c, a, i) >= 0.
            }) {
                continue;
            }
            triangles.push([a, b, c]);
            ring.remove((j + 1) % count);
            found = true;
            break;
        }
        if !found {
            // Match the web importer's first-corner fan for this face only.
            // Discard any ears already clipped so we never emit them twice.
            triangles.clear();
            triangles.extend((1..poly.len() - 1).map(|i| [0, i, i + 1]));
            return Ok(());
        }
    }
    triangles.push([ring[0], ring[1], ring[2]]);
    Ok(())
}
pub fn read_obj(path: &Path, dropped: &[PathBuf]) -> Result<Mesh> {
    let path = path.canonicalize()?;
    let files = Files {
        root: path.parent().unwrap().to_owned(),
        dropped,
    };
    let mut positions = Vec::new();
    let mut coords = Vec::new();
    let mut tris = Vec::new();
    let mut faces = Vec::new();
    let mut materials = HashMap::new();
    let mut selected = String::new();
    let mut poly = Vec::new();
    let mut triangles = Vec::new();
    let mut textures = TextureSet {
        maps: Arc::new(vec![]),
        faces: vec![],
    };
    lines(&path, |key, value| {
        match key {
            "v" => {
                positions.try_reserve(1)?;
                positions.push(Vec3::from_array(numbers(value)?))
            }
            "vt" => {
                coords.try_reserve(1)?;
                coords.push(Vec2::from_array(numbers(value)?))
            }
            "mtllib" => {
                match files.resolve(&files.root, value, &["mtl"]) {
                    Ok(p) => library(&p, &mut materials)?,
                    Err(err) => {
                        // A single library path can contain spaces. Try a list only
                        // when each whitespace-delimited token is also an MTL path.
                        let names: Vec<_> = value.split_whitespace().collect();
                        if names.len() < 2
                            || !names.iter().all(|name| {
                                Path::new(&clean(name))
                                    .extension()
                                    .is_some_and(|ext| ext.eq_ignore_ascii_case("mtl"))
                            })
                        {
                            return Err(err);
                        }
                        for name in names {
                            library(&files.resolve(&files.root, name, &["mtl"])?, &mut materials)?
                        }
                    }
                }
            }
            "usemtl" => selected = value.trim_matches('"').to_owned(),
            "f" => {
                poly.clear();
                for v in value.split_whitespace() {
                    let mut parts = v.split('/');
                    let p = positions[index(parts.next().unwrap(), positions.len())?];
                    let uv = if let Some(s) = parts.next().filter(|s| !s.is_empty()) {
                        Some(coords[index(s, coords.len())?])
                    } else {
                        None
                    };
                    poly.push(Corner { p, uv });
                }
                // Exporters can assign separate indices to identical corners.
                // Keep coincident positions with different UVs at texture seams.
                poly.dedup();
                if poly.len() > 1 && poly.first() == poly.last() {
                    poly.pop();
                }
                triangulate(&poly, &mut triangles)?;
                triangles.retain(|&indices| {
                    // No tolerance: tiny but nonzero features should survive import.
                    let [a, b, c] = indices.map(|i| poly[i].p.as_dvec3());
                    (b - a).cross(c - a) != glam::DVec3::ZERO
                });
                if triangles.is_empty() {
                    return Ok(());
                }
                if materials.is_empty() && faces.is_empty() {
                    let sibling = path.with_extension("mtl");
                    let name = sibling.file_name().unwrap().to_string_lossy();
                    if let Ok(p) = files.resolve(&files.root, &name, &["mtl"]) {
                        library(&p, &mut materials)?
                    } else {
                        let mut dropped_libraries = dropped.iter().filter(|p| {
                            p.extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("mtl"))
                        });
                        if let Some(p) = dropped_libraries.next()
                            && dropped_libraries.next().is_none()
                        {
                            library(p, &mut materials)?
                        }
                    }
                }
                let no_library = materials.is_empty();
                let material = if selected.is_empty() && materials.len() == 1 {
                    materials.values_mut().next()
                } else {
                    materials.get_mut(&selected)
                };
                ensure!(
                    material.is_some() || selected.is_empty() || no_library || selected == "off",
                    "Unknown OBJ material '{selected}'"
                );
                let kd = material.as_ref().and_then(|m| m.colour);
                let mapped = if let Some(mat) = material
                    && mat.image.is_some()
                {
                    ensure!(
                        poly.iter().all(|c| c.uv.is_some()),
                        "Textured face has no texture coordinates (vt). Export the OBJ with UVs enabled."
                    );
                    let map = mat.map(&files, &mut textures)?;
                    Some((map, mat.image.as_ref().unwrap()))
                } else {
                    None
                };
                for &indices in &triangles {
                    let corners = indices.map(|i| poly[i]);
                    let mut f = Face::new(kd);
                    let mut mapping = Mapping::default();
                    if let Some((map, source)) = mapped {
                        let uv = corners.map(|c| {
                            let t = c.uv.unwrap() * source.scale + source.offset;
                            Vec2::new(t.x, 1. - t.y)
                        });
                        let colour = textures.maps[map as usize - 1].face_colour(uv);
                        f = Face::new(Some(colour));
                        f.textured = true;
                        mapping = Mapping { map, uv };
                    }
                    if mapping.map != 0 || !textures.faces.is_empty() {
                        textures
                            .faces
                            .try_reserve(faces.len() + 1 - textures.faces.len())?;
                        textures.faces.resize(faces.len(), Mapping::default());
                        textures.faces.push(mapping);
                    }
                    tris.try_reserve(1)?;
                    faces.try_reserve(1)?;
                    tris.push(corners.map(|c| c.p));
                    faces.push(f);
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    drop(positions);
    drop(coords);
    ensure!(!tris.is_empty(), "OBJ contains no usable triangles");
    let mut mesh = Mesh::new(tris, faces)?;
    if !textures.maps.is_empty() {
        mesh.textures = Some(Arc::new(textures))
    }
    Ok(mesh)
}
