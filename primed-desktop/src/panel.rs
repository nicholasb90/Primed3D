use super::*;
use egui::{Align, Button, Frame, Layout, Margin, Slider};

fn title(ui: &mut Ui, name: &str) {
    ui.add_space(3.);
    ui.label(RichText::new(name.to_uppercase()).size(12.).strong().color(
        if ui.visuals().dark_mode {
            Color32::from_rgb(156, 164, 188)
        } else {
            Color32::from_gray(80)
        },
    ));
}
fn action(ui: &mut Ui, s: &str) -> bool {
    ui.add_sized(
        [ui.available_width(), 33.],
        Button::new(RichText::new(s).strong().color(Color32::WHITE)).fill(ACCENT),
    )
    .clicked()
}
fn colour(ui: &mut Ui, id: &str, c: &mut Rgb) -> bool {
    let old = *c;
    ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            ui.label(id);
            ui.color_edit_button_srgb(c);
            let field = ui.id().with("hex");
            let mut hex = if ui.memory(|m| m.has_focus(field)) {
                ui.data(|d| d.get_temp::<String>(field)).unwrap_or_default()
            } else {
                format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
            };
            let response = ui.add(
                egui::TextEdit::singleline(&mut hex)
                    .id(field)
                    .desired_width(75.)
                    .char_limit(7)
                    .font(egui::TextStyle::Monospace),
            );
            if response.changed() {
                let text = hex.trim_start_matches('#');
                if text.len() == 6
                    && let Ok(v) = u32::from_str_radix(text, 16)
                {
                    *c = [(v >> 16) as u8, (v >> 8) as u8, v as u8];
                }
            }
            ui.data_mut(|d| d.insert_temp(field, hex));
        })
    });
    *c != old
}
fn selection(ui: &mut Ui, s: &mut Select, points: bool) -> bool {
    title(ui, "Apply to");
    ui.horizontal(|ui| {
        ui.selectable_value(&mut s.enabled, false, "Whole model");
        ui.selectable_value(&mut s.enabled, true, "Selection");
    });
    if !s.enabled {
        return false;
    }
    ui.horizontal(|ui| {
        ui.selectable_value(&mut s.sub, Sub::Brush, "Brush");
        ui.selectable_value(&mut s.sub, Sub::Fill, "Fill");
        if points {
            ui.selectable_value(&mut s.sub, Sub::Points, "Points");
        }
    });
    ui.horizontal(|ui| {
        ui.label(format!("{} faces selected", s.count));
        ui.button("Clear").clicked()
    })
    .inner
}
impl App {
    pub fn header(&mut self, ctx: &egui::Context, disabled: bool) {
        egui::TopBottomPanel::top("header")
            .frame(
                Frame::NONE
                    .fill(Color32::from_rgb(26, 29, 39))
                    .inner_margin(Margin::symmetric(14, 5)),
            )
            .show(ctx, |ui| {
                if disabled {
                    ui.disable();
                }
                ui.visuals_mut().override_text_color = Some(Color32::from_rgb(215, 218, 231));
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::from_rgb(43, 48, 63);
                ui.visuals_mut().hyperlink_color = Color32::from_rgb(182, 189, 211);
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), Vec2::new(55., 46.)));
                    ui.add_space(12.);
                    ui.hyperlink_to(
                        RichText::new("A 3D Revolution Tool")
                            .size(12.)
                            .color(YELLOW),
                        YT,
                    );
                    ui.spacing_mut().item_spacing.x = 12.;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(if self.light {
                                "Dark mode"
                            } else {
                                "Light mode"
                            })
                            .clicked()
                        {
                            self.light = !self.light;
                            self.style(ctx)
                        }
                        if ui.button("Help").clicked() {
                            self.help = true
                        }
                        if ui
                            .button("Share")
                            .on_hover_text("Copy the Primed3D link")
                            .clicked()
                        {
                            ctx.copy_text(SITE.to_owned());
                            self.message = "Primed3D link copied.".into();
                        }
                        if ui.available_width() > 220. {
                            ui.hyperlink_to(
                                "Instagram",
                                "https://www.instagram.com/the3drevolution/",
                            );
                            ui.hyperlink_to("X", "https://x.com/The3DRev");
                            ui.hyperlink_to("Facebook", "https://www.facebook.com/the3drev");
                            ui.hyperlink_to("YouTube", YT);
                        }
                    });
                });
            });
    }
    fn clear_selection(&mut self, mask: u8) -> Result<()> {
        if let Some(m) = self.mesh.as_mut().and_then(Arc::get_mut) {
            for i in 0..m.faces.len() {
                let mut f = m.faces[i];
                f.selected &= !mask;
                self.history.edit(m, i, f)?
            }
            self.history.commit();
            self.update_counts();
        }
        if mask == 1 {
            self.grad.points.clear()
        }
        Ok(())
    }
    fn detail_tools(&mut self, ui: &mut Ui) -> Result<()> {
        let ctx = ui.ctx().clone();
        egui::CollapsingHeader::new("Increase Resolution")
            .show(ui, |ui| -> Result<()> {
                let old_selection = self.detail_sel.enabled;
                let clear = ui
                    .push_id("subdivision-selection", |ui| {
                        selection(ui, &mut self.detail_sel, false)
                    })
                    .inner;
                if clear {
                    self.clear_selection(DETAIL_SELECTION)?;
                }
                if self.detail_sel.enabled {
                    if !old_selection
                        || ui
                            .selectable_label(self.tool == Tool::Subdivide, "Select faces")
                            .clicked()
                    {
                        self.tool = Tool::Subdivide;
                    }
                    ui.small("Use Brush or Fill on the model to select the area.");
                } else if self.tool == Tool::Subdivide {
                    self.tool = Tool::Brush;
                }
                let levels = [
                    "Light (4×)",
                    "Medium (16×)",
                    "Aggressive (64×)",
                    "Extreme (256×)",
                ];
                egui::ComboBox::from_id_salt("subdivision-level")
                    .selected_text(levels[self.detail_level as usize - 1])
                    .show_ui(ui, |ui| {
                        for (index, level) in levels.into_iter().enumerate() {
                            ui.selectable_value(&mut self.detail_level, index as u8 + 1, level);
                        }
                    });
                if ui
                    .add_enabled(
                        !self.detail_sel.enabled || self.detail_sel.count > 0,
                        Button::new("Apply subdivision"),
                    )
                    .clicked()
                {
                    self.prepare_subdivision(&ctx);
                }
                Ok(())
            })
            .body_returned
            .transpose()?;
        egui::CollapsingHeader::new("Simplify Colours").show(ui, |ui| {
            ui.small("Merge similar face colours before export. Use Undo to restore the previous colours.");
            egui::ComboBox::from_id_salt("simplify-colours")
                .selected_text(format!("{} colours", self.simplify_count))
                .show_ui(ui, |ui| {
                    for limit in [4, 5, 8, 16, 32, 64, 128] {
                        ui.selectable_value(&mut self.simplify_count, limit, format!("{limit} colours"));
                    }
                });
            if ui.button("Apply simplification").clicked() {
                self.simplify(&ctx);
            }
        });
        Ok(())
    }
    pub fn tools(&mut self, ui: &mut Ui) -> Result<()> {
        let ctx = ui.ctx().clone();
        ui.set_max_width(272.);
        title(ui, "Model");
        let label = if let Some(m) = &self.mesh {
            format!(
                "{}\n{} triangles   ·   Open model",
                self.name,
                m.faces.len()
            )
        } else {
            "Drop STL, OBJ or 3MF here\nor click to browse".to_string()
        };
        if ui
            .add_sized(
                [ui.available_width(), 51.],
                Button::new(label).stroke(egui::Stroke::new(1.0_f32, ACCENT)),
            )
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("STL, OBJ or 3MF", &["stl", "obj", "3mf"])
                .pick_file()
        {
            self.load(&ctx, path, vec![])
        }
        if let Some(m) = &self.mesh {
            let size = m.size();
            ui.small(format!("{:.2} × {:.2} × {:.2} mm", size.x, size.y, size.z));
            ui.columns(2, |cols| {
                for (ui, t) in cols.iter_mut().zip([Tool::Orient, Tool::Scale]) {
                    if ui
                        .add_sized(
                            [ui.available_width(), 28.],
                            Button::new(format!("{t:?}")).selected(self.tool == t),
                        )
                        .clicked()
                    {
                        self.tool = t;
                        self.scale = 100.;
                    }
                }
            });
            if self.tool == Tool::Orient {
                ui.label("Click the face to place on the build plate.");
            }
            if self.tool == Tool::Scale {
                let mut factor = 1.;
                ui.horizontal(|ui| {
                    for (axis, d) in ["X", "Y", "Z"].into_iter().zip(size.to_array()) {
                        let mut value = d;
                        ui.label(axis);
                        let r = ui.add(egui::DragValue::new(&mut value).speed(0.1).max_decimals(2));
                        if r.changed() && d > 0. && value > 0. {
                            factor = value / d
                        }
                    }
                });
                let mut pct = self.scale;
                if ui
                    .add(
                        Slider::new(&mut pct, 1.0..=500.)
                            .text("Scale %")
                            .clamping(egui::SliderClamping::Never),
                    )
                    .changed()
                {
                    factor = pct / self.scale
                }
                if factor != 1. {
                    self.change_geometry(factor, None)?;
                }
            }
        }
        ui.separator();
        title(ui, "Base colour");
        let changed = colour(ui, "Base", &mut self.base);
        let reset = ui.button("Reset all to base").clicked();
        if (changed || reset)
            && let Some(m) = self.mesh.as_mut().and_then(Arc::get_mut)
        {
            for i in 0..m.faces.len() {
                let old = m.faces[i];
                if reset || !old.painted {
                    let mut f = Face::new(None).paint(self.base);
                    f.painted = false;
                    f.selected = old.selected;
                    self.history.edit(m, i, f)?;
                }
            }
            self.commit();
        }
        ui.separator();
        if self.mesh.is_some() {
            self.detail_tools(ui)?;
            ui.separator();
        }
        title(ui, "Paint tools");
        for row in [
            [Tool::Brush, Tool::Sphere, Tool::Fill],
            [Tool::Picker, Tool::Gradient, Tool::Photo],
        ] {
            ui.columns(3, |cols| {
                for (col, t) in cols.iter_mut().zip(row) {
                    if col
                        .add_sized(
                            [col.available_width(), 32.],
                            Button::new(format!("{t:?}")).selected(self.tool == t),
                        )
                        .clicked()
                    {
                        self.tool = t
                    }
                }
            });
        }
        if self.tool == Tool::Gradient {
            title(ui, "Gradient colours");
            colour(ui, "From", &mut self.grad.ends[0]);
            colour(ui, "To", &mut self.grad.ends[1]);
            ui.add(Slider::new(&mut self.grad.steps, 2..=256).text("Steps"));
            if selection(ui, &mut self.grad.sel, true) {
                self.clear_selection(1)?
            }
            if self.grad.sel.enabled {
                ui.label(match self.grad.points.len() {
                    0 => "Use Points to set a start point.",
                    1 => "Click the end point.",
                    _ => "Both points set.",
                });
            } else {
                ui.add(
                    Slider::new(&mut self.grad.yaw, -180.0..=180.)
                        .text("Rotation")
                        .suffix("°"),
                );
                ui.add(
                    Slider::new(&mut self.grad.pitch, -90.0..=90.)
                        .text("Pitch")
                        .suffix("°"),
                );
                if ui.button("Reset direction").clicked() {
                    self.grad.yaw = 0.;
                    self.grad.pitch = 0.;
                    self.grad.pivot = 0.5
                }
            }
            let mut pct = self.grad.pivot * 100.;
            if ui
                .add(Slider::new(&mut pct, 0.0..=100.).suffix("%").text("Centre"))
                .changed()
            {
                self.grad.pivot = pct / 100.
            }
            if action(ui, "Apply gradient")
                && let Some(m) = self.mesh.as_mut().and_then(Arc::get_mut)
            {
                let g = &self.grad;
                let dir = if g.sel.enabled {
                    anyhow::ensure!(g.points.len() == 2, "Choose start and end points");
                    g.points[1] - g.points[0]
                } else {
                    g.dir()
                };
                self.history
                    .gradient(m, dir, g.ends, g.steps, g.pivot, g.sel.enabled as u8)?;
                self.grad.points.clear();
                self.update_counts();
                self.invalidate();
            }
        }
        if self.tool == Tool::Photo {
            title(ui, "Photo projection");
            if ui.button("Load JPG, PNG or WebP").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Images", &["jpg", "jpeg", "png", "webp"])
                    .pick_file()
            {
                self.start(&ctx, "Reading photo", move |_| {
                    let img = image::open(path)?.into_rgba8();
                    Ok(Done::Image(
                        img.width() as usize,
                        img.height() as usize,
                        img.into_raw().into(),
                    ))
                });
            }
            if self.photo.image.is_some() {
                let p = &mut self.photo;
                let mut opacity = p.opacity * 100.;
                if ui
                    .add(
                        Slider::new(&mut opacity, 10.0..=100.)
                            .text("Opacity")
                            .suffix("%"),
                    )
                    .changed()
                {
                    p.opacity = opacity / 100.
                }
                ui.add(
                    Slider::new(&mut p.scale, 10.0..=500.)
                        .text("Scale")
                        .suffix("%"),
                );
                ui.add(
                    Slider::new(&mut p.angle, -180.0..=180.)
                        .text("Rotate")
                        .suffix("°"),
                );
                if ui.button("Reset position").clicked() {
                    p.reset()
                }
                ui.checkbox(&mut p.xray, "X-ray projection")
                    .on_hover_text("Project through the model onto hidden and back-facing surfaces. Selection and transparency still apply.");
                if selection(ui, &mut p.sel, false) {
                    self.clear_selection(2)?
                }
                ui.small(
                    "Drag to position. In selection mode hold Ctrl or Command to move the image.",
                );
                if action(ui, "Apply photo") {
                    self.apply_photo()?;
                }
            }
        }
        let sub = self.sub();
        if matches!(self.tool, Tool::Brush | Tool::Sphere) || sub == Some(Sub::Brush) {
            ui.add(
                Slider::new(&mut self.radius, 0.5..=50.)
                    .step_by(0.5)
                    .text("Radius")
                    .suffix(" mm"),
            );
        }
        if self.tool == Tool::Fill || sub == Some(Sub::Fill) {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.angle, false, "Connected");
                ui.selectable_value(&mut self.angle, true, "Angle limit");
            });
            if self.angle {
                ui.add(
                    Slider::new(&mut self.degrees, 1.0..=180.)
                        .text("Max angle")
                        .suffix("°"),
                );
            }
        }
        if !matches!(self.tool, Tool::Gradient | Tool::Photo) {
            title(ui, "Paint colour");
            spectrum(ui, &mut self.colour);
            colour(ui, "Paint", &mut self.colour);
            ui.horizontal(|ui| {
                for c in [
                    [0, 255, 255],
                    [255, 0, 255],
                    [255, 255, 0],
                    [255, 255, 255],
                    [0, 0, 0],
                    [255, 0, 0],
                    [0, 255, 0],
                    [0, 0, 255],
                ] {
                    if ui
                        .add_sized(
                            [25., 22.],
                            Button::new("").fill(Color32::from_rgb(c[0], c[1], c[2])),
                        )
                        .clicked()
                    {
                        self.colour = c
                    }
                }
            });
        }
        ui.separator();
        title(ui, "Process & export");
        let names = [
            "CMY  ·  3 filaments",
            "WCMY  ·  4 filaments",
            "KCMY  ·  4 filaments",
            "WKCMY  ·  5 filaments",
            "2 Filaments  ·  Dual nozzle",
            "Solid Colours  ·  No dithering",
        ];
        egui::ComboBox::from_id_salt("mode")
            .width(ui.available_width())
            .selected_text(names[self.config.mode as usize])
            .show_ui(ui, |ui| {
                for (m, label) in Mode::ALL.into_iter().zip(names) {
                    ui.selectable_value(&mut self.config.mode, m, label);
                }
            });
        match self.config.mode {
            Mode::Dual => {
                colour(ui, "Filament A", &mut self.config.dual[0]);
                colour(ui, "Filament B", &mut self.config.dual[1]);
            }
            Mode::Solid => {
                let label = |n| {
                    if n == 0 {
                        "Full Spectrum".into()
                    } else {
                        format!("{n} colours")
                    }
                };
                egui::ComboBox::from_label("Palette size")
                    .selected_text(label(self.config.palette))
                    .show_ui(ui, |ui| {
                        for n in [4, 5, 8, 12, 16, 20, 24, 0] {
                            ui.selectable_value(&mut self.config.palette, n, label(n));
                        }
                    });
            }
            _ => {
                if ui.button("Filament colours").clicked() {
                    self.filaments = true
                }
            }
        }
        if ui
            .add_enabled_ui(self.mesh.is_some(), |ui| {
                action(ui, if self.stale { "Re-process" } else { "Process" })
            })
            .inner
        {
            self.process(&ctx)
        }
        if let Some(out) = &self.output {
            ui.small(format!(
                "{} vertices  ·  {} triangles",
                out.vertices, out.triangles
            ));
            if self.config.mode != Mode::Solid {
                ui.small(format!("{} layers", out.layers));
                let slots = if self.config.mode == Mode::Dual {
                    "AB"
                } else {
                    self.config.mode.name()
                };
                ui.horizontal_wrapped(|ui| {
                    for ((slot, rgb), count) in
                        slots.chars().zip(self.config.channels()).zip(&out.counts)
                    {
                        let (swatch, _) =
                            ui.allocate_exact_size(Vec2::splat(10.), egui::Sense::hover());
                        ui.painter().rect_filled(
                            swatch,
                            2.,
                            Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                        );
                        ui.small(format!("{slot}  {count}"));
                    }
                });
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Help & tips").clicked() {
                self.help = true
            }
            if ui.button("Terms").clicked() {
                self.terms = true
            }
            ui.hyperlink_to("Buy me a coffee", COFFEE);
        });
        ui.add_space(12.);
        Ok(())
    }
    pub fn save_file(&mut self, ctx: &egui::Context) {
        let Some(out) = self.output.clone() else {
            return;
        };
        let suffix = if self.config.mode == Mode::Solid {
            "SOLID_NoFilter"
        } else {
            self.config.mode.name()
        };
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("3MF", &["3mf"])
            .set_file_name(format!("{}_{suffix}.3mf", self.name))
            .save_file()
        {
            self.start(ctx, "Saving 3MF", move |_| {
                out.save(&path)?;
                Ok(Done::Saved)
            });
        }
    }
}
impl App {
    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if close {
            self.help = false;
            self.terms = false;
            self.thanks = false;
            self.filaments = false;
            self.message.clear()
        }
        if close {
            self.confirm_subdivision = None;
        }
        let window = |title: &str| {
            egui::Window::new(title.to_string())
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .collapsible(false)
                .resizable(false)
                .default_width(440.)
                .max_height(ctx.screen_rect().height() - 90.)
                .vscroll(true)
        };
        if let Some(t) = &self.task {
            window(t.status).show(ctx, |ui| {
                ui.spinner();
                ui.add(
                    egui::ProgressBar::new(t.pct.load(Ordering::Relaxed) as f32 / 100.)
                        .show_percentage(),
                );
            });
        } else if let Some(plan) = &self.confirm_subdivision {
            let faces = self.mesh.as_ref().map_or(0, |m| m.faces.len());
            let mut apply = false;
            let mut cancel = false;
            window("Increase Resolution").show(ctx, |ui| {
                ui.label(format!("{faces} → {} triangles", plan.triangles));
                ui.label(format!("Estimated additional system RAM during subdivision: {:.1} MiB.", plan.additional_bytes as f64 / 1_048_576.));
                ui.small("The refined model stays in memory. Applying resets undo and redo history because face indices change.");
                ui.horizontal(|ui| {
                    apply = action(ui, "Apply");
                    cancel = ui.button("Cancel").clicked();
                });
            });
            if apply {
                let plan = self.confirm_subdivision.take().unwrap();
                self.apply_subdivision(ctx, plan);
            } else if cancel {
                self.confirm_subdivision = None;
            }
        } else if !self.message.is_empty() {
            window("Primed3D").show(ctx, |ui| {
                ui.label(&self.message);
                if action(ui, "OK") {
                    self.message.clear()
                }
            });
        } else if self.help {
            window("Primed3D  /  Help & tips").show(ctx,|ui|{
                ui.label("Paint an STL, OBJ or 3MF model and prepare a multi-material colour print.");
                title(ui,"Quick start");
                ui.label("For OBJ, keep the MTL and its PNG beside the model or drop all three together.");
                ui.label("1. Drop your model here. Orient a face toward the build plate and adjust the size before applying a photo.");
                ui.label("2. Pick a colour and drag on the model. Use Ctrl or Command with Z and Y to undo or redo.");
                ui.label("3. Choose the filament order, click Process, then save the prepared 3MF.");
                ui.label("4. For dithered prints use 0.08 mm layers and an initial layer of 0.20 mm, or 0.16 mm if needed. Match the slicer slots to the mode.");
                ui.collapsing("Navigation", |ui| {
                    ui.label("Choose Blender or Primed3D in Navigation above the viewport. In Blender, middle drag orbits, Shift + middle drag pans and Ctrl + middle drag zooms. In Primed3D, middle drag pans.");
                    ui.label("Both profiles support right drag or Alt + drag to orbit, Shift + drag to pan and scrolling to zoom. Ctrl or Command + 1–6 selects a camera view.");
                    #[cfg(windows)]
                    ui.label("Adjust SpaceMouse sensitivity and zoom direction in Navigation.");
                });
                ui.collapsing("Painting and gradients",|ui|{ui.label("Brush follows the surface. Sphere reaches through nearby surfaces. Fill follows connected colours or a normal angle limit. Picker samples a face. To make a local gradient, select faces, choose Points and click both endpoints.");});
                ui.collapsing("Photos",|ui|{ui.label("Position the image over the model and apply to front-facing surfaces or a selection. Turn on X-ray projection to project through the model. Transparent areas are skipped. Reorienting or scaling after application retains face averages and removes fine layer detail.");});
                ui.collapsing("Filaments and saving",|ui|{ui.label("CMY uses cyan, magenta and yellow. W and K add white and black before CMY. WKCMY works well for photos. Dual mixes two chosen filaments. Calibration changes the slicer preview. Solid Colours skips dithering. Reopen a Full Spectrum 3MF to continue editing its rounded face colours.");});
                ui.hyperlink_to("3D Revolution",YT);
                if action(ui,"Get started"){self.help=false}
            });
        } else if self.terms {
            window("Terms of use").show(ctx,|ui|{
                ui.label("Primed3D is a free, open-source tool created by Josh at 3D Revolution for personal and commercial use. Please credit the project and creator when sharing or modifying it.");
                ui.label("Your models and photos stay on your computer. The desktop editor uses local RAM and temporary export files. No account, analytics or uploads are needed. External links open third-party services with their own privacy policies.");
                ui.label("Provided as is without warranty. Dithered colours are approximate. Results depend on the printer, materials, settings and geometry. Check your slicer preview and use at your own discretion. See the included Apache 2.0 licence.");
                if action(ui,"Close"){self.terms=false}
            });
        } else if self.filaments {
            window("Filament colours").show(ctx, |ui| {
                let old = self.config.clone();
                ui.label("Set the slicer preview colours. The mixing ratios stay the same.");
                for (name, c) in ["White", "Black", "Cyan", "Magenta", "Yellow"]
                    .into_iter()
                    .zip(&mut self.config.colours)
                {
                    colour(ui, name, c);
                }
                if ui.button("Reset defaults").clicked() {
                    self.config.colours = Settings::default().colours
                }
                if self.config != old {
                    self.invalidate()
                }
                if action(ui, "Done") {
                    self.filaments = false
                }
            });
        } else if self.thanks {
            window("3MF saved").show(ctx, |ui| {
                ui.label("Thanks for using Primed3D by Josh at 3D Revolution.");
                ui.hyperlink_to("Subscribe on YouTube", YT);
                ui.hyperlink_to(
                    "Become a member",
                    "https://www.youtube.com/3DRevolution/join",
                );
                ui.hyperlink_to("Buy me a coffee", COFFEE);
                if action(ui, "Close") {
                    self.thanks = false
                }
            });
        }
    }
}

fn spectrum(ui: &mut Ui, colour: &mut Rgb) {
    // Preserve the current hue when the cursor moves to white or black.
    let id = ui.id().with("hue");
    let [r, g, b] = colour.map(|x| x as f32 / 255.);
    let mut v = r.max(g).max(b);
    let d = v - r.min(g).min(b);
    let mut s = if v == 0. { 0. } else { d / v };
    let mut h = if d == 0. {
        ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(0.)
    } else if v == r {
        ((g - b) / d).rem_euclid(6.)
    } else if v == g {
        2. + (b - r) / d
    } else {
        4. + (r - g) / d
    };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 85.),
        egui::Sense::click_and_drag(),
    );
    let (hue, h_response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 13.),
        egui::Sense::click_and_drag(),
    );
    let mut changed = false;
    if let Some(p) = h_response.interact_pointer_pos() {
        h = ((p.x - hue.left()) / hue.width()).clamp(0., 0.99999) * 6.;
        changed = true;
    }
    if let Some(p) = response.interact_pointer_pos() {
        s = ((p.x - rect.left()) / rect.width()).clamp(0., 1.);
        v = ((rect.bottom() - p.y) / rect.height()).clamp(0., 1.);
        changed = true;
    }
    ui.data_mut(|data| data.insert_temp(id, h));
    let pure = |h: f32| {
        [5., 3., 1.].map(|k| {
            let t = (k + h) % 6.;
            1. - t.min(4. - t).clamp(0., 1.)
        })
    };
    let rgb = |h| {
        let [r, g, b] = pure(h).map(|v| (v * 255.).round() as u8);
        Color32::from_rgb(r, g, b)
    };
    if changed {
        *colour = pure(h).map(|x| ((1. - s + x * s) * v * 255.).round() as u8)
    }
    let mut mesh = egui::Mesh::default();
    let mut quad = |r: Rect, a, b, c, d| {
        let n = mesh.vertices.len() as u32;
        mesh.colored_vertex(r.left_top(), a);
        mesh.colored_vertex(r.right_top(), b);
        mesh.colored_vertex(r.left_bottom(), c);
        mesh.colored_vertex(r.right_bottom(), d);
        mesh.add_triangle(n, n + 1, n + 2);
        mesh.add_triangle(n + 1, n + 2, n + 3);
    };
    for i in 0..6 {
        let a = rgb(i as f32);
        let b = rgb((i + 1) as f32);
        let x = hue.width() / 6.;
        quad(
            Rect::from_min_size(
                hue.min + Vec2::new(x * i as f32, 0.),
                Vec2::new(x, hue.height()),
            ),
            a,
            b,
            a,
            b,
        );
    }
    quad(rect, Color32::WHITE, rgb(h), Color32::WHITE, rgb(h));
    quad(
        rect,
        Color32::TRANSPARENT,
        Color32::TRANSPARENT,
        Color32::BLACK,
        Color32::BLACK,
    );
    ui.painter().add(mesh);
    for p in [
        rect.left_bottom() + Vec2::new(rect.width() * s, -rect.height() * v),
        hue.left_center() + Vec2::new(hue.width() * h / 6., 0.),
    ] {
        ui.painter()
            .circle_stroke(p, 5., egui::Stroke::new(3_f32, Color32::BLACK));
        ui.painter()
            .circle_stroke(p, 5., egui::Stroke::new(1.5_f32, Color32::WHITE));
    }
}
