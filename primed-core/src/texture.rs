use crate::{Mesh, Rgb};
use glam::{DVec3, Vec2};
use std::sync::Arc;

/// OBJ texture coordinates belong to corners. Positions can be shared across UV seams.
#[derive(Clone, Copy, Default)]
pub struct Mapping {
    /// Zero means no diffuse map. Indices for actual images start at one.
    pub map: u32,
    pub uv: [Vec2; 3],
}
pub struct Texture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub clamp: bool,
}
impl Texture {
    /// UVs are stored in top-left image coordinates. Match the viewport's texel selection.
    pub fn sample(&self, uv: Vec2) -> Rgb {
        let texel = |v: f32, n: usize| {
            let t = if self.clamp {
                v.clamp(0., 1.)
            } else {
                v.rem_euclid(1.)
            };
            ((t * n as f32) as usize).min(n - 1)
        };
        let i = 4 * (texel(uv.y, self.height) * self.width + texel(uv.x, self.width));
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]]
    }

    /// Pick an actual texel near the middle of a triangle's colour samples.
    /// Averaging across an abrupt boundary would introduce a third colour.
    pub fn face_colour(&self, [a, b, c]: [Vec2; 3]) -> Rgb {
        let colours = [
            (a + b + c) / 3.,
            a * 0.5 + (b + c) * 0.25,
            b * 0.5 + (a + c) * 0.25,
            c * 0.5 + (a + b) * 0.25,
            (a + b) * 0.4 + c * 0.2,
            (a + c) * 0.4 + b * 0.2,
            (b + c) * 0.4 + a * 0.2,
        ]
        .map(|uv| self.sample(uv));
        let mut best = colours[0];
        let mut best_score = i32::MAX;
        for colour in colours {
            let score = colours
                .iter()
                .map(|other| {
                    (0..3)
                        .map(|c| (i32::from(colour[c]) - i32::from(other[c])).pow(2))
                        .sum::<i32>()
                })
                .sum();
            if score < best_score {
                best_score = score;
                best = colour;
            }
        }
        best
    }
}
pub struct TextureSet {
    pub maps: Arc<Vec<Texture>>,
    pub faces: Vec<Mapping>,
}
impl Mesh {
    /// Use the current triangle positions so scaling or reorienting preserves the UVs.
    pub fn texture_sample(&self, i: usize, p: DVec3) -> Option<Rgb> {
        if !self.faces[i].textured {
            return None;
        }
        let set = self.textures.as_ref()?;
        let mapping = set.faces[i];
        let image = set.maps.get(mapping.map.checked_sub(1)? as usize)?;
        let [a, b, c] = self.tris[i].map(|v| v.as_dvec3());
        let ab = b - a;
        let ac = c - a;
        let n = ab.cross(ac);
        let area = n.length_squared();
        if area == 0. {
            return None;
        }
        let t = p - a;
        let u = t.cross(ac).dot(n) / area;
        let v = ab.cross(t).dot(n) / area;
        let [x, y, z] = mapping.uv;
        Some(image.sample(x + (y - x) * u as f32 + (z - x) * v as f32))
    }
}
