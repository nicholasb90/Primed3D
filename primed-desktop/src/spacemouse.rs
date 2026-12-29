mod windows;

use crate::canvas::Camera;
use eframe::egui::{self, Rect, Vec2};
use primed_core::Mesh;
use std::time::{Duration, Instant};

const DEAD_ZONE: f32 = 0.035;
const REPORT_TIMEOUT: Duration = Duration::from_millis(150);
const OBJECT_TIMEOUT: Duration = Duration::from_millis(75);
const TILT_WHEEL_WINDOW: Duration = Duration::from_millis(25);
const FRAME_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, Default, PartialEq)]
enum InputMode {
    #[default]
    Primed,
    Object {
        vertical_zoom: bool,
    },
}

#[derive(Default)]
struct Motion {
    axes: [Option<(f32, Instant)>; 6],
    mode: InputMode,
    frame: Option<ObjectFrame>,
    last_tilt: Option<(f32, Instant)>,
}

struct ObjectFrame {
    time: Instant,
    seconds: f32,
    rates: [f32; 6],
}

impl Motion {
    fn clear(&mut self) {
        *self = Self {
            mode: self.mode,
            ..Default::default()
        };
    }

    fn receive(&mut self, mut values: [Option<f32>; 6], now: Instant) -> bool {
        if let Some(tilt) = values[3].filter(|&tilt| tilt != 0.) {
            self.last_tilt = Some((tilt, now));
        }
        let dead_zone = if let InputMode::Object { vertical_zoom } = self.mode {
            // Locked roll must not start a gesture or change the focus depth.
            values[if vertical_zoom { 5 } else { 4 }] = None;
            0.
        } else {
            DEAD_ZONE
        };
        let mut wake = false;
        for (axis, value) in self.axes.iter_mut().zip(values) {
            if let Some(value) = value {
                let value = (value / 350.).clamp(-1., 1.);
                let magnitude = ((value.abs() - dead_zone) / (1. - dead_zone)).max(0.);
                wake |= magnitude > 0. || axis.is_some();
                *axis = (magnitude > 0.).then_some((magnitude.copysign(value), now));
            }
        }
        wake
    }

    fn matches_tilt_wheel(&self, delta: i16, now: Instant) -> bool {
        // The default 3DxWare KMJ profile also maps Rx to a reversed mouse
        // wheel. A wheel message can arrive just after the cap returns home.
        self.last_tilt.is_some_and(|(tilt, time)| {
            now.duration_since(time) < TILT_WHEEL_WINDOW && tilt * f32::from(delta) < 0.
        })
    }

    fn object_step(&mut self, now: Instant) -> Option<(bool, [f32; 6])> {
        // HID reports describe a velocity. Sample it once per displayed frame
        // so a gap or burst in Bluetooth delivery cannot bunch up movement.
        let rates = self.current(now);
        if rates == [0.; 6] {
            self.frame = None;
            return None;
        }
        let Some(frame) = &mut self.frame else {
            self.frame = Some(ObjectFrame {
                time: now,
                seconds: 0.,
                rates,
            });
            return Some((true, [0.; 6]));
        };
        let elapsed = now.duration_since(frame.time).as_secs_f32();
        if elapsed == 0. {
            return Some((false, [0.; 6]));
        }
        frame.time = now;
        // Average small fluctuations in frame timing. Discard excess time
        // after a stall instead of applying a large catch-up step.
        let seconds = elapsed.min(1. / 30.);
        if frame.seconds == 0. {
            frame.seconds = seconds;
        } else {
            // A single missed refresh should barely change the step even on
            // a high refresh rate display. Adapt to sustained changes in FPS.
            let bounded = seconds.min((frame.seconds * 1.5).max(1. / 90.));
            frame.seconds += (bounded - frame.seconds) * 0.2;
        }
        let blend = 1. - (-frame.seconds / 0.018).exp();
        for (rate, target) in frame.rates.iter_mut().zip(rates) {
            // Respond immediately to a release or direction change.
            if *rate * target <= 0. {
                *rate = target;
            } else {
                *rate += (target - *rate) * blend;
            }
        }
        Some((false, frame.rates.map(|rate| rate * frame.seconds)))
    }

    fn current(&mut self, now: Instant) -> [f32; 6] {
        let timeout = match self.mode {
            InputMode::Primed => REPORT_TIMEOUT,
            InputMode::Object { .. } => OBJECT_TIMEOUT,
        };
        self.axes.each_mut().map(|axis| {
            if let Some((value, time)) = *axis
                && now.duration_since(time) < timeout
            {
                return value;
            }
            *axis = None;
            0.
        })
    }
}

const STORAGE_KEY: &str = "space_mouse";
const SENSITIVITY_KEY: &str = "space_mouse_blender_sensitivity";
type Preferences = (bool, f32, bool, bool, bool);

fn object_axes([x, y, z, rx, ry, rz]: [f32; 6], vertical_zoom: bool) -> (Vec2, f32, Vec2) {
    // Object mode makes the model follow the cap. A locked horizon ignores
    // rotation around the viewing axis, including when Y and Z are swapped.
    if vertical_zoom {
        (Vec2::new(x, -y), z, Vec2::new(ry, -rx))
    } else {
        (Vec2::new(x, -z), -y, Vec2::new(rz, -rx))
    }
}

pub struct SpaceMouse {
    input: Option<windows::Input>,
    enabled: bool,
    speed: f32,
    translation: f32,
    rotation: f32,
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
        let (translation, rotation) = cc
            .storage
            .and_then(|s| eframe::get_value::<(f32, f32)>(s, SENSITIVITY_KEY))
            .filter(|(t, r)| (0.25..=8.).contains(t) && (0.25..=8.).contains(r))
            .unwrap_or((4., 4.));
        Self {
            input: windows::Input::new(cc),
            enabled,
            translation,
            rotation,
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

    pub fn settings(&mut self, ui: &mut egui::Ui, camera: &mut Camera, blender: bool) {
        ui.label(match &self.input {
            Some(input) if input.connected() => "SpaceMouse detected",
            Some(_) => "Connect a 3Dconnexion SpaceMouse",
            None => "SpaceMouse input unavailable",
        });
        ui.checkbox(&mut self.enabled, "Enable SpaceMouse");
        if blender {
            ui.label("Object mode · Horizon locked");
            ui.add(egui::Slider::new(&mut self.translation, 0.25..=8.).text("Pan / zoom"));
            ui.add(egui::Slider::new(&mut self.rotation, 0.25..=8.).text("Rotation"));
        } else {
            ui.add(
                egui::Slider::new(&mut self.speed, 0.25..=4.)
                    .logarithmic(true)
                    .text("Speed"),
            );
        }
        ui.checkbox(&mut self.vertical_zoom, "Lift / press to zoom")
            .on_hover_text("Switch zoom from push / pull to lift / press.");
        ui.checkbox(&mut self.invert_zoom, "Invert zoom");
        if !blender
            && ui
                .checkbox(&mut self.lock_horizon, "Lock horizon")
                .changed()
            && self.lock_horizon
        {
            camera.level();
        }
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, SENSITIVITY_KEY, &(self.translation, self.rotation));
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

    pub fn update(
        &mut self,
        ctx: &egui::Context,
        camera: &mut Camera,
        mesh: Option<&Mesh>,
        rect: Rect,
        blender: bool,
    ) {
        let Some(input) = &self.input else { return };
        let mesh = mesh.filter(|_| self.enabled && rect.is_positive() && ctx.input(|i| i.focused));
        let mode = if blender {
            InputMode::Object {
                vertical_zoom: self.vertical_zoom,
            }
        } else {
            InputMode::Primed
        };
        input.set_active(mesh.is_some(), mode);
        let Some(mesh) = mesh else {
            self.last_frame = None;
            return;
        };
        if !ctx.output(|output| output.num_completed_passes == 0) {
            return;
        }

        if blender {
            self.last_frame = None;
            let Some((start, travel)) = input.object_step(Instant::now()) else {
                input.idle();
                return;
            };
            ctx.request_repaint();
            let (pan, zoom, orbit) = object_axes(travel, self.vertical_zoom);
            if start || camera.orbit_center.is_none() {
                camera.begin_object_motion(mesh, rect);
            }
            // Blender's translation unit is 600 physical pixels per second.
            let scale = 600. * self.translation / ctx.pixels_per_point();
            camera.object_motion(
                rect,
                pan * scale,
                zoom * self.translation * if self.invert_zoom { -1. } else { 1. },
                orbit * self.rotation,
            );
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

    pub fn moving(&self) -> bool {
        self.input
            .as_ref()
            .is_some_and(|input| input.motion(Instant::now()) != [0.; 6])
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
    fn only_reversed_wheel_ticks_near_spacemouse_tilt_match() {
        let mut motion = Motion::default();
        let now = Instant::now();
        motion.receive([Some(75.), Some(120.), None, None, None, None], now);
        assert!(!motion.matches_tilt_wheel(-120, now));
        for pitch in [-110., 110.] {
            motion.receive([None, None, None, Some(pitch), None, None], now);
            let wheel = if pitch > 0. { -120 } else { 120 };
            assert!(motion.matches_tilt_wheel(wheel, now));
            assert!(!motion.matches_tilt_wheel(-wheel, now));
            motion.receive([Some(0.); 6], now);
            assert!(motion.matches_tilt_wheel(wheel, now + Duration::from_millis(10)));
            assert!(!motion.matches_tilt_wheel(wheel, now + TILT_WHEEL_WINDOW));
            motion.clear();
            assert!(!motion.matches_tilt_wheel(wheel, now));
        }
    }

    #[test]
    fn steady_pan_and_zoom_are_even_across_uneven_report_delivery() {
        let mut motion = Motion {
            mode: InputMode::Object {
                vertical_zoom: false,
            },
            ..Default::default()
        };
        let start = Instant::now();
        let held = [Some(-175.), Some(87.5), Some(0.), None, None, None];
        let mut next = 0;
        let mut pixels = Vec::new();
        let mut zoom_steps = Vec::new();
        for frame in 0..=12 {
            let now = start + Duration::from_secs_f64(frame as f64 / 60.);
            while start + Duration::from_millis(next) <= now {
                motion.receive(held, start + Duration::from_millis(next));
                next += if next == 100 { 40 } else { 10 };
            }
            let (first, travel) = motion.object_step(now).unwrap();
            assert_eq!(first, frame == 0);
            if frame > 0 {
                let (pan, zoom, _) = object_axes(travel, false);
                pixels.push(-pan.x * 600. * 4.);
                zoom_steps.push(zoom * 4.);
            }
        }
        assert!(
            pixels.iter().all(|step| (step - 20.).abs() < 0.001),
            "{pixels:?}"
        );
        assert!(zoom_steps.iter().all(|step| (step + 1. / 60.).abs() < 1e-6));
    }

    #[test]
    fn blender_motion_handles_split_reports_stalls_and_release() {
        let mut motion = Motion {
            mode: InputMode::Object {
                vertical_zoom: false,
            },
            ..Default::default()
        };
        let start = Instant::now();
        let time = |ms| start + Duration::from_millis(ms);
        let translation = [Some(175.), Some(350.), Some(0.), None, None, None];
        let rotation = [None, None, None, Some(-350.), Some(100.), Some(175.)];
        assert!(!motion.receive([None, None, None, None, Some(50.), None], start));
        motion.receive(translation, start);
        motion.receive(rotation, time(1));
        assert_eq!(motion.object_step(time(1)), Some((true, [0.; 6])));
        motion.receive(translation, time(10));
        motion.receive(rotation, time(11));
        let (first, travel) = motion.object_step(time(11)).unwrap();
        assert!(!first);
        assert_eq!(
            object_axes(travel, false),
            (Vec2::new(0.005, 0.), -0.01, Vec2::new(0.005, 0.01))
        );
        assert_eq!(motion.object_step(time(11)), Some((false, [0.; 6])));
        motion.receive(translation, time(110));
        let (_, travel) = motion.object_step(time(111)).unwrap();
        assert!(travel[1] <= 0.0111);
        assert_eq!(travel[3..], [0.; 3]);
        motion.receive([Some(-175.), Some(0.), None, None, None, None], time(115));
        let (_, travel) = motion.object_step(time(121)).unwrap();
        assert!(travel[0] < 0.);
        assert_eq!(travel[1], 0.);
        motion.receive([Some(0.); 6], time(125));
        assert!(motion.object_step(time(126)).is_none());
        motion.receive(translation, time(130));
        assert_eq!(motion.object_step(time(130)), Some((true, [0.; 6])));
        assert!(motion.object_step(time(130) + OBJECT_TIMEOUT).is_none());
    }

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
