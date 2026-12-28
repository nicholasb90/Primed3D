use super::*;
use egui::{Align2, FontId, PointerButton, Sense, Stroke};
use std::f32::consts::{FRAC_PI_2 as HALF, PI};
pub struct Camera {
    pub focus: Vec3,
    yaw: f32,
    pitch: f32,
    roll: f32,
    distance: f32,
    span: f32,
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
    pub(super) fn eye(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        let (a, b) = self.pitch.sin_cos();
        self.focus + Vec3::new(c * a, s * a, b) * self.distance
    }
    fn matrix(&self, r: Rect) -> Mat4 {
        let up = if self.roll == 0. {
            Vec3::Z
        } else {
            self.screen_axes().1
        };
        let v = Mat4::look_at_rh(self.eye(), self.focus, up);
        Mat4::perspective_rh(
            PI / 4.,
            r.aspect_ratio(),
            self.distance * 0.001,
            self.distance + self.span * 8.,
        ) * v
    }
    fn screen_axes(&self) -> (Vec3, Vec3) {
        let forward = (self.focus - self.eye()).normalize_or_zero();
        let right = forward.cross(Vec3::Z).normalize_or_zero();
        let up = right.cross(forward);
        let (sin, cos) = self.roll.sin_cos();
        (right * cos + up * sin, up * cos - right * sin)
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
    pub fn position(&self, r: Rect, p: Vec3) -> Option<Pos2> {
        let v = self.matrix(r) * p.extend(1.);
        if v.w <= 0. {
            return None;
        }
        Some(r.center() + Vec2::new(v.x * r.width(), -v.y * r.height()) * (0.5 / v.w))
    }
    pub(super) fn ray(&self, r: Rect, p: Pos2) -> Vec3 {
        let u = (p - r.center()) / r.size() * 2.;
        let a = self
            .matrix(r)
            .inverse()
            .project_point3(Vec3::new(u.x, -u.y, 0.5));
        (a - self.eye()).normalize_or_zero()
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
                #[cfg(windows)]
                self.space_mouse.toolbar(ui, &mut self.cam);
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
        let (pointer, delta, mods, left, right, middle, pressed, scroll) = ui.input(|i| {
            let p = &i.pointer;
            (
                p.hover_pos(),
                p.delta(),
                i.modifiers,
                p.primary_down(),
                p.secondary_down(),
                p.middle_down(),
                p.primary_pressed(),
                i.smooth_scroll_delta.y,
            )
        });
        let over = enabled && response.contains_pointer();
        let orbit = right || left && mods.alt;
        let pan = middle || left && mods.shift;
        if over {
            if orbit {
                self.cam.yaw -= delta.x * 0.005;
                self.cam.pitch = (self.cam.pitch - delta.y * 0.005).clamp(0.001, PI - 0.001);
            }
            if pan {
                let (side, up) = self.cam.screen_axes();
                self.cam.focus += (side * (-delta.x) + up * delta.y) * self.cam.distance * 0.001;
            }
            self.cam.zoom(-scroll * 0.002);
        }
        let hit = if over && !orbit && !pan {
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
        let overlay = self.tool == Tool::Photo && self.photo.overlay(ui, r, enabled);
        painter.text(r.left_bottom()+Vec2::new(15.,-12.),Align2::LEFT_BOTTOM,format!("{:?}    ·    Right drag to orbit    ·    Shift + drag to pan    ·    Scroll to zoom",self.tool),FontId::proportional(12.),if self.light{Color32::from_rgb(74,80,104)}else{Color32::from_rgb(135,143,166)});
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
