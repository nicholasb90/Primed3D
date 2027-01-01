#![cfg_attr(
    all(windows, not(debug_assertions), not(feature = "smoke")),
    windows_subsystem = "windows"
)]
mod canvas;
mod panel;
mod render;
mod slots;
#[cfg(windows)]
mod spacemouse;
use anyhow::{Context, Result};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, TextureHandle, Ui, Vec2};
use glam::{Mat4, Vec3};
use primed_core::*;
use primed_export::{Mode, Output, Settings};
use render::View;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
};

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "Primed3D",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_icon(
                    eframe::icon_data::from_png_bytes(include_bytes!("primed3d_text.png"))
                        .expect("Bundled icon"),
                )
                .with_inner_size([1280., 840.])
                .with_min_inner_size([800., 560.]),
            renderer: eframe::Renderer::Wgpu,
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

const ACCENT: Color32 = Color32::from_rgb(108, 92, 231);
const CYAN: Color32 = Color32::from_rgb(0, 212, 255);
const PINK: Color32 = Color32::from_rgb(255, 45, 149);
const YELLOW: Color32 = Color32::from_rgb(255, 214, 0);
const SITE: &str = "https://primed3d.3drevolution.net";
const YT: &str = "https://www.youtube.com/3DRevolution";
const COFFEE: &str = "https://buymeacoffee.com/3drevolution";
const DETAIL_SELECTION: u8 = 4;
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Tool {
    #[default]
    Brush,
    Sphere,
    Fill,
    Picker,
    Gradient,
    Photo,
    Orient,
    Scale,
    Subdivide,
}
#[derive(PartialEq, Default, Clone, Copy)]
enum Sub {
    #[default]
    Brush,
    Fill,
    Points,
}
#[derive(Default)]
struct Select {
    enabled: bool,
    sub: Sub,
    count: usize,
}
struct Gradient {
    ends: [Rgb; 2],
    steps: u32,
    yaw: f32,
    pitch: f32,
    pivot: f32,
    points: Vec<Vec3>,
    sel: Select,
}
impl Gradient {
    fn dir(&self) -> Vec3 {
        let (s, c) = self.yaw.to_radians().sin_cos();
        let (p, q) = self.pitch.to_radians().sin_cos();
        Vec3::new(s * q, c * q, p)
    }
}
struct Image {
    bytes: Arc<[u8]>,
    w: usize,
    h: usize,
    texture: TextureHandle,
}
struct Photo {
    image: Option<Image>,
    scale: f32,
    angle: f32,
    offset: Vec2,
    opacity: f32,
    xray: bool,
    sel: Select,
}
enum Done {
    Loaded(String, Mesh),
    SubdivisionReady(Subdivision),
    Subdivided(Mesh),
    Reduced(ColourReduction),
    Processed(Output),
    Saved,
    Image(usize, usize, Arc<[u8]>),
}
struct Task {
    rx: mpsc::Receiver<Result<Done>>,
    status: &'static str,
    pct: Arc<AtomicU32>,
}
struct App {
    #[cfg(feature = "smoke")]
    smoke_step: u8,
    #[cfg(feature = "smoke")]
    smoke_baseline_passes: u64,
    #[cfg(feature = "smoke")]
    smoke_imported_button: Rect,
    name: String,
    logo: TextureHandle,
    hover_key: Option<(usize, u32)>,
    mesh: Option<Arc<Mesh>>,
    history: History,
    view: View,
    cam: canvas::Camera,
    blender_navigation: bool,
    #[cfg(windows)]
    space_mouse: spacemouse::SpaceMouse,
    #[cfg(all(windows, feature = "smoke"))]
    space_mouse_smoke: Option<std::time::Instant>,
    tool: Tool,
    base: Rgb,
    colour: Rgb,
    radius: f32,
    angle: bool,
    degrees: f32,
    grad: Gradient,
    photo: Photo,
    detail_sel: Select,
    detail_level: u8,
    confirm_subdivision: Option<Subdivision>,
    simplify_count: usize,
    process_colours: bool,
    show_imported: bool,
    wire: bool,
    grid: bool,
    scale: f32,
    config: Settings,
    task: Option<Task>,
    output: Option<Arc<Output>>,
    slots: slots::Slots,
    stale: bool,
    light: bool,
    help: bool,
    terms: bool,
    filaments: bool,
    thanks: bool,
    message: String,

    last_rect: Rect,
    dragging: bool,
}
impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let logo = image::load_from_memory(include_bytes!("primed3d_text.png"))
            .unwrap()
            .thumbnail(140, 116)
            .to_rgba8();
        let mut app = Self {
            #[cfg(feature = "smoke")]
            smoke_step: 0,
            #[cfg(feature = "smoke")]
            smoke_baseline_passes: 0,
            #[cfg(feature = "smoke")]
            smoke_imported_button: Rect::NOTHING,
            logo: cc.egui_ctx.load_texture(
                "Primed3D",
                egui::ColorImage::from_rgba_unmultiplied(
                    [logo.width() as usize, logo.height() as usize],
                    logo.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            ),
            hover_key: None,
            name: String::new(),
            mesh: None,
            history: History::default(),
            view: View::new(cc.wgpu_render_state.as_ref().unwrap()),
            cam: Default::default(),
            blender_navigation: cc
                .storage
                .and_then(|s| s.get_string("navigation"))
                .as_deref()
                != Some("primed"),
            #[cfg(windows)]
            space_mouse: spacemouse::SpaceMouse::new(cc),
            #[cfg(all(windows, feature = "smoke"))]
            space_mouse_smoke: None,
            tool: Tool::default(),
            base: BASE,
            colour: [255, 0, 0],
            radius: 5.,
            angle: false,
            degrees: 45.,
            grad: Gradient {
                ends: [[255, 0, 0], [0, 0, 255]],
                steps: 64,
                yaw: 0.,
                pitch: 0.,
                pivot: 0.5,
                points: vec![],
                sel: Default::default(),
            },
            photo: Photo {
                image: None,
                scale: 100.,
                angle: 0.,
                offset: Vec2::ZERO,
                opacity: 0.7,
                xray: false,
                sel: Default::default(),
            },
            detail_sel: Select::default(),
            detail_level: 1,
            confirm_subdivision: None,
            simplify_count: 4,
            process_colours: false,
            show_imported: false,
            wire: false,
            grid: true,
            scale: 100.,
            config: Settings::default(),
            task: None,
            output: None,
            slots: Default::default(),
            stale: false,
            light: cc.storage.and_then(|s| s.get_string("theme")).as_deref() == Some("light"),
            help: cc.storage.and_then(|s| s.get_string("visited")).is_none(),
            terms: false,
            filaments: false,
            thanks: false,
            message: String::new(),

            last_rect: Rect::NOTHING,
            dragging: false,
        };
        app.style(&cc.egui_ctx);
        #[cfg(feature = "smoke")]
        {
            app.help = std::env::var_os("PRIMED_TEST_HELP").is_some();
            println!(
                "Adapter: {:?}",
                cc.wgpu_render_state.as_ref().unwrap().adapter.get_info()
            );
        }
        if let Some(path) = std::env::args_os()
            .nth(1)
            .map(PathBuf::from)
            .filter(|p| p.is_file())
        {
            app.load(&cc.egui_ctx, path, vec![])
        }
        app
    }
    fn style(&self, ctx: &egui::Context) {
        let mut v = if self.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        v.panel_fill = if self.light {
            Color32::from_rgb(244, 245, 248)
        } else {
            Color32::from_rgb(26, 29, 39)
        };
        v.window_fill = v.panel_fill;
        if !self.light {
            v.widgets.inactive.bg_fill = Color32::from_rgb(37, 41, 54);
            v.widgets.inactive.weak_bg_fill = v.widgets.inactive.bg_fill;
            v.override_text_color = Some(Color32::from_rgb(228, 230, 239));
            v.hyperlink_color = CYAN;
        }
        v.selection.bg_fill = if self.light {
            Color32::from_rgb(201, 195, 255)
        } else {
            ACCENT
        };
        v.selection.stroke = egui::Stroke::new(1.0_f32, Color32::WHITE);
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(7., 7.);
            s.spacing.button_padding = Vec2::new(9., 6.);
            s.spacing.slider_width = 130.;
        });
    }
    fn start(
        &mut self,
        ctx: &egui::Context,
        status: &'static str,
        job: impl FnOnce(&dyn Fn(f32)) -> Result<Done> + Send + 'static,
    ) {
        if self.task.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let pct = Arc::new(AtomicU32::new(0));
        self.task = Some(Task {
            rx,
            status,
            pct: pct.clone(),
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = job(&|p| {
                pct.store((p * 100.) as u32, Ordering::Relaxed);
                ctx.request_repaint()
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn load(&mut self, ctx: &egui::Context, path: PathBuf, assets: Vec<PathBuf>) {
        self.commit();
        let base = self.base;
        self.start(ctx, "Opening model", move |_| {
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut mesh =
                primed_io::load_with_assets(&path, &assets).context("Could not open model")?;
            if mesh.faces.iter().any(|f| f.painted) {
                let mut imported = Vec::new();
                imported.try_reserve_exact(mesh.faces.len())?;
                imported.extend(mesh.faces.iter().map(|f| f.rgb));
                mesh.imported = Some(imported);
            }
            if base != BASE {
                for f in &mut mesh.faces {
                    if !f.painted {
                        f.rgb = base;
                        f.print = quantize(base)
                    }
                }
            }
            Ok(Done::Loaded(name, mesh))
        });
    }
    fn prepare_subdivision(&mut self, ctx: &egui::Context) {
        self.commit();
        let Some(m) = self.mesh.clone() else { return };
        let depth = self.detail_level;
        let mask = self.detail_sel.enabled.then_some(DETAIL_SELECTION);
        self.start(ctx, "Counting subdivision faces", move |_| {
            Ok(Done::SubdivisionReady(m.plan_subdivision(depth, mask)?))
        });
    }
    fn apply_subdivision(&mut self, ctx: &egui::Context, plan: Subdivision) {
        let Some(m) = self.mesh.clone() else { return };
        self.start(ctx, "Increasing resolution", move |progress| {
            Ok(Done::Subdivided(m.subdivide(plan, progress)?))
        });
    }
    fn simplify(&mut self, ctx: &egui::Context) {
        self.commit();
        let Some(m) = self.mesh.clone() else { return };
        let limit = self.simplify_count;
        self.start(ctx, "Simplifying colours", move |progress| {
            Ok(Done::Reduced(m.reduce_colours(limit, progress)?))
        });
    }
    fn process(&mut self, ctx: &egui::Context) {
        self.commit();
        let Some(m) = self.mesh.clone() else { return };
        let opt = self.config.clone();
        let name = self.name.clone();
        self.start(ctx, "Processing 3MF", move |progress| {
            Ok(Done::Processed(primed_export::process(
                &m, &name, &opt, progress,
            )?))
        });
    }
    fn poll(&mut self, ctx: &egui::Context) -> Result<()> {
        let Some(task) = &self.task else {
            return Ok(());
        };
        let next = match task.rx.try_recv() {
            Ok(done) => done,
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
                return Ok(());
            }
            Err(_) => Err(anyhow::anyhow!("The background operation stopped.")),
        };
        self.task = None;
        match next? {
            Done::Loaded(name, m) => {
                self.name = name;
                self.cam.reset(&m);
                self.view.reset_geometry();
                self.hover_key = None;
                self.scale = 100.;
                self.history = History::default();
                self.tool = Tool::Brush;
                self.output = None;
                self.slots = Default::default();
                self.stale = false;
                self.grad.sel = Select::default();
                self.photo.sel = Select::default();
                self.photo.xray = false;
                self.detail_sel = Select::default();
                self.confirm_subdivision = None;
                self.process_colours = false;
                self.grad.points.clear();
                self.photo.image = None;
                self.mesh = Some(Arc::new(m));
            }
            Done::SubdivisionReady(plan) => self.confirm_subdivision = Some(plan),
            Done::Subdivided(mut m) => {
                for face in &mut m.faces {
                    face.selected &= !DETAIL_SELECTION;
                }
                self.mesh = Some(Arc::new(m));
                self.history = History::default();
                self.view.reset_geometry();
                self.hover_key = None;
                self.tool = Tool::Brush;
                self.process_colours = true;
                self.update_counts();
                self.invalidate();
            }
            Done::Reduced(edit) => {
                let colours = edit.colours;
                let mesh = self
                    .mesh
                    .as_mut()
                    .and_then(Arc::get_mut)
                    .context("The model is busy")?;
                if self.history.apply_reduction(mesh, edit)? {
                    self.view.update_colours = true;
                    self.process_colours = true;
                    self.hover_key = None;
                    self.invalidate();
                } else {
                    self.message =
                        format!("The model already has {colours} representative colours.");
                }
            }
            Done::Processed(out) => {
                self.slots.prepare(&out);
                self.output = Some(Arc::new(out));
                self.stale = false
            }
            Done::Saved => self.thanks = true,
            Done::Image(w, h, bytes) => {
                let max = ctx.input(|i| i.max_texture_side);
                let preview = if w.max(h) > max {
                    let step = w.max(h).div_ceil(max);
                    let mut pixels = vec![];
                    for y in (0..h).step_by(step) {
                        for x in (0..w).step_by(step) {
                            let i = 4 * (y * w + x);
                            pixels.extend_from_slice(&bytes[i..i + 4]);
                        }
                    }
                    egui::ColorImage::from_rgba_unmultiplied(
                        [w.div_ceil(step), h.div_ceil(step)],
                        &pixels,
                    )
                } else {
                    egui::ColorImage::from_rgba_unmultiplied([w, h], &bytes)
                };
                let texture = ctx.load_texture("photo", preview, egui::TextureOptions::LINEAR);
                self.photo.image = Some(Image {
                    w,
                    h,
                    bytes,
                    texture,
                });
                self.photo.reset();
            }
        }
        Ok(())
    }
    fn invalidate(&mut self) {
        if self.output.take().is_some() {
            self.stale = true
        }
    }
    fn commit(&mut self) {
        if self.history.commit() {
            self.invalidate()
        }
        self.dragging = false
    }
    fn error(&mut self, e: anyhow::Error) {
        if let Some(m) = self.mesh.as_mut().and_then(Arc::get_mut) {
            self.history.cancel(m);
            self.update_counts();
            self.view.reset_geometry();
            self.hover_key = None;
        }
        self.dragging = false;
        self.message = format!("{e:#}");
    }
    fn update_counts(&mut self) {
        if let Some(m) = &self.mesh {
            self.grad.sel.count = m.faces.iter().filter(|f| f.selected & 1 != 0).count();
            self.photo.sel.count = m.faces.iter().filter(|f| f.selected & 2 != 0).count();
            self.detail_sel.count = m
                .faces
                .iter()
                .filter(|f| f.selected & DETAIL_SELECTION != 0)
                .count();
        }
    }
    fn history(&mut self, redo: bool) -> Result<()> {
        if let Some(m) = self.mesh.as_mut().and_then(Arc::get_mut) {
            self.history.step(m, redo)?;
            self.update_counts();
            self.invalidate();
        }
        Ok(())
    }
    fn change_geometry(&mut self, factor: f32, face: Option<usize>) -> Result<()> {
        if let Some(m) = self.mesh.as_mut().and_then(Arc::get_mut) {
            m.transform(factor, face)?;
            self.history.invalidate_projection();
            self.cam.reset(m);
            self.view.reset_geometry();
            self.hover_key = None;
            self.scale *= factor;
            self.grad.points.clear();
            self.invalidate();
        }
        Ok(())
    }
    fn frame(&mut self, ctx: &egui::Context) -> Result<()> {
        self.poll(ctx)?;
        let busy = self.task.is_some();
        let modal = busy
            || self.help
            || self.terms
            || self.thanks
            || self.filaments
            || self.slots.is_open()
            || self.confirm_subdivision.is_some()
            || !self.message.is_empty();
        if !busy
            && self.confirm_subdivision.is_none()
            && let Some((path, assets)) = ctx.input(|i| {
                let dropped: Vec<_> = i
                    .raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect();
                let model = dropped
                    .iter()
                    .find(|p| {
                        p.extension().is_some_and(|e| {
                            ["stl", "3mf", "obj"]
                                .iter()
                                .any(|x| e.eq_ignore_ascii_case(x))
                        })
                    })?
                    .clone();
                Some((model, dropped))
            })
        {
            self.help = false;
            self.load(ctx, path, assets);
        }
        if !modal && !ctx.wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                self.history(false)?
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)) {
                self.history(true)?
            }
            for (j, key) in [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
            ]
            .iter()
            .enumerate()
            {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, *key)) {
                    self.cam.preset(j)
                }
            }
        }
        let old = self.config.clone();
        self.header(ctx, modal);
        egui::SidePanel::left("tools")
            .exact_width(298.)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!modal && self.task.is_none(), |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.tools(ui))
                        .inner
                })
                .inner
            })
            .inner?;
        if self.config != old {
            self.invalidate()
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(if self.light {
                Color32::from_rgb(232, 234, 240)
            } else {
                Color32::from_rgb(15, 17, 23)
            }))
            .show(ctx, |ui| self.canvas(ui, !modal && self.task.is_none()))
            .inner?;
        self.dialogs(ctx);
        #[cfg(all(windows, feature = "smoke"))]
        if std::env::var_os("PRIMED_TEST_SPACEMOUSE").is_some() {
            self.smoke_space_mouse(ctx);
            return Ok(());
        }
        #[cfg(feature = "smoke")]
        {
            let finished = if std::env::var_os("PRIMED_TEST_CACHE").is_some() {
                46
            } else if std::env::var_os("PRIMED_TEST_DETAIL").is_some() {
                10
            } else {
                7
            };
            if self.task.is_none() && self.smoke_step >= finished && ctx.cumulative_pass_nr() > 5 {
                if let Some(img) = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                }) {
                    image::save_buffer(
                        "target/smoke.png",
                        img.as_raw(),
                        img.width() as u32,
                        img.height() as u32,
                        image::ColorType::Rgba8,
                    )?;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                }
            }
            ctx.request_repaint();
        }
        Ok(())
    }
}
#[cfg(feature = "smoke")]
impl App {
    #[cfg(windows)]
    fn smoke_space_mouse(&mut self, ctx: &egui::Context) {
        if self.mesh.is_none() || self.task.is_some() || self.view.mesh_pass_count() == 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        let (axes, messages) = self.space_mouse.diagnostics();
        let passes = self.view.mesh_pass_count();
        let start = self.space_mouse_smoke.get_or_insert_with(|| {
            println!(
                "SpaceMouse detected with {axes} HID axes. Move the cap with Primed3D focused."
            );
            std::time::Instant::now()
        });
        if start.elapsed().as_secs() >= 40 && self.smoke_step < 2 {
            println!(
                "SpaceMouse result: {axes} HID axes, {messages} motion messages, {passes} mesh passes."
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            self.smoke_step = 2;
            return;
        }
        if messages > 0 && passes > 1 && self.smoke_step == 0 {
            println!("SpaceMouse motion reached the viewport.");
            self.smoke_step = 1;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }

    fn smoke_cache(&mut self, ctx: &egui::Context) {
        if self.task.is_some() || !self.last_rect.is_positive() || self.smoke_step >= 46 {
            return;
        }
        let Some(m) = &self.mesh else { return };
        self.smoke_step += 1;
        let passes = self.view.mesh_pass_count();
        // Warm up egui and the window surface before counting mesh passes.
        match self.smoke_step {
            5 => {
                assert!(passes > 0);
                self.smoke_baseline_passes = passes;
            }
            6..=35 => {
                self.colour[0] = self.smoke_step;
                self.radius = f32::from(self.smoke_step);
                self.grid = !self.grid;
                self.help = self.smoke_step.is_multiple_of(2);
            }
            36 => {
                assert_eq!(
                    passes, self.smoke_baseline_passes,
                    "UI-only updates rendered the mesh"
                );
                self.wire = !self.wire;
            }
            37 => {
                assert_eq!(passes, self.smoke_baseline_passes + 1, "Wireframe change");
                self.cam.preset(0);
            }
            38 => {
                assert_eq!(passes, self.smoke_baseline_passes + 2, "Camera change");
                let mesh = Arc::get_mut(self.mesh.as_mut().unwrap()).unwrap();
                let paint = mesh.faces[0].paint([5, 5, 255]);
                self.history.edit(mesh, 0, paint).unwrap();
                self.commit();
            }
            39 => {
                assert_eq!(passes, self.smoke_baseline_passes + 3, "Paint change");
                self.process_colours = !self.process_colours;
            }
            40..=45 => {
                assert_eq!(
                    passes,
                    self.smoke_baseline_passes + 4,
                    "Colour preview change"
                );
                self.colour[1] = self.smoke_step;
            }
            46 => {
                assert_eq!(passes, self.smoke_baseline_passes + 4);
                println!(
                    "Viewport cache verified on {} triangles. 36 UI-only updates: 0 mesh passes. Wireframe, camera, paint, colour preview: 1 mesh pass each.",
                    m.tris.len()
                );
            }
            _ => {}
        }
        ctx.request_repaint();
    }

    fn smoke_detail(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.task.is_some() || !self.last_rect.is_positive() || self.smoke_step >= 10 {
            return;
        }
        let Some(m) = &self.mesh else { return };
        self.smoke_step += 1;
        let pointer = |input: &mut egui::RawInput, pos, pressed| {
            input.events.push(egui::Event::PointerMoved(pos));
            input.events.push(egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            });
        };
        match self.smoke_step {
            1 => {
                self.detail_sel.enabled = true;
                self.tool = Tool::Subdivide;
            }
            2 | 3 => {
                let pos = m
                    .tris
                    .iter()
                    .enumerate()
                    .find_map(|(i, &tri)| {
                        let p = self.cam.position(self.last_rect, center(tri))?;
                        let (hit, _) = m.pick(self.cam.eye(), self.cam.ray(self.last_rect, p))?;
                        (hit == i && m.faces[i].textured).then_some(p)
                    })
                    .expect("Fixture should show a textured face");
                pointer(input, pos, self.smoke_step == 2);
            }
            4 => {
                assert!(
                    self.detail_sel.count > 0,
                    "Viewport brush must select a face"
                );
                self.prepare_subdivision(ctx);
            }
            5 => {
                let plan = self
                    .confirm_subdivision
                    .take()
                    .expect("Subdivision preview");
                assert!(plan.triangles > m.tris.len());
                self.apply_subdivision(ctx, plan);
            }
            6 => {
                assert!(m.tris.len() > 12, "Fixture should have been subdivided");
                assert!(self.process_colours);
                assert_eq!(self.detail_sel.count, 0);
                self.simplify(ctx);
            }
            7 => {
                let colours: std::collections::HashSet<_> =
                    m.faces.iter().map(|f| f.print).collect();
                assert!(colours.len() <= 4 && m.faces.iter().all(|f| !f.textured));
                self.history(false).unwrap();
                assert!(self.mesh.as_ref().unwrap().faces.iter().any(|f| f.textured));
                self.history(true).unwrap();
                assert!(self.smoke_imported_button.is_positive());
                pointer(input, self.smoke_imported_button.center(), true);
            }
            8 => {
                assert!(
                    self.show_imported && self.view.colour_view == render::ColourView::Imported
                );
                pointer(input, self.smoke_imported_button.center(), false);
            }
            9 => {
                assert!(
                    !self.show_imported && self.view.colour_view == render::ColourView::PreProcess
                );
                self.config.mode = Mode::Wkcmy;
                self.process(ctx);
            }
            10 => {
                let output = self.output.as_ref().expect("Refined model did not export");
                output
                    .save(std::path::Path::new("target/detail-test.3mf"))
                    .unwrap();
                println!(
                    "Verified viewport subdivision, simplification undo and redo, imported hold, and {} exported triangles",
                    output.triangles
                );
            }
            _ => unreachable!(),
        }
        ctx.request_repaint();
    }
}

impl eframe::App for App {
    #[cfg(feature = "smoke")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        #[cfg(windows)]
        if std::env::var_os("PRIMED_TEST_SPACEMOUSE").is_some() {
            return;
        }
        if std::env::var_os("PRIMED_TEST_CACHE").is_some() {
            self.smoke_cache(ctx);
            return;
        }
        if std::env::var_os("PRIMED_TEST_DETAIL").is_some() {
            self.smoke_detail(ctx, input);
            return;
        }
        if self.task.is_some() || !self.last_rect.is_positive() || self.smoke_step >= 7 {
            return;
        }
        self.smoke_step += 1;
        let Some(m) = &self.mesh else {
            self.smoke_step = 7;
            return;
        };
        let pos = self
            .cam
            .position(self.last_rect, center(m.tris[m.tris.len() / 3]))
            .unwrap();
        input.events.push(egui::Event::PointerMoved(pos));
        match self.smoke_step {
            2 | 3 => input.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: self.smoke_step == 2,
                modifiers: egui::Modifiers::NONE,
            }),
            4 => {
                assert!(self.history.can_undo(), "viewport press did not paint");
                self.history(false).unwrap();
            }
            5 => {
                assert!(self.history.can_redo());
                self.history(true).unwrap();
            }
            6 => {
                println!("Verified stroke, undo and redo on {} faces", m.tris.len());
                if std::env::var_os("PRIMED_TEST_PHOTO").is_some() {
                    self.light = true;
                    self.style(ctx);
                    self.photo.xray = std::env::var_os("PRIMED_TEST_XRAY").is_some();
                    if self.photo.xray {
                        self.photo.scale = 500.;
                    }
                    let bytes: Arc<[u8]> = Arc::from([
                        255, 0, 0, 255, 0, 255, 255, 255, 255, 255, 0, 255, 255, 0, 255, 255,
                    ]);
                    self.photo.image = Some(Image {
                        w: 2,
                        h: 2,
                        texture: ctx.load_texture(
                            "test",
                            egui::ColorImage::from_rgba_unmultiplied([2, 2], &bytes),
                            egui::TextureOptions::NEAREST,
                        ),
                        bytes,
                    });
                    self.tool = Tool::Photo;
                    self.apply_photo().unwrap();
                    let mesh = self.mesh.as_ref().unwrap();
                    assert!(mesh.faces.iter().any(|f| f.photo));
                    if self.photo.xray {
                        assert!(
                            mesh.faces.iter().zip(&mesh.tris).any(|(f, &t)| {
                                f.photo && normal(t).dot(self.cam.eye() - center(t)) <= 0.
                            }),
                            "X-ray projection should reach back-facing surfaces"
                        );
                    }
                    self.process(ctx);
                }
            }
            7 if std::env::var_os("PRIMED_TEST_PHOTO").is_some() => {
                let output = self.output.as_ref().expect("photo did not export");
                let (path, label) = if self.photo.xray {
                    ("target/test-xray-photo.3mf", "X-ray photo")
                } else {
                    ("target/test-photo.3mf", "photo")
                };
                output.save(std::path::Path::new(path)).unwrap();
                println!(
                    "Verified {label} export with {} triangles",
                    output.triangles
                );
            }
            _ => {}
        }
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Err(e) = self.frame(ctx) {
            self.error(e)
        }
    }
    fn save(&mut self, s: &mut dyn eframe::Storage) {
        if cfg!(feature = "smoke") {
            return;
        }
        s.set_string("visited", "yes".into());
        s.set_string("theme", if self.light { "light" } else { "dark" }.into());
        s.set_string(
            "navigation",
            if self.blender_navigation {
                "blender"
            } else {
                "primed"
            }
            .into(),
        );
        #[cfg(windows)]
        self.space_mouse.save(s);
    }
}
