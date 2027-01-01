use super::*;
use egui::{Align2, FontId, PointerButton, Sense, Stroke};
use std::f32::consts::{FRAC_PI_2 as HALF, PI};

#[derive(Clone, Copy)]
enum MiddleDrag {
    Orbit,
    Pan,
    Zoom { start_y: f32, distance: f32 },
}

pub struct Camera {
    pub focus: Vec3,
    yaw: f32,
    pitch: f32,
    roll: f32,
    distance: f32,
    span: f32,
    middle_drag: Option<MiddleDrag>,
    #[cfg(windows)]
    pub(super) orbit_center: Option<Vec3>,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            focus: Vec3::ZERO,
            yaw: PI / 4.,
            pitch: PI / 3.,
            roll: 0.,
            distance: 100.,
            span: 50.,
            middle_drag: None,
            #[cfg(windows)]
            orbit_center: None,
        }
    }
}
impl Camera {
    pub fn reset(&mut self, m: &Mesh) {
        let span = m.size().max_element().max(1e-5);
        *self = Self {
            focus: m.middle(),
            span,
            distance: span * 2.,
            ..Default::default()
        }
    }
    pub fn preset(&mut self, i: usize) {
        self.clear_gesture();
        self.roll = 0.;
        (self.yaw, self.pitch) = [
            (HALF, HALF),
            (-HALF, HALF),
            (PI, HALF),
            (0., HALF),
            (0., 0.001),
            (0., PI - 0.001),
        ][i]
    }
    fn back(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        let (a, b) = self.pitch.sin_cos();
        Vec3::new(c * a, s * a, b)
    }
    pub(super) fn eye(&self) -> Vec3 {
        self.focus + self.back() * self.distance
    }
    fn matrix(&self, r: Rect) -> Mat4 {
        let v = Mat4::look_to_rh(self.eye(), -self.back(), self.screen_axes().1);
        Mat4::perspective_rh(
            PI / 4.,
            r.aspect_ratio(),
            self.distance * 0.001,
            self.distance + self.span * 8.,
        ) * v
    }
    fn screen_axes(&self) -> (Vec3, Vec3) {
        // The azimuth defines screen right even when looking straight down or up.
        let (s, c) = self.yaw.sin_cos();
        let right = Vec3::new(-s, c, 0.);
        let up = self.back().cross(right);
        let (sin, cos) = self.roll.sin_cos();
        (right * cos + up * sin, up * cos - right * sin)
    }
    fn clear_gesture(&mut self) {
        self.middle_drag = None;
        #[cfg(windows)]
        {
            self.orbit_center = None;
        }
    }
    fn switch_navigation(&mut self, blender: bool) {
        self.clear_gesture();
        self.roll = 0.;
        if !blender {
            // Return to the upright hemisphere without changing the eye position.
            if self.pitch.sin() < 0. {
                self.yaw += PI;
            }
            self.pitch = self.pitch.cos().acos().clamp(0.001, PI - 0.001);
        }
    }
    fn units_per_point(&self, r: Rect) -> f32 {
        2. * (PI / 8.).tan() * self.distance / r.height()
    }
    fn turntable(&mut self, angles: Vec2, pivot: Vec3) {
        if angles == Vec2::ZERO {
            return;
        }
        let yaw = if self.pitch.sin() < 0. {
            -angles.x
        } else {
            angles.x
        };
        if pivot != self.focus {
            let tilt = glam::Quat::from_axis_angle(self.screen_axes().0, angles.y);
            let rotation = glam::Quat::from_rotation_z(yaw) * tilt;
            self.focus = pivot + rotation * (self.focus - pivot);
        }
        self.yaw = (self.yaw + yaw) % (2. * PI);
        self.pitch = (self.pitch + angles.y) % (2. * PI);
    }
    #[cfg(windows)]
    fn automatic_center(&self, mesh: &Mesh, r: Rect) -> Option<Vec3> {
        let center = mesh.middle();
        let extent = mesh.size() * 0.4;
        let fits = (0..8).all(|i| {
            let corner = Vec3::select(
                glam::BVec3::new(i & 1 != 0, i & 2 != 0, i & 4 != 0),
                extent,
                -extent,
            );
            self.position(r, center + corner)
                .is_some_and(|p| r.contains(p))
        });
        if fits {
            return Some(center);
        }
        // Sample the central 10% square once per gesture using the mesh index.
        // A GPU depth readback here would stall the viewport.
        let eye = self.eye();
        let back = self.back();
        let mut closest = f32::INFINITY;
        let mut hit = None;
        for y in [0., -1., 1., -2., 2.] {
            for x in [0., -1., 1., -2., 2.] {
                let pixel = r.center() + Vec2::new(x, y) * (r.width() * 0.025);
                if r.contains(pixel)
                    && let Some((_, p)) = mesh.pick(eye, self.ray(r, pixel))
                {
                    let depth = (eye - p).dot(back);
                    if depth > 0. && depth < closest {
                        closest = depth;
                        hit = Some(p);
                    }
                }
            }
        }
        hit
    }
    #[cfg(windows)]
    pub(super) fn begin_object_motion(&mut self, mesh: &Mesh, r: Rect) {
        let pivot = self
            .automatic_center(mesh, r)
            .or(self.orbit_center)
            .unwrap_or(self.focus);
        let back = self.back();
        let depth = (self.eye() - pivot).dot(back);
        if depth > 0. {
            // Change the focal plane along the view axis, keeping the eye fixed.
            let distance = depth.clamp(self.span * 0.001, self.span * 1000.);
            self.focus += back * (self.distance - distance);
            self.distance = distance;
            self.orbit_center = Some(pivot);
        } else {
            self.orbit_center = Some(self.focus);
        }
    }
    #[cfg(windows)]
    pub(super) fn object_motion(&mut self, r: Rect, pan: Vec2, zoom: f32, orbit: Vec2) {
        self.turntable(orbit, self.orbit_center.unwrap_or(self.focus));
        self.zoom(zoom);
        let (right, up) = self.screen_axes();
        self.focus -= (right * pan.x + up * pan.y) * self.units_per_point(r);
    }
    #[cfg(any(windows, test))]
    pub(super) fn navigate(&mut self, pan: Vec2, zoom: f32, orbit: Vec2, roll: f32) {
        self.yaw = (self.yaw + orbit.x).rem_euclid(2. * PI);
        self.pitch = (self.pitch + orbit.y).clamp(0.001, PI - 0.001);
        self.roll = (self.roll + roll) % (2. * PI);
        let (right, up) = self.screen_axes();
        self.focus -= (right * pan.x + up * pan.y) * self.distance;
        self.zoom(zoom);
    }
    #[cfg(windows)]
    pub(super) fn level(&mut self) {
        self.roll = 0.;
    }
    fn zoom(&mut self, amount: f32) {
        self.distance = (self.distance * amount.exp()).clamp(self.span * 0.001, self.span * 1000.);
    }
    fn mouse_navigation(&mut self, i: &egui::InputState, r: Rect, blender: bool) -> bool {
        let pointer = &i.pointer;
        let delta = pointer.delta();
        let mods = i.modifiers;
        let orbit = pointer.secondary_down() || pointer.primary_down() && mods.alt;
        let pan = pointer.primary_down() && mods.shift;
        if !blender {
            if orbit {
                self.yaw -= delta.x * 0.005;
                self.pitch = (self.pitch - delta.y * 0.005).clamp(0.001, PI - 0.001);
            }
            if pan || pointer.middle_down() {
                let (side, up) = self.screen_axes();
                self.focus += (side * (-delta.x) + up * delta.y) * self.distance * 0.001;
            }
            self.zoom(-i.smooth_scroll_delta.y * 0.002);
            return orbit || pan || pointer.middle_down();
        }

        if !pointer.middle_down() {
            self.middle_drag = None;
        } else if pointer.button_pressed(PointerButton::Middle) {
            let origin = pointer.press_origin().unwrap_or(r.center());
            self.middle_drag = Some(if mods.ctrl {
                MiddleDrag::Zoom {
                    start_y: origin.y,
                    distance: self.distance,
                }
            } else if mods.shift {
                MiddleDrag::Pan
            } else {
                MiddleDrag::Orbit
            });
        }
        let action = self
            .middle_drag
            .or(orbit.then_some(MiddleDrag::Orbit))
            .or(pan.then_some(MiddleDrag::Pan));
        let delta = if pointer.any_pressed() {
            pointer
                .hover_pos()
                .zip(pointer.press_origin())
                .map_or(Vec2::ZERO, |(a, b)| a - b)
        } else {
            delta
        };
        match action {
            Some(MiddleDrag::Orbit) => {
                self.turntable(-delta * 0.4_f32.to_radians(), self.focus);
            }
            Some(MiddleDrag::Pan) => {
                let (side, up) = self.screen_axes();
                self.focus += (up * delta.y - side * delta.x) * self.units_per_point(r);
            }
            Some(MiddleDrag::Zoom { start_y, distance }) => {
                if let Some(pos) = pointer.hover_pos() {
                    let factor = 1. + 2. * (pos.y - start_y) / (start_y - r.top() + 5.);
                    self.distance = (distance * factor).clamp(self.span * 0.001, self.span * 1000.);
                }
            }
            None => {}
        }
        for event in &i.events {
            if let egui::Event::MouseWheel { unit, delta, .. } = event {
                let amount = match unit {
                    egui::MouseWheelUnit::Point => delta.y * 0.002,
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                        delta.y * 1.2_f32.ln()
                    }
                };
                self.zoom(-amount);
            }
        }
        action.is_some() || pointer.middle_down()
    }
    pub fn position(&self, r: Rect, p: Vec3) -> Option<Pos2> {
        let v = self.matrix(r) * p.extend(1.);
        if v.w <= 0. {
            return None;
        }
        Some(r.center() + Vec2::new(v.x * r.width(), -v.y * r.height()) * (0.5 / v.w))
    }
    pub(super) fn ray(&self, r: Rect, p: Pos2) -> Vec3 {
        let offset = p - r.center();
        let (right, up) = self.screen_axes();
        let lateral = (right * offset.x - up * offset.y) * (2. * (PI / 8.).tan() / r.height());
        (lateral - self.back()).normalize()
    }
}
impl Photo {
    pub fn reset(&mut self) {
        self.angle = 0.;
        self.scale = 100.;
        self.offset = Vec2::ZERO;
    }
    fn size(&self, r: Rect) -> Vec2 {
        let img = self.image.as_ref().unwrap();
        Vec2::new(1., img.h as f32 / img.w as f32)
            * (r.width() * 0.5).min(400.)
            * (self.scale / 100.)
    }
    fn matrix(&self, r: Rect) -> Mat4 {
        let size = self.size(r);
        Mat4::from_translation(Vec3::new(0.5, 0.5, 0.))
            * Mat4::from_scale(Vec3::new(1. / size.x, 1. / size.y, 1.))
            * Mat4::from_rotation_z(-self.angle.to_radians())
            * Mat4::from_translation(Vec3::new(-self.offset.x, -self.offset.y, 0.))
            * Mat4::from_scale(Vec3::new(r.width() * 0.5, -r.height() * 0.5, 1.))
    }
    fn overlay(&mut self, ui: &mut Ui, r: Rect, enabled: bool) -> bool {
        let Some(img) = &self.image else { return false };
        let size = self.size(r);
        let centre = r.center() + self.offset;
        let rot = egui::emath::Rot2::from_angle(self.angle.to_radians());
        let corners = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
            .map(|(x, y)| centre + rot * (Vec2::new(x, y) * size * 0.5));
        let mut mesh = egui::Mesh::with_texture(img.texture.id());
        for (pos, uv) in corners
            .into_iter()
            .zip([(0., 0.), (1., 0.), (1., 1.), (0., 1.)])
        {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: Pos2::new(uv.0, uv.1),
                color: Color32::from_white_alpha((self.opacity * 255.) as u8),
            });
        }
        mesh.indices.extend([0, 1, 2, 2, 3, 0]);
        let painter = ui.painter_at(r);
        painter.add(mesh);
        painter.add(egui::Shape::closed_line(
            corners.to_vec(),
            Stroke::new(1.0_f32, CYAN),
        ));
        let handle = Rect::from_center_size(corners[2], Vec2::splat(13.));
        painter.rect_filled(handle, 2., CYAN);
        if !enabled {
            return false;
        }
        let resize = ui.interact(handle, ui.id().with("size"), Sense::drag());
        if resize.dragged_by(PointerButton::Primary) {
            let delta = ui.input(|i| i.pointer.delta());
            let dir = corners[2] - centre;
            self.scale = (self.scale * (1. + delta.dot(dir) / dir.length_sq())).clamp(10., 500.);
            return true;
        }
        if !self.sel.enabled || ui.input(|i| i.modifiers.command) {
            let region = Rect::from_points(&corners).intersect(r);
            let drag = ui.interact(region, ui.id().with("move"), Sense::drag());
            if drag.dragged_by(PointerButton::Primary) {
                self.offset += ui.input(|i| i.pointer.delta());
                return true;
            }
        }
        false
    }
}
impl App {
    pub fn sub(&self) -> Option<Sub> {
        match self.tool {
            Tool::Gradient if self.grad.sel.enabled => Some(self.grad.sel.sub),
            Tool::Photo if self.photo.sel.enabled => Some(self.photo.sel.sub),
            Tool::Subdivide if self.detail_sel.enabled => Some(self.detail_sel.sub),
            _ => None,
        }
    }
    pub fn apply_photo(&mut self) -> Result<()> {
        let r = self.last_rect;
        let img = self.photo.image.as_ref().context("Load an image first")?;
        let projection = Arc::new(Projection {
            width: img.w,
            height: img.h,
            image: img.bytes.clone(),
            matrix: self.photo.matrix(r) * self.cam.matrix(r),
        });
        if let Some(m) = self.mesh.as_mut().and_then(Arc::get_mut) {
            self.history.project_with_mode(
                m,
                projection,
                self.cam.eye(),
                if self.photo.sel.enabled { 2 } else { 0 },
                if self.photo.xray {
                    ProjectionMode::XRay
                } else {
                    ProjectionMode::FrontFacing
                },
            )?;
            self.tool = Tool::Brush;
            if !matches!(self.config.mode, Mode::Kcmy | Mode::Wcmy) {
                self.config.mode = Mode::Wkcmy
            }
            self.update_counts();
            self.invalidate();
        }
        Ok(())
    }
    fn dab(&mut self, id: usize, p: Vec3, first: bool) -> Result<()> {
        let sub = self.sub();
        if !first
            && (matches!(self.tool, Tool::Orient | Tool::Fill)
                || matches!(sub, Some(Sub::Fill | Sub::Points)))
        {
            return Ok(());
        }
        if self.tool == Tool::Orient {
            self.change_geometry(1., Some(id))?;
            return Ok(());
        }
        let Some(m) = self.mesh.as_mut().and_then(Arc::get_mut) else {
            return Ok(());
        };
        if self.tool == Tool::Picker {
            if first {
                self.colour = if self.process_colours {
                    m.faces[id].print
                } else {
                    m.texture_sample(id, p.as_dvec3())
                        .unwrap_or(m.faces[id].rgb)
                };
            }
            return Ok(());
        }
        if self.tool == Tool::Scale {
            return Ok(());
        }
        if matches!(self.tool, Tool::Photo | Tool::Gradient | Tool::Subdivide) && sub.is_none() {
            return Ok(());
        }
        if sub == Some(Sub::Points) {
            if self.grad.points.len() == 2 {
                self.grad.points.clear()
            }
            self.grad.points.push(p);
            return Ok(());
        }
        let how = if self.tool == Tool::Sphere {
            Brush::Sphere(p, self.radius)
        } else if self.tool == Tool::Fill || sub == Some(Sub::Fill) {
            if self.angle {
                Brush::Angle(self.degrees)
            } else {
                Brush::Connected
            }
        } else {
            Brush::Surface(p, self.radius)
        };
        for i in m.query(id, how) {
            let mut f = m.faces[i];
            match self.tool {
                Tool::Gradient => {
                    if f.selected & 1 == 0 {
                        self.grad.sel.count += 1
                    }
                    f.selected |= 1;
                }
                Tool::Photo => {
                    if f.selected & 2 == 0 {
                        self.photo.sel.count += 1
                    }
                    f.selected |= 2;
                }
                Tool::Subdivide => {
                    if f.selected & DETAIL_SELECTION == 0 {
                        self.detail_sel.count += 1;
                    }
                    f.selected |= DETAIL_SELECTION;
                }
                _ => f = f.paint(self.colour),
            }
            self.history.edit(m, i, f)?;
        }
        Ok(())
    }
    fn toolbar(&mut self, ui: &mut Ui, enabled: bool) -> Result<()> {
        let mut undo = false;
        let mut redo = false;
        self.show_imported = false;
        ui.add_enabled_ui(enabled && self.mesh.is_some(), |ui| {
            ui.horizontal_wrapped(|ui| {
                undo = ui
                    .add_enabled(self.history.can_undo(), egui::Button::new("Undo"))
                    .clicked();
                redo = ui
                    .add_enabled(self.history.can_redo(), egui::Button::new("Redo"))
                    .clicked();
                ui.separator();
                if ui.button("Reset").clicked()
                    && let Some(m) = &self.mesh
                {
                    self.cam.reset(m)
                }
                ui.toggle_value(&mut self.wire, "Wireframe");
                ui.toggle_value(&mut self.grid, "Grid");
                ui.toggle_value(&mut self.process_colours, "Pre-process colours")
                    .on_hover_text("Preview the print colour of each face. Active textures and photos can be sampled more finely during export.");
                if self.mesh.as_ref().is_some_and(|m| m.imported.is_some()) {
                    let hold = ui.button("Hold for imported colours")
                        .on_hover_text("Press and hold to see the original texture or face colours.");
                    self.show_imported = hold.is_pointer_button_down_on();
                    #[cfg(feature = "smoke")]
                    {
                        self.smoke_imported_button = hold.rect;
                    }
                }
                ui.menu_button("Views", |ui| {
                    for (i, name) in ["Front", "Back", "Left", "Right", "Top", "Bottom"]
                        .iter()
                        .enumerate()
                    {
                        if ui.button(format!("{name}    {}", i + 1)).clicked() {
                            self.cam.preset(i);
                            ui.close_menu();
                        }
                    }
                });
                ui.menu_button("Navigation", |ui| {
                    let old = self.blender_navigation;
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.blender_navigation, true, "Blender");
                        ui.selectable_value(&mut self.blender_navigation, false, "Primed3D");
                    });
                    if old != self.blender_navigation {
                        self.cam.switch_navigation(self.blender_navigation);
                    }
                    if self.blender_navigation {
                        ui.label("Middle drag to orbit\nShift + middle drag to pan\nCtrl + middle drag to zoom");
                    } else {
                        ui.label("Right drag to orbit\nMiddle drag to pan");
                    }
                    #[cfg(windows)]
                    {
                        ui.separator();
                        self.space_mouse.settings(ui, &mut self.cam, self.blender_navigation);
                    }
                });
                if self.output.is_some() && ui.button("Filament slots").clicked() {
                    self.slots.open();
                }
                if self.output.is_some()
                    && ui
                        .button(
                            RichText::new("Save .3mf")
                                .color(if self.light {
                                    Color32::from_rgb(22, 122, 62)
                                } else {
                                    Color32::from_rgb(46, 204, 113)
                                })
                                .strong(),
                        )
                        .clicked()
                {
                    self.save_file(ui.ctx())
                }
                if self.stale && ui.button("Re-process").clicked() {
                    self.process(ui.ctx())
                }
            })
        });
        if undo || redo {
            self.history(redo)?
        }
        Ok(())
    }
    fn guides(&self, painter: &egui::Painter, r: Rect) {
        let Some(m) = &self.mesh else { return };
        let (lo, hi) = m.bounds();
        let line = |a, b, color| {
            if let (Some(p), Some(q)) = (self.cam.position(r, a), self.cam.position(r, b)) {
                painter.line_segment([p, q], Stroke::new(1.0_f32, color));
            }
        };
        if self.grid {
            let mid = m.middle();
            let c = Vec3::new(mid.x, mid.y, lo.z);
            let d = self.cam.span * 0.75;
            for i in -12..=12 {
                let color =
                    Color32::from_rgba_unmultiplied(138, 148, 180, if i == 0 { 96 } else { 38 });
                let shift = i as f32 * d / 12.;
                for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::X)] {
                    let p = c + v * shift;
                    line(p - u * d, p + u * d, color);
                }
            }
        }
        if self.tool == Tool::Scale {
            for mask in 0..8 {
                let p = Vec3::select(
                    glam::BVec3::new(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0),
                    hi,
                    lo,
                );
                for k in 0..3 {
                    if mask & (1 << k) == 0 {
                        let mut q = p;
                        q[k] = hi[k];
                        line(p, q, CYAN)
                    }
                }
            }
        }
    }
    pub fn canvas(&mut self, ui: &mut Ui, enabled: bool) -> Result<()> {
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.add_space(9.);
            self.toolbar(ui, enabled)
        })
        .inner?;
        let r = ui.available_rect_before_wrap();
        self.last_rect = r;
        #[cfg(windows)]
        self.space_mouse.update(
            ui.ctx(),
            &mut self.cam,
            self.mesh.as_deref().filter(|_| enabled),
            r,
            self.blender_navigation,
        );
        if r.width() < 1. || r.height() < 1. {
            return Ok(());
        }
        let painter = ui.painter_at(r);
        let response = ui.allocate_rect(r, Sense::click_and_drag());
        let Some(m) = &self.mesh else {
            let c = r.center();
            for (i, col) in [CYAN, PINK, YELLOW].into_iter().enumerate() {
                let pos = c + Vec2::new((i as f32 - 1.) * 19., -56.);
                painter.circle_filled(pos, 6., col);
            }
            let tx = ui.visuals().text_color();
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "Drop an STL, OBJ or 3MF to start",
                FontId::proportional(24.),
                tx,
            );
            painter.text(
                c + Vec2::new(0., 33.),
                Align2::CENTER_CENTER,
                "Open a model from the left panel or drag it here.",
                FontId::proportional(14.),
                Color32::from_rgb(136, 146, 170),
            );
            return Ok(());
        };
        let (pointer, delta, mods, left, pressed) = ui.input(|i| {
            let p = &i.pointer;
            (
                p.hover_pos(),
                p.delta(),
                i.modifiers,
                p.primary_down(),
                p.primary_pressed(),
            )
        });
        let over = enabled && response.contains_pointer();
        let navigating =
            over && ui.input(|i| self.cam.mouse_navigation(i, r, self.blender_navigation));
        #[cfg(windows)]
        let orbiting = self.blender_navigation && self.space_mouse.moving();
        #[cfg(not(windows))]
        let orbiting = false;
        let hit = if over && !navigating && (!orbiting || left) {
            pointer.and_then(|p| m.pick(self.cam.eye(), self.cam.ray(r, p)))
        } else {
            None
        };
        let key = if self.tool == Tool::Orient {
            hit.map(|(i, _)| (i, 0))
        } else if self.angle && (self.tool == Tool::Fill || self.sub() == Some(Sub::Fill)) && !left
        {
            hit.map(|(i, _)| (i, self.degrees.to_bits()))
        } else {
            None
        };
        if self.hover_key != key {
            self.hover_key = key;
            let highlight = if self.tool == Tool::Orient {
                hit.map(|(i, _)| i).into_iter().collect()
            } else if self.angle
                && (self.tool == Tool::Fill || self.sub() == Some(Sub::Fill))
                && !left
            {
                hit.map(|(i, _)| m.query(i, Brush::Angle(self.degrees)))
                    .unwrap_or_default()
            } else {
                vec![]
            };
            self.view.hover(highlight, &mut self.history.dirty);
        }
        self.guides(&painter, r);
        // Keep the image between the background guides and viewport overlays.
        // Resolve it after applying edits so a stroke renders in this frame.
        let image = painter.add(egui::Shape::Noop);
        #[cfg(windows)]
        if orbiting
            && let Some(pivot) = self.cam.orbit_center
            && let Some(p) = self.cam.position(r, pivot)
        {
            painter.circle_stroke(p, 5., Stroke::new(2_f32, Color32::BLACK));
            painter.circle_stroke(p, 5., Stroke::new(1_f32, CYAN));
        }
        if self.tool == Tool::Gradient {
            if self.grad.sel.enabled {
                for (i, &p) in self.grad.points.iter().enumerate() {
                    if let Some(pos) = self.cam.position(r, p) {
                        painter.circle_filled(pos, 6., if i == 0 { CYAN } else { PINK });
                    }
                }
            } else {
                let d = self.grad.dir() * self.cam.span * 0.6;
                let c = m.middle();
                if let (Some(a), Some(b)) =
                    (self.cam.position(r, c - d), self.cam.position(r, c + d))
                {
                    painter.arrow(a, b - a, Stroke::new(2.0_f32, CYAN));
                    painter.circle_filled(a + (b - a) * self.grad.pivot, 5., PINK);
                }
            }
        }
        let overlay = self.tool == Tool::Photo && self.photo.overlay(ui, r, enabled && !navigating);
        let controls = if self.blender_navigation {
            "Middle drag to orbit    ·    Shift + middle drag to pan"
        } else {
            "Right drag to orbit    ·    Middle drag to pan"
        };
        painter.text(
            r.left_bottom() + Vec2::new(15., -12.),
            Align2::LEFT_BOTTOM,
            format!("{:?}    ·    {controls}    ·    Scroll to zoom", self.tool),
            FontId::proportional(12.),
            if self.light {
                Color32::from_rgb(74, 80, 104)
            } else {
                Color32::from_rgb(135, 143, 166)
            },
        );
        if let (Some((i, p)), Some(cursor)) = (hit, pointer) {
            if matches!(self.tool, Tool::Brush | Tool::Sphere) || self.sub() == Some(Sub::Brush) {
                let rad =
                    self.radius * r.height() / (2. * self.cam.eye().distance(p) * (PI / 8.).tan());
                painter.circle_stroke(cursor, rad.max(3.), Stroke::new(1.5_f32, CYAN));
            }
            let move_photo = self.tool == Tool::Photo && (!self.photo.sel.enabled || mods.command);
            if left
                && !overlay
                && !move_photo
                && (pressed || self.dragging)
                && (pressed || delta != Vec2::ZERO)
            {
                self.dab(i, p, pressed)?;
                self.dragging = true;
                ui.ctx().request_repaint();
            }
        }
        if self.dragging && !left {
            self.commit();
            ui.ctx().request_repaint()
        }
        let sel = match (self.tool, self.sub()) {
            (Tool::Subdivide, Some(_)) if self.detail_sel.count > 0 => DETAIL_SELECTION,
            (Tool::Photo, Some(_)) if self.photo.sel.count > 0 => 2,
            (Tool::Gradient, Some(_)) if self.grad.sel.count > 0 => 1,
            _ => 0,
        };
        self.view.colour_view = if self.show_imported {
            render::ColourView::Imported
        } else if self.process_colours {
            render::ColourView::PreProcess
        } else {
            render::ColourView::Working
        };
        let texture = self.view.show(
            &painter,
            self.mesh.as_deref().unwrap(),
            &mut self.history.dirty,
            self.cam.matrix(r),
            self.wire,
            sel,
        );
        painter.set(
            image,
            egui::Shape::image(
                texture,
                painter.clip_rect(),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                Color32::WHITE,
            ),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blender_middle_drag_orbits_pans_and_zooms() {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
        let drag = |mods, blender| {
            let mut camera = Camera::default();
            let mut input = egui::InputState::default();
            let start = r.center();
            for events in [
                vec![
                    egui::Event::PointerMoved(start),
                    egui::Event::PointerButton {
                        pos: start,
                        button: PointerButton::Middle,
                        pressed: true,
                        modifiers: mods,
                    },
                ],
                vec![egui::Event::PointerMoved(start + Vec2::new(50., -30.))],
            ] {
                let raw = egui::RawInput {
                    events,
                    modifiers: mods,
                    ..Default::default()
                };
                input = input.begin_pass(raw, false, 1., &Default::default());
                assert!(camera.mouse_navigation(&input, r, blender));
            }
            camera
        };
        let orbit = drag(egui::Modifiers::NONE, true);
        assert!((orbit.yaw - 25_f32.to_radians()).abs() < 1e-5);
        assert!((orbit.pitch - 72_f32.to_radians()).abs() < 1e-5);
        assert_eq!(orbit.focus, Vec3::ZERO);
        let pan = drag(egui::Modifiers::SHIFT, true);
        let target = r.center() + Vec2::new(50., -30.);
        assert!(pan.position(r, Vec3::ZERO).unwrap().distance(target) < 0.001);
        let zoom = drag(egui::Modifiers::CTRL, true);
        assert!(zoom.distance < Camera::default().distance);
        assert_eq!(zoom.focus, Vec3::ZERO);
        let classic = drag(egui::Modifiers::NONE, false);
        assert_ne!(classic.focus, Vec3::ZERO);
        assert_eq!(classic.yaw, Camera::default().yaw);
    }

    #[test]
    fn turntable_crosses_both_poles_without_flipping_the_image() {
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
        for pole in [0., PI] {
            let mut cam = Camera {
                pitch: pole - 0.01,
                ..Default::default()
            };
            let right = cam.screen_axes().0;
            for _ in 0..2 {
                cam.turntable(Vec2::new(0., 0.01), cam.focus);
                assert!(cam.matrix(r).is_finite());
                assert!(cam.screen_axes().0.dot(right) > 0.99999);
                assert!(cam.ray(r, r.center()).dot(-cam.back()) > 0.99999);
            }
            let eye = cam.eye();
            cam.switch_navigation(false);
            assert!(cam.eye().distance(eye) < 0.001);
        }
    }

    #[cfg(windows)]
    #[test]
    fn automatic_depth_preserves_eye_and_zoom_reverses_around_the_same_pivot() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
        let mesh = Mesh::new(
            vec![[
                Vec3::new(-50., 10., -50.),
                Vec3::new(50., 10., -50.),
                Vec3::new(0., 10., 50.),
            ]],
            vec![Face::new(None)],
        )
        .unwrap();
        let mut cam = Camera::default();
        cam.reset(&mesh);
        cam.preset(0);
        assert_eq!(cam.automatic_center(&mesh, rect), Some(mesh.middle()));
        cam.focus = Vec3::ZERO;
        cam.distance = 15.;
        let eye = cam.eye();
        cam.begin_object_motion(&mesh, rect);
        assert!(cam.eye().distance(eye) < 0.0001);
        assert!((cam.distance - 5.).abs() < 0.0001);
        let pivot = cam.orbit_center.unwrap();
        for direction in [-1., 1.] {
            for _ in 0..50 {
                cam.object_motion(rect, Vec2::ZERO, direction * 0.04, Vec2::ZERO);
                assert!(cam.eye().y > 10.);
                assert_eq!(cam.orbit_center, Some(pivot));
            }
        }
        assert!(cam.eye().distance(eye) < 0.0001);
        cam.object_motion(rect, Vec2::splat(20.), 0., Vec2::ZERO);
        let before = cam.position(rect, pivot).unwrap();
        cam.object_motion(rect, Vec2::ZERO, 0., Vec2::new(0.3, -0.2));
        assert!(cam.position(rect, pivot).unwrap().distance(before) < 0.001);
    }

    #[test]
    fn rays_match_viewport_points_in_all_six_views() {
        let r = Rect::from_min_size(Pos2::new(237., 91.), Vec2::new(920., 620.));
        let mut cam = Camera::default();
        for n in 0..6 {
            cam.preset(n);
            let p = Vec3::new(-7., 12., 8.);
            let xy = cam.position(r, p).unwrap();
            assert!(cam.ray(r, xy).dot((p - cam.eye()).normalize()) > 0.99999);
        }
    }

    #[test]
    fn space_mouse_pans_zooms_and_orbits_the_model() {
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 600.));
        let mut cam = Camera::default();
        let at = cam.position(rect, Vec3::ZERO).unwrap();
        let eye = cam.eye();
        let distance = cam.distance;
        cam.navigate(Vec2::new(0.1, 0.1), -0.1, Vec2::new(0.1, -0.1), 0.3);
        let moved = cam.position(rect, Vec3::ZERO).unwrap();
        assert!(moved.x > at.x && moved.y < at.y);
        assert!(cam.distance < distance && cam.eye() != eye);
        assert_eq!(cam.roll, 0.3);
        assert!(cam.ray(rect, moved).dot(-cam.eye().normalize()) > 0.99999);
        cam.preset(0);
        assert_eq!(cam.roll, 0.);
    }
}
