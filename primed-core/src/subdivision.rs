use crate::{Mapping, Mesh, TextureSet, Tri, quantize};
use anyhow::{Context, Result, ensure};
use glam::{Vec2, Vec3};
use std::{mem::size_of, sync::Arc};

const WHOLE_FACE: u8 = 8;

pub struct Subdivision {
    source_count: usize,
    depth: u8,
    mask: Option<u8>,
    flags: Vec<u8>,
    pub triangles: usize,
    pub additional_bytes: usize,
}

#[derive(Clone, Copy)]
struct Corner {
    position: Vec3,
    uv: Vec2,
}
impl Corner {
    fn midpoint(self, other: Self) -> Self {
        // Splitting the same edge in either direction produces identical positions,
        // even when the faces use different UVs at the seam.
        Self {
            position: self.position * 0.5 + other.position * 0.5,
            uv: self.uv * 0.5 + other.uv * 0.5,
        }
    }
}

fn split([a, b, c]: [Corner; 3], depth: u8, emit: &mut impl FnMut([Corner; 3])) {
    if depth == 0 {
        emit([a, b, c]);
        return;
    }
    let ab = a.midpoint(b);
    let bc = b.midpoint(c);
    let ca = c.midpoint(a);
    for tri in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] {
        split(tri, depth - 1, emit);
    }
}

fn stitch_edge(
    a: Corner,
    b: Corner,
    centre: Corner,
    depth: u8,
    emit: &mut impl FnMut([Corner; 3]),
) {
    if depth == 0 {
        emit([a, b, centre]);
    } else {
        let mid = a.midpoint(b);
        stitch_edge(a, mid, centre, depth - 1, emit);
        stitch_edge(mid, b, centre, depth - 1, emit);
    }
}

impl Mesh {
    pub fn plan_subdivision(&self, depth: u8, mask: Option<u8>) -> Result<Subdivision> {
        ensure!(
            (1..=4).contains(&depth),
            "Choose a subdivision level from Light to Extreme"
        );
        let source_count = self.tris.len();
        let factor = 1usize << (2 * depth);
        let mut flags = Vec::new();
        let triangles = if let Some(mask) = mask {
            flags.try_reserve_exact(source_count)?;
            flags.resize(source_count, 0);
            let mut selected = 0;
            for (i, f) in self.faces.iter().enumerate() {
                if f.selected & mask == 0 {
                    continue;
                }
                selected += 1;
                flags[i] = WHOLE_FACE;
                for edge in 0..3 {
                    let [a, b] = [self.tris[i][edge], self.tris[i][(edge + 1) % 3]];
                    self.index.edge_neighbours(i, edge, |j, other| {
                        if self.faces[j].selected & mask != 0 {
                            return;
                        }
                        let [c, d] = [self.tris[j][other], self.tris[j][(other + 1) % 3]];
                        // The brush index joins edges with a tolerance. Stitch only
                        // real shared edges so nearby but separate surfaces stay separate.
                        if (a == c && b == d) || (a == d && b == c) {
                            flags[j] |= 1 << other;
                        }
                    });
                }
            }
            ensure!(selected > 0, "Use Brush or Fill to select faces first");
            let edge_segments = 1usize << depth;
            flags.iter().try_fold(0usize, |count, &flag| {
                count.checked_add(match flag {
                    WHOLE_FACE => factor,
                    0 => 1,
                    edges => 3 + edges.count_ones() as usize * (edge_segments - 1),
                })
            })
        } else {
            source_count.checked_mul(factor)
        }
        .context("Subdivision would create too many triangles")?;
        // Include new geometry, per-face state, and the adjacency/BVH build.
        // In particular, the index sorts three edge records per triangle.
        let per_triangle = size_of::<Tri>()
            + size_of::<crate::Face>()
            + if self.textures.is_some() {
                size_of::<Mapping>()
            } else {
                0
            }
            + if self.imported.is_some() {
                size_of::<crate::Rgb>()
            } else {
                0
            }
            + 3 * size_of::<([i64; 3], [i64; 3], usize)>()
            + 6 * size_of::<usize>()
            + 24;
        let additional_bytes = triangles
            .checked_mul(per_triangle)
            .and_then(|n| n.checked_add(flags.len()))
            .context("Subdivision exceeds the process address space")?;
        Ok(Subdivision {
            source_count,
            depth,
            mask,
            flags,
            triangles,
            additional_bytes,
        })
    }

    /// Build a replacement in RAM. The caller can keep the original on any failure.
    pub fn subdivide(&self, plan: Subdivision, progress: impl Fn(f32)) -> Result<Self> {
        ensure!(
            self.tris.len() == plan.source_count,
            "The model changed before subdivision"
        );
        let mut tris = Vec::new();
        let mut faces = Vec::new();
        tris.try_reserve_exact(plan.triangles)?;
        faces.try_reserve_exact(plan.triangles)?;
        let mut texture_faces = Vec::new();
        if self.textures.is_some() {
            texture_faces.try_reserve_exact(plan.triangles)?;
        }
        let mut imported = if self.imported.is_some() {
            let mut colours = Vec::new();
            colours.try_reserve_exact(plan.triangles)?;
            Some(colours)
        } else {
            None
        };
        for (i, &positions) in self.tris.iter().enumerate() {
            let flag = plan.flags.get(i).copied().unwrap_or(WHOLE_FACE);
            let original_face = self.faces[i];
            let mapping = self
                .textures
                .as_ref()
                .map_or(Mapping::default(), |set| set.faces[i]);
            let texture = self
                .textures
                .as_ref()
                .and_then(|set| set.maps.get(mapping.map.checked_sub(1)? as usize));
            let corners = std::array::from_fn(|j| Corner {
                position: positions[j],
                uv: mapping.uv[j],
            });
            let mut emit = |tri: [Corner; 3]| {
                let pos = tri.map(|corner| corner.position);
                let uv = tri.map(|corner| corner.uv);
                let mut face = original_face;
                face.selected &= !plan.mask.unwrap_or(0);
                if flag == WHOLE_FACE {
                    if face.textured
                        && let Some(image) = texture
                    {
                        face.rgb = image.face_colour(uv);
                        face.print = quantize(face.rgb);
                    } else if face.photo
                        && let Some(photo) = &self.photo
                        && let Some(sample) = photo.average(pos, 6)
                    {
                        face.rgb = sample.map(|v| v.round() as u8);
                        face.print = quantize(face.rgb);
                    }
                }
                tris.push(pos);
                faces.push(face);
                if self.textures.is_some() {
                    texture_faces.push(Mapping {
                        map: mapping.map,
                        uv,
                    });
                }
                if let Some(colours) = &mut imported {
                    colours.push(self.imported.as_ref().unwrap()[i]);
                }
            };
            match flag {
                WHOLE_FACE => split(corners, plan.depth, &mut emit),
                0 => emit(corners),
                edges => {
                    let [a, b, c] = corners;
                    let centre = Corner {
                        position: ((a.position.as_dvec3()
                            + b.position.as_dvec3()
                            + c.position.as_dvec3())
                            / 3.)
                            .as_vec3(),
                        uv: (a.uv + b.uv + c.uv) / 3.,
                    };
                    for edge in 0..3 {
                        stitch_edge(
                            corners[edge],
                            corners[(edge + 1) % 3],
                            centre,
                            if edges & (1 << edge) != 0 {
                                plan.depth
                            } else {
                                0
                            },
                            &mut emit,
                        );
                    }
                }
            }
            if i % 512 == 0 {
                progress(0.75 * tris.len() as f32 / plan.triangles as f32);
            }
        }
        ensure!(
            tris.len() == plan.triangles,
            "Unexpected subdivision face count"
        );
        progress(0.75);
        let mut mesh = Mesh::new(tris, faces)?;
        mesh.photo = self.photo.clone();
        mesh.imported = imported;
        mesh.textures = self.textures.as_ref().map(|set| {
            Arc::new(TextureSet {
                maps: set.maps.clone(),
                faces: texture_faces,
            })
        });
        progress(1.);
        Ok(mesh)
    }
}
