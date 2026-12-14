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
        let now = self.read()?;
        if self.last.is_none() {
            diagnostics::line(format_args!(
                "mouse: first reading from GameInput (buttons {:#b}, wheel {})",
                now.buttons, now.wheel_y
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
