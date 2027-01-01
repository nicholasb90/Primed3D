use super::*;

// Slot positions are zero-based internally. Store the palette index, not RGB:
// even two calibrated filaments with the same colour must stay independent.
type Order = Vec<Option<usize>>;

#[derive(Default)]
pub(super) struct Slots {
    mode: Mode,
    palette: Vec<Rgb>,
    order: Order,
    draft: Option<Order>,
}

fn move_colour(order: &mut Order, source: usize, target: usize) {
    if target >= order.len() {
        order.resize(target + 1, None);
    }
    order.swap(source, target);
    while order.last() == Some(&None) {
        order.pop();
    }
}

fn swatch(ui: &mut egui::Ui, [r, g, b]: Rgb, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 3., Color32::from_rgb(r, g, b));
    ui.painter().rect_stroke(
        rect,
        3.,
        ui.visuals().widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
}

fn channel(mode: Mode, index: usize) -> &'static str {
    match mode {
        Mode::Dual => ["A", "B"][index],
        Mode::Solid => "",
        _ => match mode.name().as_bytes()[index] {
            b'W' => "White",
            b'K' => "Black",
            b'C' => "Cyan",
            b'M' => "Magenta",
            _ => "Yellow",
        },
    }
}

impl Slots {
    pub fn prepare(&mut self, out: &Output) {
        self.draft = None;
        if self.mode != out.mode || self.palette != out.palette {
            self.order = out.default_slots();
            self.mode = out.mode;
            self.palette.clone_from(&out.palette);
        }
    }

    pub fn open(&mut self) {
        self.draft = Some(self.order.clone());
    }

    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }

    pub fn order(&self) -> &[Option<usize>] {
        &self.order
    }

    pub fn summary(&mut self, ui: &mut egui::Ui, out: &Output) {
        if ui.button("Filament slots").clicked() {
            self.open();
        }
        if self.order.len() > 24 {
            ui.small(format!(
                "{} colours across {} slots",
                out.palette.len(),
                self.order.len()
            ));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (slot, &entry) in self.order.iter().enumerate() {
                if let Some(i) = entry {
                    swatch(ui, out.palette[i], 13.);
                    if out.mode == Mode::Solid {
                        ui.small((slot + 1).to_string());
                    } else {
                        ui.small(format!(
                            "{} {}  ·  {}",
                            slot + 1,
                            channel(out.mode, i),
                            out.counts[i]
                        ));
                    }
                }
            }
        });
    }

    pub fn dialog(&mut self, ctx: &egui::Context, out: &Output, close: bool) {
        let Some(order) = &mut self.draft else { return };
        let mut apply = false;
        let mut cancel = close;
        egui::Window::new("Filament slots")
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .resizable(false)
            .collapsible(false)
            .default_width(500.)
            .show(ctx, |ui| {
                ui.label(
                    "Choose a slicer slot for each colour. Occupied slots swap automatically.",
                );
                ui.small(
                    "Unused slots stay empty. Match the slot numbers to your spools in the slicer.",
                );
                ui.separator();
                let mut change = None;
                let row_height = 32.;
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 240.).clamp(90., 410.))
                    .auto_shrink([false, true])
                    .show_rows(ui, row_height, order.len(), |ui, rows| {
                        for slot in rows {
                            ui.push_id(slot, |ui| {
                                ui.horizontal(|ui| {
                                    ui.set_min_height(row_height);
                                    if let Some(target) = slot_row(ui, slot, order, out) {
                                        change = Some((slot, target));
                                    }
                                })
                            });
                        }
                    });
                if let Some((from, to)) = change {
                    move_colour(order, from, to);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Reset order").clicked() {
                        *order = out.default_slots();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let response = ui.add(
                            egui::Button::new(
                                RichText::new("Apply slots").color(Color32::WHITE).strong(),
                            )
                            .fill(ACCENT),
                        );
                        apply = response.clicked();
                        cancel |= ui.button("Cancel").clicked();
                    });
                });
            });
        if cancel {
            self.draft = None;
        } else if apply {
            self.order = self.draft.take().unwrap();
        }
    }
}

fn slot_row(
    ui: &mut egui::Ui,
    slot: usize,
    order: &[Option<usize>],
    out: &Output,
) -> Option<usize> {
    let Some(i) = order[slot] else {
        ui.weak(format!("   Slot {}     ·     Unused", slot + 1));
        return None;
    };
    let mut target = destination(ui, slot, order, out);
    let [r, g, b] = out.palette[i];
    swatch(ui, [r, g, b], 23.);
    ui.monospace(format!("#{r:02X}{g:02X}{b:02X}"));
    if out.mode != Mode::Solid {
        ui.label(channel(out.mode, i));
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui
            .add_enabled(slot + 1 < order.len(), egui::Button::new("Down"))
            .on_hover_text("Swap with next slot")
            .clicked()
        {
            target = Some(slot + 1);
        }
        if ui
            .add_enabled(slot > 0, egui::Button::new("Up"))
            .on_hover_text("Swap with previous slot")
            .clicked()
        {
            target = Some(slot - 1);
        }
        ui.small(format!("{} triangles", out.counts[i]));
    });
    target
}

fn destination(
    ui: &mut egui::Ui,
    slot: usize,
    order: &[Option<usize>],
    out: &Output,
) -> Option<usize> {
    let mut target = None;
    let capacity = if out.mode == Mode::Solid {
        (order.len() + 1).max(16)
    } else {
        16
    };
    // Avoid creating thousands of menu entries for Full Spectrum models.
    if order.len() > 32 {
        let key = ui.id().with(("destination", order[slot]));
        let mut number = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(slot + 1);
        ui.label(format!("Slot {}", slot + 1));
        ui.add(
            egui::DragValue::new(&mut number)
                .range(1..=capacity)
                .prefix("To "),
        );
        if ui
            .add_enabled(number != slot + 1, egui::Button::new("Swap"))
            .clicked()
        {
            target = Some(number - 1);
            number = slot + 1;
        }
        ui.data_mut(|d| d.insert_temp(key, number));
        return target;
    }
    egui::ComboBox::from_id_salt("slot")
        .selected_text(format!("Slot {}", slot + 1))
        .width(82.)
        .height(285.)
        .show_ui(ui, |ui| {
            for to in 0..capacity {
                let label = if let Some(&Some(i)) = order.get(to) {
                    let [r, g, b] = out.palette[i];
                    format!(
                        "Slot {}   #{r:02X}{g:02X}{b:02X}  {}",
                        to + 1,
                        channel(out.mode, i)
                    )
                } else {
                    format!("Slot {}   Unused", to + 1)
                };
                let response = ui.selectable_label(slot == to, label);
                if response.clicked() {
                    target = Some(to);
                }
            }
        });
    target
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_and_gaps_keep_each_colour_once() {
        let mut order = vec![Some(0), Some(1), Some(2)];
        move_colour(&mut order, 0, 2);
        move_colour(&mut order, 2, 4);
        move_colour(&mut order, 1, 2);
        assert_eq!(order, [Some(2), None, Some(1), None, Some(0)]);
        move_colour(&mut order, 4, 1);
        assert_eq!(order, [Some(2), Some(0), Some(1)]);
    }
}
