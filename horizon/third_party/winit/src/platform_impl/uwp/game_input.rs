//! Unofficial Xbox port: the mouse through Microsoft's GameInput API.
//!
//! On the console the CoreWindow gets nothing from a USB mouse (no pointer events, no
//! `MouseDevice::MouseMoved`: builds 4 and 8 of the port), but GameInput, the console's own input
//! API, lists mice to any app. This reads the newest mouse reading each time the loop comes round
//! and turns the change since the last one into motion, buttons and the wheel.
//!
//! GameInput is a COM-style interface from `GameInput.dll`, called here through its virtual
//! tables as Microsoft's `GameInput.h` lays them out. The console's own copy is version 0
//! (`IGameInput` 11BE2A7E-...); the later redistributable (version 1, 40FFB7E4-...) moved the
//! reading's methods and widened the mouse state, so the version the object answers to picks the
//! layout. The DLL is loaded at run time: a console without it starts as before, with no mouse.

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::{s, w, GUID, HRESULT};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_FLAGS};

use super::diagnostics;

/// `GameInputKindMouse`.
const KIND_MOUSE: u32 = 0x0000_0020;
const IID_GAME_INPUT_V0: GUID = GUID::from_u128(0x11be2a7e_4254_445a_9c09_ffc40f006918);
const IID_GAME_INPUT_V1: GUID = GUID::from_u128(0x40ffb7e4_6150_407a_b439_132badc08d2d);

/// Slots in the virtual tables (IUnknown's three come first).
const RELEASE: usize = 2;
const QUERY_INTERFACE: usize = 0;
/// `IGameInput::GetCurrentReading`, the same slot in both versions.
const GET_CURRENT_READING: usize = 4;
/// `IGameInputReading::GetMouseState`: version 0 has `GetSequenceNumber` and `GetRawReport`
/// before it, version 1 doesn't.
const GET_MOUSE_STATE_V0: usize = 16;
const GET_MOUSE_STATE_V1: usize = 14;

/// `GameInputMouseState`, version 0.
#[repr(C)]
#[derive(Default)]
struct StateV0 {
    buttons: u32,
    position_x: i64,
    position_y: i64,
    wheel_x: i64,
    wheel_y: i64,
}

/// `GameInputMouseState`, version 1.
#[repr(C)]
#[derive(Default)]
struct StateV1 {
    buttons: u32,
    positions: u32,
    position_x: i64,
    position_y: i64,
    absolute_x: i64,
    absolute_y: i64,
    wheel_x: i64,
    wheel_y: i64,
}

type Create = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type QueryInterface =
    unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
type Release = unsafe extern "system" fn(*mut c_void) -> u32;
type GetCurrentReading =
    unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> HRESULT;
type GetMouseState = unsafe extern "system" fn(*mut c_void, *mut c_void) -> u8;
type GetTimestamp = unsafe extern "system" fn(*mut c_void) -> u64;
type GetDevice = unsafe extern "system" fn(*mut c_void, *mut *mut c_void);
type GetRawReport = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> u8;
type GetRawDataSize = unsafe extern "system" fn(*mut c_void) -> usize;
type GetRawData = unsafe extern "system" fn(*mut c_void, usize, *mut c_void) -> usize;
type GetDeviceInfo = unsafe extern "system" fn(*mut c_void) -> *const u8;
type DeviceCallback = unsafe extern "system" fn(u64, *mut c_void, *mut c_void, u64, u32, u32);
type RegisterDeviceCallback = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    u32,
    u32,
    u32,
    *mut c_void,
    DeviceCallback,
    *mut u64,
) -> HRESULT;

/// Version 0 slots for the build-32 probe (what GameInput sees on the console).
const GET_TIMESTAMP_V0: usize = 5;
const GET_DEVICE_V0: usize = 6;
const GET_RAW_REPORT_V0: usize = 7;
const REGISTER_DEVICE_CALLBACK_V0: usize = 9;
/// `IGameInputDevice::GetDeviceInfo`.
const GET_DEVICE_INFO: usize = 3;
/// `IGameInputRawDeviceReport::GetRawDataSize` and `GetRawData`.
const GET_RAW_DATA_SIZE: usize = 5;
const GET_RAW_DATA: usize = 6;
/// Every kind of input GameInput names (version 0).
const ALL_KINDS: u32 = 0x010f_113f;
/// `GameInputDeviceAnyStatus`, `GameInputBlockingEnumeration`.
const ANY_STATUS: u32 = 0x00ff_ffff;
const BLOCKING_ENUMERATION: u32 = 2;
/// The kinds the probe watches, and how many changes of each it logs.
const PROBED: [(u32, &str); 6] = [
    (0x0000_0001, "raw report"),
    (0x0000_0010, "keyboard"),
    (KIND_MOUSE, "mouse"),
    (0x0000_000e, "controller"),
    (0x0004_0000, "gamepad"),
    (0x0100_0000, "ui navigation"),
];
const PROBE_LOGS: u32 = 6;

/// One line about a device GameInput lists: its USB ids, HID usage and what input it gives.
///
/// # Safety
/// `device` is a live version 0 `IGameInputDevice`.
unsafe fn describe(device: *mut c_void) -> String {
    unsafe {
        let info: GetDeviceInfo = std::mem::transmute(slot(device, GET_DEVICE_INFO));
        let info = info(device);
        if info.is_null() {
            return "no device info".into();
        }
        let u16_at = |at: usize| u16::from_le_bytes([*info.add(at), *info.add(at + 1)]);
        let u32_at = |at: usize| {
            u32::from_le_bytes([
                *info.add(at),
                *info.add(at + 1),
                *info.add(at + 2),
                *info.add(at + 3),
            ])
        };
        format!(
            "vendor {:04x} product {:04x}, HID usage {:#x}/{:#x}, family {}, input kinds {:#x}",
            u16_at(4),
            u16_at(6),
            u16_at(12),
            u16_at(14),
            u32_at(96) as i32,
            u32_at(104)
        )
    }
}

/// GameInput's device callback: each device it lists, at the start and as they come and go.
unsafe extern "system" fn device_seen(
    _token: u64,
    _context: *mut c_void,
    device: *mut c_void,
    _timestamp: u64,
    current: u32,
    previous: u32,
) {
    if device.is_null() {
        return;
    }
    // SAFETY: GameInput passes a live device for the length of the call.
    let about = unsafe { describe(device) };
    diagnostics::line(format_args!(
        "mouse probe: device {device:p}: {about}; status {previous:#x} -> {current:#x}"
    ));
}

/// The function in slot `index` of a COM object's virtual table.
///
/// # Safety
/// `object` is a live COM object whose table has more than `index` slots.
unsafe fn slot(object: *mut c_void, index: usize) -> *const c_void {
    unsafe { (*(object as *const *const *const c_void)).add(index).read() }
}

/// # Safety
/// `object` is a live COM object holding a reference this call gives up.
unsafe fn release(object: *mut c_void) {
    unsafe {
        let release: Release = std::mem::transmute(slot(object, RELEASE));
        release(object);
    }
}

/// What the mouse did since the last reading.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Change {
    pub dx: i64,
    pub dy: i64,
    /// Bits as `BUTTONS` in the loop: left, right, middle, back, forward.
    pub buttons: u8,
    /// In the wheel's own units (120 a notch, as the Win32 wheel).
    pub wheel_x: i64,
    pub wheel_y: i64,
}

/// One mouse reading's totals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Totals {
    x: i64,
    y: i64,
    buttons: u8,
    wheel_x: i64,
    wheel_y: i64,
}

/// The change from `last` to `now`, or `None` when nothing changed. The first reading only sets
/// the start.
fn change(last: Option<Totals>, now: Totals) -> Option<Change> {
    let last = last?;
    let change = Change {
        dx: now.x.wrapping_sub(last.x),
        dy: now.y.wrapping_sub(last.y),
        buttons: now.buttons,
        wheel_x: now.wheel_x.wrapping_sub(last.wheel_x),
        wheel_y: now.wheel_y.wrapping_sub(last.wheel_y),
    };
    let moved = change.dx != 0 || change.dy != 0 || change.wheel_x != 0 || change.wheel_y != 0;
    (moved || now.buttons != last.buttons).then_some(change)
}

pub(super) struct Mouse {
    /// The `IGameInput` object, holding one reference.
    game_input: *mut c_void,
    version: u8,
    last: Option<Totals>,
    readings: u64,
    /// Build 32's probe: the last timestamp of each `PROBED` kind, and how many changes it logged.
    probe_seen: [u64; PROBED.len()],
    probe_logged: [u32; PROBED.len()],
    probe_started: bool,
}

impl Mouse {
    /// GameInput's mouse, if the console has GameInput; says in the log what happened.
    pub(super) fn open() -> Option<Self> {
        let result = Self::try_open();
        match &result {
            Ok(mouse) => diagnostics::line(format_args!(
                "mouse: GameInput version {} is ready; waiting for a mouse",
                mouse.version
            )),
            Err(why) => diagnostics::line(format_args!("mouse: no GameInput ({why})")),
        }
        result.ok()
    }

    fn try_open() -> Result<Self, String> {
        // SAFETY: loading a system DLL by name; GetProcAddress names a function GameInput.h
        // declares with this signature, and the objects are used as its header lays them out.
        unsafe {
            let module = LoadLibraryExW(w!("GameInput.dll"), None, LOAD_LIBRARY_FLAGS(0))
                .map_err(|e| format!("GameInput.dll: {e}"))?;
            let create = GetProcAddress(module, s!("GameInputCreate"))
                .ok_or("GameInput.dll has no GameInputCreate")?;
            let create: Create = std::mem::transmute(create);
            let mut object = null_mut();
            create(&mut object)
                .ok()
                .map_err(|e| format!("GameInputCreate: {e}"))?;
            if object.is_null() {
                return Err("GameInputCreate gave nothing".into());
            }
            let query: QueryInterface = std::mem::transmute(slot(object, QUERY_INTERFACE));
            for (version, iid) in [(0, IID_GAME_INPUT_V0), (1, IID_GAME_INPUT_V1)] {
                let mut typed = null_mut();
                if query(object, &iid, &mut typed).is_ok() && !typed.is_null() {
                    release(object);
                    return Ok(Self {
                        game_input: typed,
                        version,
                        last: None,
                        readings: 0,
                        probe_seen: [0; PROBED.len()],
                        probe_logged: [0; PROBED.len()],
                        probe_started: false,
                    });
                }
            }
            release(object);
            Err("GameInput answers to neither version 0 nor version 1".into())
        }
    }

    /// The change since the last call, from the newest mouse reading; `None` when there is no
    /// mouse or it didn't move.
    pub(super) fn poll(&mut self) -> Option<Change> {
        if self.version == 0 {
            self.probe();
        }
        let now = self.read()?;
        if self.last.is_none() {
            diagnostics::line(format_args!(
                "mouse: first reading from GameInput (position {}, {}, buttons {:#b}, wheel {})",
                now.x, now.y, now.buttons, now.wheel_y
            ));
        }
        let change = change(self.last, now);
        self.last = Some(now);
        if change.is_some() {
            self.readings += 1;
            if self.readings == 1 {
                diagnostics::line(format_args!("mouse: first movement or click: {change:?}"));
            }
        }
        change
    }

    /// Build 32: says in the log which devices GameInput lists and which kinds of reading
    /// change, so a mouse that never moves the pointer can be found (another kind, another
    /// device, or nothing at all).
    fn probe(&mut self) {
        // SAFETY: `game_input` is a live version 0 IGameInput; each reading, device and report
        // it returns is released here, and the callback only reads its device.
        unsafe {
            if !self.probe_started {
                self.probe_started = true;
                let register: RegisterDeviceCallback =
                    std::mem::transmute(slot(self.game_input, REGISTER_DEVICE_CALLBACK_V0));
                let mut token = 0u64;
                let result = register(
                    self.game_input,
                    null_mut(),
                    ALL_KINDS,
                    ANY_STATUS,
                    BLOCKING_ENUMERATION,
                    null_mut(),
                    device_seen,
                    &mut token,
                );
                diagnostics::line(format_args!(
                    "mouse probe: device list asked for: {}",
                    match result.ok() {
                        Ok(()) => "done (devices above, if any)".to_string(),
                        Err(e) => format!("failed: {e}"),
                    }
                ));
            }
            let current: GetCurrentReading =
                std::mem::transmute(slot(self.game_input, GET_CURRENT_READING));
            for (i, (kind, name)) in PROBED.iter().enumerate() {
                if self.probe_logged[i] >= PROBE_LOGS {
                    continue;
                }
                let mut reading = null_mut();
                if current(self.game_input, *kind, null_mut(), &mut reading).is_err()
                    || reading.is_null()
                {
                    continue;
                }
                let timestamp: GetTimestamp = std::mem::transmute(slot(reading, GET_TIMESTAMP_V0));
                let stamp = timestamp(reading);
                if stamp != self.probe_seen[i] {
                    self.probe_seen[i] = stamp;
                    self.probe_logged[i] += 1;
                    let get_device: GetDevice = std::mem::transmute(slot(reading, GET_DEVICE_V0));
                    let mut device = null_mut();
                    get_device(reading, &mut device);
                    let about = if device.is_null() {
                        "no device".to_string()
                    } else {
                        let about = describe(device);
                        release(device);
                        about
                    };
                    let mut raw = String::new();
                    if *kind == 0x1 {
                        let get_raw: GetRawReport =
                            std::mem::transmute(slot(reading, GET_RAW_REPORT_V0));
                        let mut report = null_mut();
                        if get_raw(reading, &mut report) != 0 && !report.is_null() {
                            let size: GetRawDataSize =
                                std::mem::transmute(slot(report, GET_RAW_DATA_SIZE));
                            let data: GetRawData = std::mem::transmute(slot(report, GET_RAW_DATA));
                            let mut bytes = vec![0u8; size(report).min(32)];
                            let n = data(report, bytes.len(), bytes.as_mut_ptr().cast());
                            bytes.truncate(n.min(bytes.len()));
                            raw = format!(", bytes {bytes:02x?}");
                            release(report);
                        }
                    }
                    diagnostics::line(format_args!(
                        "mouse probe: {name} reading at {stamp} from {about}{raw}"
                    ));
                }
                release(reading);
            }
        }
    }

    fn read(&mut self) -> Option<Totals> {
        // SAFETY: `game_input` is a live IGameInput of `version`; the reading it returns is
        // released here, and GetMouseState fills a state of that version's layout.
        unsafe {
            let current: GetCurrentReading =
                std::mem::transmute(slot(self.game_input, GET_CURRENT_READING));
            let mut reading = null_mut();
            if current(self.game_input, KIND_MOUSE, null_mut(), &mut reading).is_err()
                || reading.is_null()
            {
                return None;
            }
            let totals = if self.version == 0 {
                let get: GetMouseState = std::mem::transmute(slot(reading, GET_MOUSE_STATE_V0));
                let mut state = StateV0::default();
                (get(reading, (&mut state as *mut StateV0).cast()) != 0).then_some(Totals {
                    x: state.position_x,
                    y: state.position_y,
                    buttons: (state.buttons & 0x1f) as u8,
                    wheel_x: state.wheel_x,
                    wheel_y: state.wheel_y,
                })
            } else {
                let get: GetMouseState = std::mem::transmute(slot(reading, GET_MOUSE_STATE_V1));
                let mut state = StateV1::default();
                (get(reading, (&mut state as *mut StateV1).cast()) != 0).then_some(Totals {
                    x: state.position_x,
                    y: state.position_y,
                    buttons: (state.buttons & 0x1f) as u8,
                    wheel_x: state.wheel_x,
                    wheel_y: state.wheel_y,
                })
            };
            release(reading);
            totals
        }
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        // SAFETY: the reference `open` took.
        unsafe { release(self.game_input) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(x: i64, y: i64, buttons: u8, wheel_y: i64) -> Totals {
        Totals {
            x,
            y,
            buttons,
            wheel_x: 0,
            wheel_y,
        }
    }

    #[test]
    fn the_first_reading_only_sets_the_start() {
        assert_eq!(change(None, totals(500, -20, 1, 240)), None);
    }

    #[test]
    fn a_change_is_the_difference_from_the_last_reading() {
        let change = change(Some(totals(10, 10, 0, 0)), totals(13, 5, 0b10, -120));
        assert_eq!(
            change,
            Some(Change {
                dx: 3,
                dy: -5,
                buttons: 0b10,
                wheel_x: 0,
                wheel_y: -120
            })
        );
    }

    #[test]
    fn a_reading_that_changes_nothing_is_no_change() {
        assert_eq!(change(Some(totals(7, 7, 1, 0)), totals(7, 7, 1, 0)), None);
    }
}
