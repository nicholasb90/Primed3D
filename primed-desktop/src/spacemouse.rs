mod windows;

use crate::canvas::Camera;
use eframe::egui::{self, Vec2};
use std::time::{Duration, Instant};

const DEAD_ZONE: f32 = 0.035;
const REPORT_TIMEOUT: Duration = Duration::from_millis(150);
const FRAME_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Default)]
struct Motion {
    axes: [Option<(f32, Instant)>; 6],
}

impl Motion {
    fn receive(&mut self, values: [Option<f32>; 6], now: Instant) -> bool {
        let mut wake = false;
        for (axis, value) in self.axes.iter_mut().zip(values) {
            if let Some(value) = value {
                let value = (value / 350.).clamp(-1., 1.);
                let magnitude = ((value.abs() - DEAD_ZONE) / (1. - DEAD_ZONE)).max(0.);
                wake |= magnitude > 0. || axis.is_some();
                *axis = (magnitude > 0.).then_some((magnitude.copysign(value), now));
            }
        }
        wake
    }

    fn current(&mut self, now: Instant) -> [f32; 6] {
        self.axes.each_mut().map(|axis| {
            if let Some((value, time)) = *axis
                && now.duration_since(time) < REPORT_TIMEOUT
            {
                return value;
            }
            *axis = None;
            0.
        })
    }
}

const STORAGE_KEY: &str = "space_mouse";
type Preferences = (bool, f32, bool, bool, bool);

pub struct SpaceMouse {
    input: Option<windows::Input>,
    enabled: bool,
    speed: f32,
    vertical_zoom: bool,
    invert_zoom: bool,
    lock_horizon: bool,
    last_frame: Option<Instant>,
}

impl SpaceMouse {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (enabled, speed, vertical_zoom, invert_zoom, lock_horizon) = cc
            .storage
            .and_then(|storage| eframe::get_value::<Preferences>(storage, STORAGE_KEY))
            .unwrap_or((true, 1., false, false, false));
        Self {
            input: windows::Input::new(cc),
            enabled,
            speed: if speed.is_finite() {
                speed.clamp(0.25, 4.)
            } else {
                1.
            },
            vertical_zoom,
            invert_zoom,
            lock_horizon,
            last_frame: None,
        }
    }

    pub fn toolbar(&mut self, ui: &mut egui::Ui, camera: &mut Camera) {
        ui.menu_button("SpaceMouse", |ui| {
            ui.label(match &self.input {
                Some(input) if input.connected() => "SpaceMouse detected",
                Some(_) => "Connect a 3Dconnexion SpaceMouse",
                None => "SpaceMouse input unavailable",
            });
            ui.checkbox(&mut self.enabled, "Enable navigation");
            ui.add(
                egui::Slider::new(&mut self.speed, 0.25..=4.)
                    .logarithmic(true)
                    .text("Speed"),
            );
            ui.checkbox(&mut self.vertical_zoom, "Lift / press to zoom")
                .on_hover_text("Switch zoom from push / pull to lift / press.");
            ui.checkbox(&mut self.invert_zoom, "Invert zoom");
            if ui
                .checkbox(&mut self.lock_horizon, "Lock horizon")
                .changed()
                && self.lock_horizon
            {
                camera.level();
            }
        });
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(
            storage,
            STORAGE_KEY,
            &(
                self.enabled,
                self.speed,
                self.vertical_zoom,
                self.invert_zoom,
                self.lock_horizon,
            ),
        );
    }

    pub fn update(&mut self, ctx: &egui::Context, camera: &mut Camera, enabled: bool) {
        let Some(input) = &self.input else { return };
        let active = enabled && self.enabled && ctx.input(|i| i.focused);
        input.set_active(active);
        if !active {
            self.last_frame = None;
            return;
        }
        if !ctx.output(|output| output.num_completed_passes == 0) {
            return;
        }

        let now = Instant::now();
        let [x, y, z, pitch, mut roll, yaw] = input.motion(now);
        if self.lock_horizon {
            roll = 0.;
        }
        if [x, y, z, pitch, roll, yaw].iter().all(|&axis| axis == 0.) {
            self.last_frame = None;
            input.idle();
            return;
        }
        if let Some(last) = self.last_frame
            && let Some(remaining) = FRAME_INTERVAL.checked_sub(now - last)
        {
            ctx.request_repaint_after(remaining);
            return;
        }
        let dt = self
            .last_frame
            .replace(now)
            .map_or(FRAME_INTERVAL, |last| now - last);
        let step = dt.as_secs_f32().min(0.05) * self.speed;
        // HID Y points away from the user, Z points down.
        let (vertical, zoom) = if self.vertical_zoom {
            (-y, -z)
        } else {
            (-z, -y)
        };
        camera.navigate(
            Vec2::new(x, vertical) * (0.8 * step),
            zoom * step * if self.invert_zoom { -1.6 } else { 1.6 },
            Vec2::new(-yaw, pitch) * (2. * step),
            roll * 2. * step,
        );
        ctx.request_repaint_after(FRAME_INTERVAL);
    }

    #[cfg(feature = "smoke")]
    pub fn diagnostics(&self) -> (usize, u64) {
        self.input
            .as_ref()
            .map_or((0, 0), windows::Input::diagnostics)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_reports_preserve_other_axes_until_release_or_timeout() {
        let mut motion = Motion::default();
        let now = Instant::now();
        assert!(!motion.receive([Some(4.), None, None, None, None, None], now));
        assert!(motion.receive([Some(450.), None, None, None, None, None], now));
        let next = now + Duration::from_millis(10);
        assert!(motion.receive([None, None, None, None, None, Some(-350.)], next));
        assert_eq!(motion.current(next), [1., 0., 0., 0., 0., -1.]);
        assert!(motion.receive([Some(0.), None, None, None, None, None], next));
        assert_eq!(motion.current(next), [0., 0., 0., 0., 0., -1.]);
        assert_eq!(motion.current(next + REPORT_TIMEOUT), [0.; 6]);
        assert!(!motion.receive([Some(0.); 6], next + REPORT_TIMEOUT));
    }
}
