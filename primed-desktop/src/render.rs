use eframe::egui;
use egui_wgpu::wgpu::util::DeviceExt;
use egui_wgpu::{
    Callback, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor, wgpu::*,
};
use glam::Mat4;
use primed_core::{Mesh, Projection, Texture};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

const SECTION: usize = 16384;

#[derive(Default, Clone, Copy, PartialEq)]
pub enum ColourView {
    #[default]
    Working,
    PreProcess,
    Imported,
}
#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
struct Triangle {
    p: [[f32; 3]; 3],
    rgba: [u8; 4],
    print: [u8; 4],
    imported: [u8; 4],
}
struct Section {
    faces: Buffer,
    uv: Buffer,
    // Keep draw calls grouped by material without reordering the editable model.
    groups: Vec<(usize, std::ops::Range<u32>)>,
    order: Option<Vec<usize>>,
}
#[derive(Clone, Copy, PartialEq)]
struct SceneState {
    camera: Mat4,
    pixels: [u32; 2],
    wire: bool,
    colour: ColourView,
    selection: u8,
}

#[derive(Default)]
struct SceneCache {
    state: Option<SceneState>,
    revision: u64,
    encoded: Arc<AtomicU64>,
}
impl SceneCache {
    fn update(&mut self, state: SceneState, content_changed: bool) -> bool {
        if self.state == Some(state) && !content_changed {
            return false;
        }
        self.state = Some(state);
        self.revision += 1;
        true
    }
    fn pending(&self) -> bool {
        self.encoded.load(Ordering::Relaxed) != self.revision
    }
}

struct Surface {
    size: [u32; 2],
    colour: TextureView,
    depth: TextureView,
    id: egui::TextureId,
}

struct Draw {
    pipeline: RenderPipeline,
    bind: BindGroup,
    sections: Vec<Arc<Section>>,
    materials: Arc<Vec<BindGroup>>,
    colour: TextureView,
    depth: TextureView,
    revision: u64,
    encoded: Arc<AtomicU64>,
    #[cfg(feature = "smoke")]
    mesh_passes: Arc<AtomicU64>,
}
impl CallbackTrait for Draw {
    fn prepare(
        &self,
        device: &Device,
        queue: &Queue,
        _: &ScreenDescriptor,
        _: &mut CommandEncoder,
        _: &mut CallbackResources,
    ) -> Vec<CommandBuffer> {
        // Prepare runs for the final layout. Submit the offscreen draw
        // separately because eframe can skip presenting after prepare, such
        // as when it has to recreate the window surface during a resize.
        if self.encoded.load(Ordering::Relaxed) >= self.revision {
            return Vec::new();
        }
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("Primed3D viewport update"),
        });
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("Primed3D cached mesh"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &self.colour,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        for section in &self.sections {
            pass.set_vertex_buffer(0, section.faces.slice(..));
            pass.set_vertex_buffer(1, section.uv.slice(..));
            for (map, range) in &section.groups {
                pass.set_bind_group(1, &self.materials[*map], &[]);
                pass.draw(0..3, range.clone());
            }
        }
        drop(pass);
        queue.submit([encoder.finish()]);
        self.encoded.store(self.revision, Ordering::Relaxed);
        #[cfg(feature = "smoke")]
        self.mesh_passes.fetch_add(1, Ordering::Relaxed);
        Vec::new()
    }

    fn paint(
        &self,
        _: egui::PaintCallbackInfo,
        _: &mut RenderPass<'static>,
        _: &CallbackResources,
    ) {
    }
}
pub struct View {
    dev: Device,
    q: Queue,
    renderer: Arc<egui::mutex::RwLock<egui_wgpu::Renderer>>,
    target_format: TextureFormat,
    surface: Option<Surface>,
    cache: SceneCache,
    #[cfg(feature = "smoke")]
    mesh_passes: Arc<AtomicU64>,
    pipeline: RenderPipeline,
    uniform: Buffer,
    bind: Option<BindGroup>,
    photo: Option<Arc<Projection>>,
    buffers: Vec<Arc<Section>>,
    empty_uv: Buffer,
    textures: Option<Arc<Vec<Texture>>>,
    pub update_colours: bool,
    pub colour_view: ColourView,
    materials: Arc<Vec<BindGroup>>,
    refresh: bool,
    hover: HashSet<usize>,
}
impl View {
    pub fn new(r: &RenderState) -> Self {
        let dev = r.device.clone();
        let target_format = if r.target_format.is_srgb() {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        };
        let shader = dev.create_shader_module(ShaderModuleDescriptor {
            label: Some("Primed3D"),
            source: ShaderSource::Wgsl(include_str!("mesh.wgsl").into()),
        });
        let pipeline=dev.create_render_pipeline(&RenderPipelineDescriptor{
            label:Some("Primed3D viewport"),layout:None,
            vertex:VertexState{module:&shader,entry_point:Some("vs"),compilation_options:Default::default(),
            buffers:&[VertexBufferLayout{array_stride:48,step_mode:VertexStepMode::Instance,
            attributes:&egui_wgpu::wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Unorm8x4,7=>Unorm8x4,8=>Unorm8x4]},VertexBufferLayout{array_stride:24,step_mode:VertexStepMode::Instance,attributes:&egui_wgpu::wgpu::vertex_attr_array![4=>Float32x2,5=>Float32x2,6=>Float32x2]}]},
            fragment:Some(FragmentState{module:&shader,entry_point:Some("fs"),compilation_options:Default::default(),targets:&[Some(target_format.into())]}),
            primitive:PrimitiveState::default(),multisample:Default::default(),multiview:None,cache:None,
            depth_stencil:Some(DepthStencilState{format:TextureFormat::Depth24Plus,depth_write_enabled:true,depth_compare:CompareFunction::Less,stencil:Default::default(),bias:Default::default()})
        });
        let uniform = dev.create_buffer(&BufferDescriptor {
            label: None,
            size: 144,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let empty_uv = dev.create_buffer(&BufferDescriptor {
            label: Some("Untextured faces"),
            size: (SECTION * 24) as u64,
            usage: BufferUsages::VERTEX,
            mapped_at_creation: false,
        });
        Self {
            empty_uv,
            textures: None,
            update_colours: false,
            colour_view: ColourView::Working,
            materials: Arc::new(vec![]),
            dev,
            q: r.queue.clone(),
            renderer: r.renderer.clone(),
            target_format,
            surface: None,
            cache: SceneCache::default(),
            #[cfg(feature = "smoke")]
            mesh_passes: Arc::new(AtomicU64::new(0)),
            pipeline,
            uniform,
            bind: None,
            photo: None,
            buffers: vec![],
            refresh: true,
            hover: HashSet::new(),
        }
    }
    fn materials(&mut self, set: Option<Arc<Vec<Texture>>>) {
        if !self.materials.is_empty()
            && self.textures.as_ref().map(Arc::as_ptr) == set.as_ref().map(Arc::as_ptr)
        {
            return;
        }
        self.textures = set;
        let bind = |view: &TextureView| {
            self.dev.create_bind_group(&BindGroupDescriptor {
                label: Some("OBJ diffuse map"),
                layout: &self.pipeline.get_bind_group_layout(1),
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(view),
                }],
            })
        };
        let mut groups = vec![bind(&self.upload(None))];
        if let Some(t) = &self.textures {
            for image in t.iter() {
                groups.push(bind(&self.upload(Some((
                    image.width,
                    image.height,
                    &image.rgba,
                )))))
            }
        }
        self.materials = Arc::new(groups);
    }
    fn texture(&mut self, photo: Option<Arc<Projection>>) {
        if self.bind.is_some()
            && self.photo.as_ref().map(Arc::as_ptr) == photo.as_ref().map(Arc::as_ptr)
        {
            return;
        }
        self.photo = photo;
        let pic = self.upload(
            self.photo
                .as_ref()
                .map(|p| (p.width, p.height, p.image.as_ref())),
        );
        self.bind = Some(self.dev.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&pic),
                },
            ],
        }));
    }
    fn upload(&self, image: Option<(usize, usize, &[u8])>) -> TextureView {
        let max = self.dev.limits().max_texture_dimension_2d as usize;
        let mut scaled;
        let (w, h, bytes) = match image {
            Some((w, h, data)) if w.max(h) <= max => (w, h, data),
            Some((width, height, data)) => {
                let step = width.max(height).div_ceil(max);
                scaled = Vec::new();
                for y in (0..height).step_by(step) {
                    for x in (0..width).step_by(step) {
                        let i = 4 * (x + y * width);
                        scaled.extend_from_slice(&data[i..i + 4]);
                    }
                }
                (
                    width.div_ceil(step),
                    height.div_ceil(step),
                    scaled.as_slice(),
                )
            }
            None => (1, 1, &[0u8; 4][..]),
        };
        let tex = self.dev.create_texture_with_data(
            &self.q,
            &TextureDescriptor {
                label: None,
                size: Extent3d {
                    width: w as u32,
                    height: h as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            util::TextureDataOrder::LayerMajor,
            bytes,
        );
        tex.create_view(&Default::default())
    }
    pub fn hover(&mut self, list: Vec<usize>, dirty: &mut Vec<usize>) {
        let next = list.into_iter().collect();
        dirty.extend(self.hover.symmetric_difference(&next).copied());
        self.hover = next;
    }
    pub fn reset_geometry(&mut self) {
        self.refresh = true;
        self.hover.clear();
    }

    fn resize_surface(&mut self, size: [u32; 2]) {
        if self.surface.as_ref().is_some_and(|s| s.size == size) {
            return;
        }
        let extent = Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let colour_texture = self.dev.create_texture(&TextureDescriptor {
            label: Some("Primed3D viewport colour"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: self.target_format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            // The gamma framebuffer convention stores the viewport shader's
            // colours as sRGB bytes, which egui decodes through its sampled view.
            view_formats: &[TextureFormat::Rgba8UnormSrgb],
        });
        let colour = colour_texture.create_view(&Default::default());
        let sampled = colour_texture.create_view(&TextureViewDescriptor {
            format: Some(TextureFormat::Rgba8UnormSrgb),
            usage: Some(TextureUsages::TEXTURE_BINDING),
            ..Default::default()
        });
        let depth = self
            .dev
            .create_texture(&TextureDescriptor {
                label: Some("Primed3D viewport depth"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Depth24Plus,
                usage: TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut renderer = self.renderer.write();
        let id = if let Some(previous) = &self.surface {
            renderer.update_egui_texture_from_wgpu_texture(
                &self.dev,
                &sampled,
                FilterMode::Nearest,
                previous.id,
            );
            previous.id
        } else {
            renderer.register_native_texture(&self.dev, &sampled, FilterMode::Nearest)
        };
        self.surface = Some(Surface {
            size,
            colour,
            depth,
            id,
        });
    }

    pub fn show(
        &mut self,
        painter: &egui::Painter,
        m: &Mesh,
        dirty: &mut Vec<usize>,
        camera: Mat4,
        wire: bool,
        selection: u8,
    ) -> egui::TextureId {
        let rect = painter.clip_rect();
        let size = rect.size() * painter.pixels_per_point();
        let max = self.dev.limits().max_texture_dimension_2d as f32;
        let size = size * (max / size.x.max(size.y)).min(1.);
        let pixels = [size.x.round().max(1.) as u32, size.y.round().max(1.) as u32];
        let photo_changed =
            self.photo.as_ref().map(Arc::as_ptr) != m.photo.as_ref().map(Arc::as_ptr);
        let state = SceneState {
            camera,
            pixels,
            wire,
            colour: self.colour_view,
            selection,
        };
        let content_changed =
            self.refresh || self.update_colours || !dirty.is_empty() || photo_changed;
        if self.cache.update(state, content_changed) {
            self.resize_surface(pixels);
            if self.refresh {
                self.materials(m.textures.as_ref().map(|set| set.maps.clone()));
            }
            self.texture(m.photo.clone());
            let mut u = [0f32; 36];
            u[..16].copy_from_slice(&camera.to_cols_array());
            if let Some(p) = &self.photo {
                u[16..32].copy_from_slice(&p.matrix.to_cols_array());
            }
            u[32] = wire as u8 as f32;
            u[33] = self.colour_view as u8 as f32;
            u[34] = f32::from(selection);
            self.q
                .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&u));
            self.upload_faces(m, dirty);
        }
        let surface = self.surface.as_ref().unwrap();
        if self.cache.pending() {
            painter.add(Callback::new_paint_callback(
                rect,
                Draw {
                    pipeline: self.pipeline.clone(),
                    bind: self.bind.clone().unwrap(),
                    sections: self.buffers.clone(),
                    materials: self.materials.clone(),
                    colour: surface.colour.clone(),
                    depth: surface.depth.clone(),
                    revision: self.cache.revision,
                    encoded: self.cache.encoded.clone(),
                    #[cfg(feature = "smoke")]
                    mesh_passes: self.mesh_passes.clone(),
                },
            ));
        }
        surface.id
    }

    #[cfg(feature = "smoke")]
    pub fn mesh_pass_count(&self) -> u64 {
        self.mesh_passes.load(Ordering::Relaxed)
    }

    fn upload_faces(&mut self, m: &Mesh, dirty: &mut Vec<usize>) {
        let full = self.refresh || self.update_colours;
        self.update_colours = false;
        if self.refresh {
            self.buffers.clear();
        }
        let mut sections: Vec<usize> = if full {
            (0..m.tris.len().div_ceil(SECTION)).collect()
        } else {
            dirty.iter().map(|i| i / SECTION).collect()
        };
        dirty.clear();
        sections.sort_unstable();
        sections.dedup();
        for section in sections {
            let start = section * SECTION;
            let end = (start + SECTION).min(m.tris.len());
            if self.refresh {
                let n = end - start;
                let mut groups = vec![];
                let mut order = None;
                let uv = if let Some(t) = &m.textures {
                    let mut ids: Vec<_> = (start..end).collect();
                    if !ids.is_sorted_by_key(|&i| t.faces[i].map) {
                        ids.sort_unstable_by_key(|&i| t.faces[i].map);
                    }
                    let mut at = 0;
                    for run in ids.chunk_by(|&a, &b| t.faces[a].map == t.faces[b].map) {
                        let next = at + run.len() as u32;
                        groups.push((t.faces[run[0]].map as usize, at..next));
                        at = next;
                    }
                    let data: Vec<_> = ids
                        .iter()
                        .map(|&i| t.faces[i].uv.map(|p| p.to_array()))
                        .collect();
                    if groups.len() > 1 {
                        order = Some(ids)
                    }
                    self.dev.create_buffer_init(&util::BufferInitDescriptor {
                        label: Some("OBJ UV coordinates"),
                        contents: bytemuck::cast_slice(&data),
                        usage: BufferUsages::VERTEX,
                    })
                } else {
                    groups.push((0, 0..n as u32));
                    self.empty_uv.clone()
                };
                let faces = self.dev.create_buffer(&BufferDescriptor {
                    label: None,
                    size: (n * size_of::<Triangle>()) as u64,
                    usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.buffers.push(Arc::new(Section {
                    faces,
                    uv,
                    groups,
                    order,
                }));
            }
            let chunk = &self.buffers[section];
            let vertices: Vec<_> = (start..end)
                .map(|j| {
                    let i = chunk.order.as_ref().map_or(j, |ids| ids[j - start]);
                    let f = m.faces[i];
                    let [r, g, b] = f.rgb;
                    let mut flags = f.photo as u8 | ((self.hover.contains(&i) as u8) << 2);
                    if let Some(set) = &m.textures
                        && let Some(map) = set.faces[i].map.checked_sub(1)
                    {
                        flags |= 32 | ((set.maps[map as usize].clamp as u8) << 4);
                        flags |= (f.textured as u8) << 3;
                    }
                    let [pr, pg, pb] = f.print;
                    let [ir, ig, ib] = m.imported.as_ref().map_or(f.rgb, |colours| colours[i]);
                    Triangle {
                        p: m.tris[i].map(|v| v.to_array()),
                        rgba: [r, g, b, flags],
                        print: [pr, pg, pb, f.selected],
                        imported: [ir, ig, ib, 0],
                    }
                })
                .collect();
            let bytes = bytemuck::cast_slice(&vertices);
            self.q.write_buffer(&chunk.faces, 0, bytes);
        }
        self.refresh = false;
    }
}

impl Drop for View {
    fn drop(&mut self) {
        if let Some(surface) = &self.surface {
            self.renderer.write().free_texture(&surface.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_scene_stays_pending_until_drawn_and_ignores_unchanged_frames() {
        let mut cache = SceneCache::default();
        let state = SceneState {
            camera: Mat4::IDENTITY,
            pixels: [1920, 1080],
            wire: false,
            colour: ColourView::Working,
            selection: 0,
        };
        assert!(cache.update(state, false));
        assert!(cache.pending());
        // A discarded egui layout has seen the state but has not drawn it.
        assert!(!cache.update(state, false));
        assert!(cache.pending());
        cache.encoded.store(cache.revision, Ordering::Relaxed);
        for _ in 0..30 {
            assert!(!cache.update(state, false));
            assert!(!cache.pending());
        }
        assert!(cache.update(state, true)); // Same camera, model paint changed.
        let resized = SceneState {
            pixels: [2560, 1440],
            ..state
        };
        assert!(cache.update(resized, false));
        assert!(!cache.update(resized, false));
        assert!(cache.pending());
        cache.encoded.store(cache.revision, Ordering::Relaxed);
        for new in [
            SceneState {
                camera: Mat4::from_rotation_x(0.1),
                ..resized
            },
            SceneState {
                wire: true,
                ..resized
            },
            SceneState {
                colour: ColourView::Imported,
                ..resized
            },
            SceneState {
                selection: 4,
                ..resized
            },
        ] {
            assert!(cache.update(new, false));
            assert!(!cache.update(new, false));
            assert!(cache.pending());
            cache.encoded.store(cache.revision, Ordering::Relaxed);
        }
        assert!(!cache.pending());
    }
}
