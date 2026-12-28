mod palette;
mod spatial;
mod subdivision;
mod texture;
use anyhow::{Result, ensure};
use glam::{Mat4, Quat, Vec2, Vec3};
pub use palette::{ColourReduction, cluster_colours};
use spatial::Index;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};
pub use subdivision::Subdivision;
pub use texture::{Mapping, Texture, TextureSet};
pub type Tri = [Vec3; 3];
pub type Rgb = [u8; 3];
pub const BASE: Rgb = [199; 3];
pub fn center([a, b, c]: Tri) -> Vec3 {
    (a + b + c) / 3.
}
pub fn normal([a, b, c]: Tri) -> Vec3 {
    (b - a).cross(c - a).normalize_or_zero()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Face {
    pub rgb: Rgb,
    pub print: Rgb,
    pub painted: bool,
    pub selected: u8,
    pub photo: bool,
    pub textured: bool,
}
pub fn quantize(rgb: Rgb) -> Rgb {
    rgb.map(|v| ((v as u16 + 4) / 8 * 8).min(255) as u8)
}
impl Face {
    pub fn new(rgb: Option<Rgb>) -> Self {
        Self {
            print: quantize(rgb.unwrap_or(BASE)),
            rgb: rgb.unwrap_or(BASE),
            painted: rgb.is_some(),
            selected: 0,
            photo: false,
            textured: false,
        }
    }
    fn paint_sample(self, sample: [f32; 3]) -> Self {
        let mut f = self.paint(sample.map(|v| v.round() as u8));
        f.print = sample.map(|v| ((v / 8.).round() * 8.) as u8);
        f
    }
    pub fn paint(mut self, rgb: Rgb) -> Self {
        self.print = quantize(rgb);
        self.rgb = rgb;
        self.painted = true;
        self.textured = false;
        self.photo = false;
        self
    }
}
pub struct Projection {
    pub image: Arc<[u8]>,
    pub width: usize,
    pub height: usize,
    // Homogeneous world-to-image transform, normalised to [0,1].
    pub matrix: Mat4,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProjectionMode {
    FrontFacing,
    XRay,
}
impl Projection {
    pub fn sample(&self, p: Vec3) -> Option<Rgb> {
        let q = self.matrix * p.extend(1.);
        if q.w <= 0. {
            return None;
        }
        let uv = Vec2::new(q.x, q.y) / q.w;
        if uv.min_element() < 0. || uv.max_element() >= 1. {
            return None;
        }
        let x = ((uv.x * self.width as f32).round() as usize).min(self.width - 1);
        let y = ((uv.y * self.height as f32).round() as usize).min(self.height - 1);
        let i = 4 * (y * self.width + x);
        let a = self.image[i + 3] as u32;
        (a >= 128)
            .then(|| std::array::from_fn(|j| ((self.image[i + j] as u32 * a + 127) / 255) as u8))
    }
    fn average(&self, [a, b, c]: Tri, size: usize) -> Option<[f32; 3]> {
        let mut sum = [0u64; 3];
        let mut count = 0;
        for y in 0..=size {
            for x in y.div_ceil(2)..=size - y.div_ceil(2) {
                let v = y as f32 / size as f32;
                let u = x as f32 / size as f32 - v * 0.5;
                if let Some(col) = self.sample(a * (1. - u - v) + b * u + c * v) {
                    count += 1;
                    for k in 0..3 {
                        sum[k] += col[k] as u64;
                    }
                }
            }
        }
        (count > 0).then(|| sum.map(|v| v as f32 / count as f32))
    }
}
pub enum Brush {
    Surface(Vec3, f32),
    Sphere(Vec3, f32),
    Connected,
    Angle(f32),
}
pub struct Mesh {
    pub tris: Vec<Tri>,
    pub faces: Vec<Face>,
    pub photo: Option<Arc<Projection>>,
    pub textures: Option<Arc<TextureSet>>,
    pub imported: Option<Vec<Rgb>>,
    index: Index,
}
impl Mesh {
    pub fn new(tris: Vec<Tri>, faces: Vec<Face>) -> Result<Self> {
        ensure!(
            !tris.is_empty() && tris.len() == faces.len(),
            "Missing mesh data"
        );
        ensure!(
            tris.iter().flatten().all(|p| p.is_finite()),
            "Invalid coordinates"
        );
        let index = Index::new(&tris)?;
        Ok(Self {
            tris,
            faces,
            photo: None,
            textures: None,
            imported: None,
            index,
        })
    }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.index.bounds()
    }
    pub fn size(&self) -> Vec3 {
        let (lo, hi) = self.bounds();
        hi - lo
    }
    pub fn middle(&self) -> Vec3 {
        let (lo, hi) = self.bounds();
        (lo + hi) * 0.5
    }
    pub fn pick(&self, eye: Vec3, dir: Vec3) -> Option<(usize, Vec3)> {
        self.index.pick(&self.tris, eye, dir)
    }
    pub fn query(&self, id: usize, brush: Brush) -> Vec<usize> {
        if let Brush::Sphere(p, r) = brush {
            return self.index.sphere(&self.tris, p, r);
        }
        let mut queue = vec![id];
        let mut seen = HashSet::from([id]);
        let n = normal(self.tris[id]);
        let mut k = 0;
        while k < queue.len() {
            self.index.neighbours(queue[k], |i| {
                if !seen.insert(i) {
                    return;
                }
                let accept = match brush {
                    Brush::Connected => self.faces[id]
                        .rgb
                        .iter()
                        .zip(self.faces[i].rgb)
                        .all(|(&a, b)| a.abs_diff(b) <= 2),
                    Brush::Angle(deg) => {
                        normal(self.tris[i]).dot(n) >= deg.to_radians().cos() - 1e-6
                    }
                    Brush::Surface(p, r) => {
                        normal(self.tris[i]).dot(n) >= 0.
                            && center(self.tris[i]).distance_squared(p) <= r * r
                    }
                    _ => false,
                };
                if accept {
                    queue.push(i)
                }
            });
            k += 1;
        }
        queue
    }
    pub fn transform(&mut self, scale: f32, orient: Option<usize>) -> Result<()> {
        ensure!(scale.is_finite() && scale > 0., "Scale must be positive");
        let Some(i) = orient else {
            // A positive uniform scale preserves topology and BVH order.
            let pivot = self.middle();
            let min_z = self.bounds().0.z;
            let offset = Vec3::new(pivot.x, pivot.y, (pivot.z - min_z) * scale);
            let map = |v: Vec3| (v - pivot) * scale + offset;
            let (lo, hi) = self.bounds();
            ensure!(
                map(lo).is_finite() && map(hi).is_finite() && (map(hi) - map(lo)).is_finite(),
                "Invalid dimensions"
            );
            for p in self.tris.iter_mut().flatten() {
                *p = map(*p)
            }
            self.index.transform_bounds(map);
            self.photo = None;
            for f in &mut self.faces {
                f.photo = false
            }
            return Ok(());
        };
        let n = normal(
            *self
                .tris
                .get(i)
                .ok_or_else(|| anyhow::anyhow!("Invalid face"))?,
        );
        ensure!(n != Vec3::ZERO, "Degenerate face");
        let rot = if n.distance(Vec3::Z) < 0.01 {
            Quat::from_axis_angle(n.cross(Vec3::X).normalize(), std::f32::consts::PI)
        } else {
            Quat::from_rotation_arc(n, -Vec3::Z)
        };
        let mut tris = Vec::new();
        tris.try_reserve_exact(self.tris.len())?;
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for t in &self.tris {
            tris.push(t.map(|v| {
                let p = rot * v * scale;
                lo = lo.min(p);
                hi = hi.max(p);
                p
            }));
        }
        ensure!((hi - lo).is_finite(), "Invalid dimensions");
        let offset = Vec3::new(0., 0., -lo.z);
        for p in tris.iter_mut().flatten() {
            *p += offset
        }
        self.index = Index::new(&tris)?;
        self.tris = tris;
        self.photo = None;
        for f in &mut self.faces {
            f.photo = false
        }
        Ok(())
    }
}

struct Change {
    states: Vec<(usize, Face)>,
    photo: Option<Arc<Projection>>,
}
#[derive(Default)]
pub struct History {
    undo: VecDeque<Change>,
    redo: Vec<Change>,
    pending: Option<Change>,
    seen: HashSet<usize>,
    pub dirty: Vec<usize>,
}
impl History {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn edit(&mut self, m: &mut Mesh, i: usize, f: Face) -> Result<()> {
        if m.faces[i] == f {
            return Ok(());
        }
        let change = self.pending.get_or_insert_with(|| Change {
            states: vec![],
            photo: m.photo.clone(),
        });
        self.dirty.try_reserve(1)?;
        self.seen.try_reserve(1)?;
        if self.seen.insert(i) {
            change.states.try_reserve(1)?;
            change.states.push((i, m.faces[i]));
        }
        m.faces[i] = f;
        self.dirty.push(i);
        Ok(())
    }
    pub fn commit(&mut self) -> bool {
        self.seen.clear();
        if let Some(c) = self.pending.take() {
            if self.undo.len() == 40 {
                self.undo.pop_front();
            }
            self.undo.push_back(c);
            self.redo.clear();
            true
        } else {
            false
        }
    }
    pub fn cancel(&mut self, m: &mut Mesh) {
        if let Some(c) = self.pending.take() {
            for (i, f) in c.states {
                m.faces[i] = f
            }
            m.photo = c.photo;
        }
        self.seen.clear();
    }
    pub fn step(&mut self, m: &mut Mesh, redo: bool) -> Result<()> {
        self.commit();
        let len = if redo {
            self.redo.last()
        } else {
            self.undo.back()
        }
        .map_or(0, |c| c.states.len());
        self.dirty.try_reserve(len)?;
        if let Some(mut c) = if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        } {
            for (i, f) in &mut c.states {
                std::mem::swap(&mut m.faces[*i], f);
                self.dirty.push(*i)
            }
            std::mem::swap(&mut m.photo, &mut c.photo);
            if redo {
                self.undo.push_back(c)
            } else {
                self.redo.push(c)
            }
        }
        Ok(())
    }
    pub fn invalidate_projection(&mut self) {
        for c in self.undo.iter_mut().chain(&mut self.redo) {
            c.photo = None;
            for (_, f) in &mut c.states {
                f.photo = false;
            }
        }
    }
    pub fn gradient(
        &mut self,
        m: &mut Mesh,
        dir: Vec3,
        ends: [Rgb; 2],
        steps: u32,
        pivot: f32,
        sel: u8,
    ) -> Result<()> {
        ensure!(
            dir.length_squared() > 1e-8,
            "Set two distinct gradient points"
        );
        let mut lo = f32::INFINITY;
        let mut hi = -lo;
        for (i, t) in m.tris.iter().enumerate() {
            if sel == 0 || m.faces[i].selected & sel != 0 {
                let d = center(*t).dot(dir);
                lo = lo.min(d);
                hi = hi.max(d);
            }
        }
        ensure!(lo.is_finite(), "Select faces first");
        for i in 0..m.faces.len() {
            let f = m.faces[i];
            if sel != 0 && f.selected & sel == 0 {
                continue;
            }
            let t = (center(m.tris[i]).dot(dir) - lo) / (hi - lo).max(f32::EPSILON);
            let t = if t < pivot {
                0.5 * t / pivot
            } else {
                0.5 + 0.5 * (t - pivot) / (1. - pivot).max(f32::EPSILON)
            };
            let n = steps.max(2) as f32 - 1.;
            let t = (t * n).round() / n;
            let mut next = f.paint_sample(std::array::from_fn(|k| {
                ends[0][k] as f32 * (1. - t) + ends[1][k] as f32 * t
            }));
            next.selected &= !sel;
            self.edit(m, i, next)?;
        }
        self.commit();
        Ok(())
    }
    pub fn project(
        &mut self,
        m: &mut Mesh,
        photo: Arc<Projection>,
        eye: Vec3,
        sel: u8,
    ) -> Result<()> {
        self.project_with_mode(m, photo, eye, sel, ProjectionMode::FrontFacing)
    }
    pub fn project_with_mode(
        &mut self,
        m: &mut Mesh,
        photo: Arc<Projection>,
        eye: Vec3,
        sel: u8,
        mode: ProjectionMode,
    ) -> Result<()> {
        self.commit();
        let r = self.project_inner(m, photo, eye, sel, mode);
        if r.is_err() {
            self.cancel(m)
        }
        r
    }
    fn project_inner(
        &mut self,
        m: &mut Mesh,
        photo: Arc<Projection>,
        eye: Vec3,
        sel: u8,
        mode: ProjectionMode,
    ) -> Result<()> {
        let n = m.tris.len();
        let side = if n < 8000 {
            1024
        } else if n < 100000 {
            2048
        } else {
            4096
        };
        let mut patch = 3;
        while ((side - 1) / (patch + 2_usize)).pow(2) >= n {
            patch += 1
        }
        let mut applied = false;
        for i in 0..n {
            let t = m.tris[i];
            let mut f = m.faces[i];
            f.photo = false;
            if (sel == 0 || f.selected & sel != 0)
                && (mode == ProjectionMode::XRay || normal(t).dot(eye - center(t)) > 0.)
                && let Some(c) = photo.average(t, patch - 1)
            {
                f = f.paint_sample(c);
                f.photo = true;
                applied = true;
            }
            f.selected &= !sel;
            self.edit(m, i, f)?;
        }
        ensure!(
            applied,
            "{}",
            if mode == ProjectionMode::XRay {
                "The opaque part of the image missed the eligible faces"
            } else {
                "The image missed the front-facing selection"
            }
        );
        self.pending.get_or_insert_with(|| Change {
            states: vec![],
            photo: m.photo.clone(),
        });
        m.photo = Some(photo);
        self.commit();
        Ok(())
    }
}
