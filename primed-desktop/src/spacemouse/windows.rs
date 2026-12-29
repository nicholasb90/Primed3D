use super::{InputMode, Motion};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    mem::{offset_of, size_of, zeroed},
    ptr::{null_mut, read_unaligned},
    slice,
    time::Instant,
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::{
        HIDP_CAPS, HIDP_STATUS_SUCCESS, HIDP_VALUE_CAPS, HidP_GetCaps, HidP_GetUsageValue,
        HidP_GetValueCaps, HidP_Input,
    },
    Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::{
            GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, HRAWINPUT, RAWHID,
            RAWINPUT, RAWINPUTDEVICE, RAWINPUTDEVICELIST, RAWINPUTHEADER, RID_DEVICE_INFO,
            RID_INPUT, RIDEV_DEVNOTIFY, RIDEV_REMOVE, RIDI_DEVICEINFO, RIDI_PREPARSEDDATA,
            RIM_TYPEHID, RegisterRawInputDevices,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            WHEEL_DELTA, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_KILLFOCUS, WM_MOUSEWHEEL,
            WM_NCDESTROY,
        },
    },
};

const GENERIC_DESKTOP: u16 = 1;
const MULTI_AXIS: u16 = 8;
const FIRST_AXIS: u16 = 0x30;
const AXES: u16 = 6;
const MAX_INPUT_BYTES: u32 = 65536;

struct Axis {
    usage: u16,
    report_id: u8,
    link: u16,
    bits: u16,
    signed: bool,
}

struct Device {
    preparsed: Vec<usize>,
    report_len: usize,
    axes: Vec<Axis>,
}

impl Device {
    fn read(handle: HANDLE) -> Option<Self> {
        // Raw Input and HID fill these C structs and require DWORD-aligned buffers.
        unsafe {
            let mut info: RID_DEVICE_INFO = zeroed();
            info.cbSize = size_of::<RID_DEVICE_INFO>() as u32;
            let mut len = info.cbSize;
            if GetRawInputDeviceInfoW(
                handle,
                RIDI_DEVICEINFO,
                (&mut info as *mut RID_DEVICE_INFO).cast(),
                &mut len,
            ) != info.cbSize
                || info.dwType != RIM_TYPEHID
            {
                return None;
            }
            let hid = info.Anonymous.hid;
            // Older 3Dconnexion devices use the Logitech vendor ID.
            if !matches!(hid.dwVendorId, 0x256f | 0x046d)
                || hid.usUsagePage != GENERIC_DESKTOP
                || hid.usUsage != MULTI_AXIS
            {
                return None;
            }
            let mut len = 0;
            if GetRawInputDeviceInfoW(handle, RIDI_PREPARSEDDATA, null_mut(), &mut len) != 0
                || len == 0
                || len > MAX_INPUT_BYTES
            {
                return None;
            }
            let mut preparsed = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
            let data = preparsed.as_mut_ptr();
            if GetRawInputDeviceInfoW(handle, RIDI_PREPARSEDDATA, data.cast(), &mut len) != len
                || len == 0
            {
                return None;
            }
            let mut caps: HIDP_CAPS = zeroed();
            if HidP_GetCaps(data as isize, &mut caps) != HIDP_STATUS_SUCCESS
                || caps.InputReportByteLength == 0
                || caps.NumberInputValueCaps == 0
            {
                return None;
            }
            let mut count = caps.NumberInputValueCaps;
            let mut values = vec![zeroed::<HIDP_VALUE_CAPS>(); count as usize];
            if HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut count, data as isize)
                != HIDP_STATUS_SUCCESS
            {
                return None;
            }
            let mut axes = Vec::new();
            for value in values.into_iter().take(count as usize) {
                if value.UsagePage != GENERIC_DESKTOP || !(1..=32).contains(&value.BitSize) {
                    continue;
                }
                let (min, max) = if value.IsRange != 0 {
                    let range = value.Anonymous.Range;
                    (range.UsageMin, range.UsageMax)
                } else {
                    let usage = value.Anonymous.NotRange.Usage;
                    (usage, usage)
                };
                for usage in min.max(FIRST_AXIS)..=max.min(FIRST_AXIS + AXES - 1) {
                    axes.push(Axis {
                        usage,
                        report_id: value.ReportID,
                        link: value.LinkCollection,
                        bits: value.BitSize,
                        signed: value.LogicalMin < 0,
                    });
                }
            }
            (!axes.is_empty()).then_some(Self {
                preparsed,
                report_len: caps.InputReportByteLength as usize,
                axes,
            })
        }
    }

    fn reports(&self, bytes: &[u8], stride: usize, count: usize, motion: &mut Motion) -> bool {
        if stride < self.report_len {
            return false;
        }
        let mut wake = false;
        let now = Instant::now();
        for report in bytes.chunks_exact(stride).take(count) {
            let mut values = [None; AXES as usize];
            for axis in self.axes.iter().filter(|axis| axis.report_id == report[0]) {
                let mut raw = 0;
                // The HID decoder receives the descriptor and complete report with the ID byte.
                let status = unsafe {
                    HidP_GetUsageValue(
                        HidP_Input,
                        GENERIC_DESKTOP,
                        axis.link,
                        axis.usage,
                        &mut raw,
                        self.preparsed.as_ptr() as isize,
                        report.as_ptr(),
                        self.report_len as u32,
                    )
                };
                if status == HIDP_STATUS_SUCCESS {
                    let shift = 32 - axis.bits;
                    let value = if axis.signed {
                        (((raw << shift) as i32) >> shift) as f32
                    } else {
                        raw as f32
                    };
                    values[(axis.usage - FIRST_AXIS) as usize] = Some(value);
                }
            }
            wake |= motion.receive(values, now);
        }
        wake
    }
}

fn devices() -> HashMap<HANDLE, Device> {
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut count = 0;
    // The first call queries the number of devices. The second fills the allocated list.
    unsafe {
        if GetRawInputDeviceList(null_mut(), &mut count, size) != 0 {
            return HashMap::new();
        }
        let mut list = vec![zeroed::<RAWINPUTDEVICELIST>(); count as usize];
        let read = GetRawInputDeviceList(list.as_mut_ptr(), &mut count, size);
        if read == u32::MAX {
            return HashMap::new();
        }
        list.into_iter()
            .take(read as usize)
            .filter(|entry| entry.dwType == RIM_TYPEHID)
            .filter_map(|entry| Device::read(entry.hDevice).map(|device| (entry.hDevice, device)))
            .collect()
    }
}

#[derive(Default)]
struct Reports {
    devices: HashMap<HANDLE, Device>,
    buffer: Vec<usize>,
    motion: Motion,
    source: HANDLE,
    #[cfg(feature = "smoke")]
    motion_messages: u64,
}

impl Reports {
    fn input(&mut self, handle: HRAWINPUT) -> bool {
        let header_size = size_of::<RAWINPUTHEADER>() as u32;
        let mut len = 0;
        // Query and read the message while its HRAWINPUT is still valid.
        let bytes = unsafe {
            if GetRawInputData(handle, RID_INPUT, null_mut(), &mut len, header_size) != 0
                || !(header_size..=MAX_INPUT_BYTES).contains(&len)
            {
                return false;
            }
            self.buffer
                .resize((len as usize).div_ceil(size_of::<usize>()), 0);
            let read = GetRawInputData(
                handle,
                RID_INPUT,
                self.buffer.as_mut_ptr().cast(),
                &mut len,
                header_size,
            );
            if read > len || read < header_size {
                return false;
            }
            slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), read as usize)
        };
        // The header length was validated above, and the HID report length is checked below.
        let header = unsafe { read_unaligned(bytes.as_ptr().cast::<RAWINPUTHEADER>()) };
        if header.dwType != RIM_TYPEHID {
            return false;
        }
        let Some(device) = self.devices.get(&header.hDevice) else {
            return false;
        };
        let Some(hid) = bytes.get(offset_of!(RAWINPUT, data)..) else {
            return false;
        };
        let Some(report) = hid.get(offset_of!(RAWHID, bRawData)..) else {
            return false;
        };
        let stride = u32::from_ne_bytes(hid[..4].try_into().unwrap()) as usize;
        let count = u32::from_ne_bytes(hid[4..8].try_into().unwrap()) as usize;
        if stride
            .checked_mul(count)
            .is_none_or(|size| size > report.len())
        {
            return false;
        }
        if self.source != header.hDevice {
            self.motion.clear();
            self.source = header.hDevice;
        }
        let wake = device.reports(report, stride, count, &mut self.motion);
        #[cfg(feature = "smoke")]
        if wake {
            self.motion_messages += 1;
        }
        wake
    }
}

struct WindowState {
    ctx: eframe::egui::Context,
    attached: Cell<bool>,
    active: Cell<bool>,
    repaint_pending: Cell<bool>,
    reports: RefCell<Reports>,
}

pub struct Input {
    hwnd: HWND,
    state: Box<WindowState>,
}

impl Input {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        let hwnd = handle.hwnd.get() as HWND;
        let input = Self {
            hwnd,
            state: Box::new(WindowState {
                ctx: cc.egui_ctx.clone(),
                attached: Cell::new(false),
                active: Cell::new(false),
                repaint_pending: Cell::new(false),
                reports: RefCell::new(Reports {
                    devices: devices(),
                    ..Default::default()
                }),
            }),
        };
        let state = &*input.state as *const WindowState as usize;
        // Eframe creates the app on the window thread. The box stays alive until unhooked.
        unsafe {
            if SetWindowSubclass(hwnd, Some(window_message), state, state) == 0 {
                return None;
            }
            input.state.attached.set(true);
            if !register(hwnd, RIDEV_DEVNOTIFY) {
                return None;
            }
        }
        Some(input)
    }

    pub fn connected(&self) -> bool {
        !self.state.reports.borrow().devices.is_empty()
    }

    pub(super) fn set_active(&self, active: bool, mode: InputMode) {
        let motion = &mut self.state.reports.borrow_mut().motion;
        if self.state.active.replace(active) != active || motion.mode != mode {
            motion.mode = mode;
            motion.clear();
            self.state.repaint_pending.set(false);
        }
    }

    pub fn object_step(&self, now: Instant) -> Option<(bool, [f32; 6])> {
        self.state.reports.borrow_mut().motion.object_step(now)
    }

    pub fn motion(&self, now: Instant) -> [f32; 6] {
        self.state.reports.borrow_mut().motion.current(now)
    }

    pub fn idle(&self) {
        self.state.repaint_pending.set(false);
    }

    #[cfg(feature = "smoke")]
    pub fn diagnostics(&self) -> (usize, u64) {
        let reports = self.state.reports.borrow();
        (
            reports
                .devices
                .values()
                .map(|device| device.axes.len())
                .max()
                .unwrap_or_default(),
            reports.motion_messages,
        )
    }
}

fn register(hwnd: HWND, flags: u32) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: GENERIC_DESKTOP,
        usUsage: MULTI_AXIS,
        dwFlags: flags,
        hwndTarget: hwnd,
    };
    // Foreground delivery. RIDEV_REMOVE uses a null target as required by Windows.
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

fn detach(hwnd: HWND, id: usize, state: &WindowState) {
    if state.attached.replace(false) {
        // Idempotent when notified by WM_NCDESTROY before the app is dropped.
        unsafe { RemoveWindowSubclass(hwnd, Some(window_message), id) };
        register(null_mut(), RIDEV_REMOVE);
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        detach(
            self.hwnd,
            &*self.state as *const WindowState as usize,
            &self.state,
        );
    }
}

unsafe extern "system" fn window_message(
    hwnd: HWND,
    message: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SetWindowSubclass supplies the live, same-thread WindowState pointer.
    let state = unsafe { &*(data as *const WindowState) };
    match message {
        WM_MOUSEWHEEL if state.active.get() => {
            let delta = (wp >> 16) as i16;
            if delta.unsigned_abs() == WHEEL_DELTA as u16
                && state
                    .reports
                    .borrow()
                    .motion
                    .matches_tilt_wheel(delta, Instant::now())
            {
                // Consume duplicate wheel ticks before egui applies scroll smoothing.
                return 0;
            }
        }
        WM_INPUT if state.active.get() => {
            if state.reports.borrow_mut().input(lp as HRAWINPUT)
                && !state.repaint_pending.replace(true)
            {
                state.ctx.request_repaint();
            }
        }
        WM_INPUT_DEVICE_CHANGE => {
            let mut reports = state.reports.borrow_mut();
            reports.devices = devices();
            reports.source = null_mut();
            reports.motion.clear();
            state.repaint_pending.set(false);
            state.ctx.request_repaint();
        }
        WM_KILLFOCUS => {
            state.active.set(false);
            state.reports.borrow_mut().motion.clear();
            state.repaint_pending.set(false);
        }
        WM_NCDESTROY => detach(hwnd, id, state),
        _ => {}
    }
    // Winit and the default window procedure still receive the message.
    unsafe { DefSubclassProc(hwnd, message, wp, lp) }
}
