use super::*;
use rayon::prelude::*;

pub struct Index {
    order: Vec<usize>,
    nodes: Vec<Node>,
    // Each directed edge points to the next face sharing it, including non-manifold edges.
    next: Vec<usize>,
}
struct Node {
    lo: Vec3,
    hi: Vec3,
    start: usize,
    end: usize,
    children: Option<[usize; 2]>,
}
impl Index {
    pub fn new(tris: &[Tri]) -> Result<Self> {
        let n = tris.len();
        let mut next = Vec::new();
        next.try_reserve_exact(n * 3)?;
        next.extend(0..3 * n);
        let mut edges = Vec::new();
        edges.try_reserve_exact(3 * n)?;
        for (i, t) in tris.iter().enumerate() {
            let keys = t.map(|p| {
                p.to_array()
                    .map(|x| ((x as f64 * 1000.) + 0.5).floor() as i64)
            });
            for e in 0..3 {
                let (a, b) = (keys[e], keys[(e + 1) % 3]);
                edges.push((a.min(b), a.max(b), 3 * i + e));
            }
        }
        edges.par_sort_unstable();
        for group in edges.chunk_by(|a, b| a.0 == b.0 && a.1 == b.1) {
            for (i, e) in group.iter().enumerate() {
                next[e.2] = group[(i + 1) % group.len()].2;
            }
        }
        drop(edges);
        let mut order = Vec::new();
        order.try_reserve_exact(n)?;
        order.extend(0..n);
        let mut idx = Self {
            order,
            next,
            nodes: vec![],
        };
        idx.nodes.try_reserve(n / 4 + 1)?;
        idx.split(tris, 0, n);
        Ok(idx)
    }
    fn split(&mut self, tris: &[Tri], start: usize, end: usize) -> usize {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for &i in &self.order[start..end] {
            for &p in &tris[i] {
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        let index = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            start,
            end,
            children: None,
        });
        if end - start > 16 {
            let mid = (start + end) / 2;
            let axis = {
                let d = hi - lo;
                if d.x >= d.y.max(d.z) {
                    0
                } else if d.y >= d.z {
                    1
                } else {
                    2
                }
            };
            self.order[start..end].select_nth_unstable_by(mid - start, |&a, &b| {
                center(tris[a])[axis].total_cmp(&center(tris[b])[axis])
            });
            let kids = [self.split(tris, start, mid), self.split(tris, mid, end)];
            self.nodes[index].children = Some(kids);
        }
        index
    }
    pub fn transform_bounds(&mut self, map: impl Fn(Vec3) -> Vec3) {
        for n in &mut self.nodes {
            n.lo = map(n.lo);
            n.hi = map(n.hi)
        }
    }
    pub fn bounds(&self) -> (Vec3, Vec3) {
        (self.nodes[0].lo, self.nodes[0].hi)
    }
    pub fn neighbours(&self, id: usize, mut visit: impl FnMut(usize)) {
        for edge in 0..3 {
            self.edge_neighbours(id, edge, |face, _| visit(face));
        }
    }
    pub fn edge_neighbours(&self, id: usize, edge: usize, mut visit: impl FnMut(usize, usize)) {
        let e = 3 * id + edge;
        let mut p = self.next[e];
        while p != e {
            visit(p / 3, p % 3);
            p = self.next[p];
        }
    }
    fn visit(&self, mut test: impl FnMut(Vec3, Vec3) -> bool, mut face: impl FnMut(usize)) {
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if !test(n.lo, n.hi) {
                continue;
            }
            if let Some([a, b]) = n.children {
                stack.extend([a, b]);
            } else {
                for &f in &self.order[n.start..n.end] {
                    face(f)
                }
            }
        }
    }
    pub fn sphere(&self, t: &[Tri], p: Vec3, r: f32) -> Vec<usize> {
        let mut ids = vec![];
        self.visit(
            |a, b| p.clamp(a, b).distance_squared(p) <= r * r,
            |i| {
                if center(t[i]).distance_squared(p) <= r * r {
                    ids.push(i)
                }
            },
        );
        ids
    }
    pub fn pick(&self, t: &[Tri], o: Vec3, dir: Vec3) -> Option<(usize, Vec3)> {
        let inv = Vec3::from_array(dir.to_array().map(|x| {
            if x.abs() < 1e-20 {
                1e20_f32.copysign(x)
            } else {
                1. / x
            }
        }));
        let mut best = f32::INFINITY;
        let mut hit = None;
        self.visit(
            |a, b| {
                let l = (a - o) * inv;
                let h = (b - o) * inv;
                l.min(h).max_element().max(0.) <= l.max(h).min_element()
            },
            |i| {
                let [a, b, c] = t[i];
                let u = b - a;
                let v = c - a;
                let p = dir.cross(v);
                let det = u.dot(p);
                if det.abs() < 1e-12 {
                    return;
                }
                let s = o - a;
                let x = s.dot(p) / det;
                if !(0.0..=1.).contains(&x) {
                    return;
                }
                let q = s.cross(u);
                let y = dir.dot(q) / det;
                if y < 0. || x + y > 1. {
                    return;
                }
                let d = v.dot(q) / det;
                if d >= 0. && d < best {
                    best = d;
                    hit = Some((i, o + dir * d));
                }
            },
        );
        hit
    }
}
