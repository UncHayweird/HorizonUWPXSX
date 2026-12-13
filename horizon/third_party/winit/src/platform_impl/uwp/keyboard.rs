//! Keys: scan codes to physical keys, virtual-key codes to logical keys.
//!
//! CoreWindow's `KeyDown`/`KeyUp` give a virtual-key code (`Windows.System.VirtualKey`, the same
//! numbers as Win32's VK_ codes) and the key's scan code (PC set 1; extended keys carry the 0xE0
//! prefix, written here as 0xE0xx).

use std::sync::atomic::AtomicBool;

use smol_str::SmolStr;

use crate::keyboard::{Key, KeyCode, KeyLocation, NamedKey, NativeKey, NativeKeyCode, PhysicalKey};

/// Scan codes (set 1, 0xE0xx for extended keys) and the key in that position on a US layout.
const SCANCODES: &[(u32, KeyCode)] = &[
    (0x0001, KeyCode::Escape),
    (0x0002, KeyCode::Digit1),
    (0x0003, KeyCode::Digit2),
    (0x0004, KeyCode::Digit3),
    (0x0005, KeyCode::Digit4),
    (0x0006, KeyCode::Digit5),
    (0x0007, KeyCode::Digit6),
    (0x0008, KeyCode::Digit7),
    (0x0009, KeyCode::Digit8),
    (0x000A, KeyCode::Digit9),
    (0x000B, KeyCode::Digit0),
    (0x000C, KeyCode::Minus),
    (0x000D, KeyCode::Equal),
    (0x000E, KeyCode::Backspace),
    (0x000F, KeyCode::Tab),
    (0x0010, KeyCode::KeyQ),
    (0x0011, KeyCode::KeyW),
    (0x0012, KeyCode::KeyE),
    (0x0013, KeyCode::KeyR),
    (0x0014, KeyCode::KeyT),
    (0x0015, KeyCode::KeyY),
    (0x0016, KeyCode::KeyU),
    (0x0017, KeyCode::KeyI),
    (0x0018, KeyCode::KeyO),
    (0x0019, KeyCode::KeyP),
    (0x001A, KeyCode::BracketLeft),
    (0x001B, KeyCode::BracketRight),
    (0x001C, KeyCode::Enter),
    (0x001D, KeyCode::ControlLeft),
    (0x001E, KeyCode::KeyA),
    (0x001F, KeyCode::KeyS),
    (0x0020, KeyCode::KeyD),
    (0x0021, KeyCode::KeyF),
    (0x0022, KeyCode::KeyG),
    (0x0023, KeyCode::KeyH),
    (0x0024, KeyCode::KeyJ),
    (0x0025, KeyCode::KeyK),
    (0x0026, KeyCode::KeyL),
    (0x0027, KeyCode::Semicolon),
    (0x0028, KeyCode::Quote),
    (0x0029, KeyCode::Backquote),
    (0x002A, KeyCode::ShiftLeft),
    (0x002B, KeyCode::Backslash),
    (0x002C, KeyCode::KeyZ),
    (0x002D, KeyCode::KeyX),
    (0x002E, KeyCode::KeyC),
    (0x002F, KeyCode::KeyV),
    (0x0030, KeyCode::KeyB),
    (0x0031, KeyCode::KeyN),
    (0x0032, KeyCode::KeyM),
    (0x0033, KeyCode::Comma),
    (0x0034, KeyCode::Period),
    (0x0035, KeyCode::Slash),
    (0x0036, KeyCode::ShiftRight),
    (0x0037, KeyCode::NumpadMultiply),
    (0x0038, KeyCode::AltLeft),
    (0x0039, KeyCode::Space),
    (0x003A, KeyCode::CapsLock),
    (0x003B, KeyCode::F1),
    (0x003C, KeyCode::F2),
    (0x003D, KeyCode::F3),
    (0x003E, KeyCode::F4),
    (0x003F, KeyCode::F5),
    (0x0040, KeyCode::F6),
    (0x0041, KeyCode::F7),
    (0x0042, KeyCode::F8),
    (0x0043, KeyCode::F9),
    (0x0044, KeyCode::F10),
    // Pause sends 0x45 without the extended flag, and Num Lock with it.
    (0x0045, KeyCode::Pause),
    (0x0046, KeyCode::ScrollLock),
    (0x0047, KeyCode::Numpad7),
    (0x0048, KeyCode::Numpad8),
    (0x0049, KeyCode::Numpad9),
    (0x004A, KeyCode::NumpadSubtract),
    (0x004B, KeyCode::Numpad4),
    (0x004C, KeyCode::Numpad5),
    (0x004D, KeyCode::Numpad6),
    (0x004E, KeyCode::NumpadAdd),
    (0x004F, KeyCode::Numpad1),
    (0x0050, KeyCode::Numpad2),
    (0x0051, KeyCode::Numpad3),
    (0x0052, KeyCode::Numpad0),
    (0x0053, KeyCode::NumpadDecimal),
    (0x0056, KeyCode::IntlBackslash),
    (0x0057, KeyCode::F11),
    (0x0058, KeyCode::F12),
    (0x0059, KeyCode::NumpadEqual),
    (0x0064, KeyCode::F13),
    (0x0065, KeyCode::F14),
    (0x0066, KeyCode::F15),
    (0x0067, KeyCode::F16),
    (0x0068, KeyCode::F17),
    (0x0069, KeyCode::F18),
    (0x006A, KeyCode::F19),
    (0x006B, KeyCode::F20),
    (0x006C, KeyCode::F21),
    (0x006D, KeyCode::F22),
    (0x006E, KeyCode::F23),
    (0x0070, KeyCode::KanaMode),
    (0x0073, KeyCode::IntlRo),
    (0x0076, KeyCode::F24),
    (0x0079, KeyCode::Convert),
    (0x007B, KeyCode::NonConvert),
    (0x007D, KeyCode::IntlYen),
    (0x007E, KeyCode::NumpadComma),
    (0xE010, KeyCode::MediaTrackPrevious),
    (0xE019, KeyCode::MediaTrackNext),
    (0xE01C, KeyCode::NumpadEnter),
    (0xE01D, KeyCode::ControlRight),
    (0xE020, KeyCode::AudioVolumeMute),
    (0xE022, KeyCode::MediaPlayPause),
    (0xE024, KeyCode::MediaStop),
    (0xE02E, KeyCode::AudioVolumeDown),
    (0xE030, KeyCode::AudioVolumeUp),
    (0xE035, KeyCode::NumpadDivide),
    (0xE037, KeyCode::PrintScreen),
    (0xE038, KeyCode::AltRight),
    (0xE045, KeyCode::NumLock),
    (0xE047, KeyCode::Home),
    (0xE048, KeyCode::ArrowUp),
    (0xE049, KeyCode::PageUp),
    (0xE04B, KeyCode::ArrowLeft),
    (0xE04D, KeyCode::ArrowRight),
    (0xE04F, KeyCode::End),
    (0xE050, KeyCode::ArrowDown),
    (0xE051, KeyCode::PageDown),
    (0xE052, KeyCode::Insert),
    (0xE053, KeyCode::Delete),
    (0xE05B, KeyCode::SuperLeft),
    (0xE05C, KeyCode::SuperRight),
    (0xE05D, KeyCode::ContextMenu),
];

pub(crate) fn scancode_to_physicalkey(scancode: u32) -> PhysicalKey {
    SCANCODES
        .iter()
        .find(|(code, _)| *code == scancode)
        .map(|&(_, key)| PhysicalKey::Code(key))
        .unwrap_or(PhysicalKey::Unidentified(NativeKeyCode::Windows(scancode as u16)))
}

pub(crate) fn physicalkey_to_scancode(physical_key: PhysicalKey) -> Option<u32> {
    match physical_key {
        PhysicalKey::Code(key) => {
            SCANCODES.iter().find(|(_, k)| *k == key).map(|&(code, _)| code)
        },
        PhysicalKey::Unidentified(NativeKeyCode::Windows(code)) => Some(code as u32),
        PhysicalKey::Unidentified(_) => None,
    }
}

/// The scan code CoreWindow reports, as the table writes it.
pub(crate) fn scancode(raw: u32, extended: bool) -> u32 {
    if extended {
        0xE000 | (raw & 0xFF)
    } else {
        raw & 0xFF
    }
}

/// Virtual keys that a gamepad or remote sends for UI navigation (VK_NAVIGATION_*, VK_GAMEPAD_*).
/// The game reads the controller itself (Windows.Gaming.Input), so these aren't keyboard input,
/// unless [`CONTROLLER_AS_KEYS`] is on.
pub(crate) fn is_navigation_key(vk: i32) -> bool {
    (136..=143).contains(&vk) || (195..=218).contains(&vk)
}

/// Whether the controller's navigation keys reach the app as keyboard keys
/// ([`controller_key`]); `winit::platform::windows::set_controller_as_keys`.
pub(crate) static CONTROLLER_AS_KEYS: AtomicBool = AtomicBool::new(false);

/// The keyboard key a controller's key stands for while [`CONTROLLER_AS_KEYS`] is on: A is
/// Enter, B is Escape, the D-pad and the left stick are the arrow keys (VK_GAMEPAD_*). The
/// system repeats the stick's and the D-pad's keys while they are held.
pub(crate) fn controller_key(vk: i32) -> Option<(KeyCode, NamedKey)> {
    Some(match vk {
        195 => (KeyCode::Enter, NamedKey::Enter),
        196 => (KeyCode::Escape, NamedKey::Escape),
        203 | 211 => (KeyCode::ArrowUp, NamedKey::ArrowUp),
        204 | 212 => (KeyCode::ArrowDown, NamedKey::ArrowDown),
        205 | 214 => (KeyCode::ArrowLeft, NamedKey::ArrowLeft),
        206 | 213 => (KeyCode::ArrowRight, NamedKey::ArrowRight),
        _ => return None,
    })
}

/// The logical key for keys that don't type text, and where the key is.
pub(crate) fn named_key(vk: i32, physical: PhysicalKey) -> Option<NamedKey> {
    let named = match vk {
        0x08 => NamedKey::Backspace,
        0x09 => NamedKey::Tab,
        0x0C => NamedKey::Clear,
        0x0D => NamedKey::Enter,
        0x10 | 0xA0 | 0xA1 => NamedKey::Shift,
        0x11 | 0xA2 | 0xA3 => NamedKey::Control,
        0x12 | 0xA4 | 0xA5 => NamedKey::Alt,
        0x13 => NamedKey::Pause,
        0x14 => NamedKey::CapsLock,
        0x1B => NamedKey::Escape,
        0x20 => NamedKey::Space,
        0x21 => NamedKey::PageUp,
        0x22 => NamedKey::PageDown,
        0x23 => NamedKey::End,
        0x24 => NamedKey::Home,
        0x25 => NamedKey::ArrowLeft,
        0x26 => NamedKey::ArrowUp,
        0x27 => NamedKey::ArrowRight,
        0x28 => NamedKey::ArrowDown,
        0x2C => NamedKey::PrintScreen,
        0x2D => NamedKey::Insert,
        0x2E => NamedKey::Delete,
        0x5B | 0x5C => NamedKey::Super,
        0x5D => NamedKey::ContextMenu,
        0x70..=0x87 => return f_key(vk - 0x70),
        0x90 => NamedKey::NumLock,
        0x91 => NamedKey::ScrollLock,
        0xA6 => NamedKey::BrowserBack,
        0xA7 => NamedKey::BrowserForward,
        0xAD => NamedKey::AudioVolumeMute,
        0xAE => NamedKey::AudioVolumeDown,
        0xAF => NamedKey::AudioVolumeUp,
        0xB0 => NamedKey::MediaTrackNext,
        0xB1 => NamedKey::MediaTrackPrevious,
        0xB2 => NamedKey::MediaStop,
        0xB3 => NamedKey::MediaPlayPause,
        _ => return None,
    };
    // Numpad keys with Num Lock off arrive as navigation keys; keep them named either way.
    let _ = physical;
    Some(named)
}

fn f_key(index: i32) -> Option<NamedKey> {
    const KEYS: [NamedKey; 24] = [
        NamedKey::F1,
        NamedKey::F2,
        NamedKey::F3,
        NamedKey::F4,
        NamedKey::F5,
        NamedKey::F6,
        NamedKey::F7,
        NamedKey::F8,
        NamedKey::F9,
        NamedKey::F10,
        NamedKey::F11,
        NamedKey::F12,
        NamedKey::F13,
        NamedKey::F14,
        NamedKey::F15,
        NamedKey::F16,
        NamedKey::F17,
        NamedKey::F18,
        NamedKey::F19,
        NamedKey::F20,
        NamedKey::F21,
        NamedKey::F22,
        NamedKey::F23,
        NamedKey::F24,
    ];
    KEYS.get(index as usize).copied()
}

/// The character a key gives without modifiers, for keys whose virtual-key code says it
/// (letters and digits; other keys depend on the layout, and get their text from the
/// `CharacterReceived` that follows).
pub(crate) fn unmodified_character(vk: i32) -> Option<SmolStr> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => {
            let c = (vk as u8 as char).to_ascii_lowercase();
            Some(SmolStr::new(c.encode_utf8(&mut [0; 4])))
        },
        0x60..=0x69 => {
            let c = (b'0' + (vk - 0x60) as u8) as char;
            Some(SmolStr::new(c.encode_utf8(&mut [0; 4])))
        },
        _ => None,
    }
}

pub(crate) fn location(physical: PhysicalKey, vk: i32) -> KeyLocation {
    match physical {
        PhysicalKey::Code(
            KeyCode::ShiftLeft | KeyCode::ControlLeft | KeyCode::AltLeft | KeyCode::SuperLeft,
        ) => KeyLocation::Left,
        PhysicalKey::Code(
            KeyCode::ShiftRight | KeyCode::ControlRight | KeyCode::AltRight | KeyCode::SuperRight,
        ) => KeyLocation::Right,
        PhysicalKey::Code(
            KeyCode::Numpad0
            | KeyCode::Numpad1
            | KeyCode::Numpad2
            | KeyCode::Numpad3
            | KeyCode::Numpad4
            | KeyCode::Numpad5
            | KeyCode::Numpad6
            | KeyCode::Numpad7
            | KeyCode::Numpad8
            | KeyCode::Numpad9
            | KeyCode::NumpadAdd
            | KeyCode::NumpadSubtract
            | KeyCode::NumpadMultiply
            | KeyCode::NumpadDivide
            | KeyCode::NumpadDecimal
            | KeyCode::NumpadEnter
            | KeyCode::NumpadEqual
            | KeyCode::NumpadComma,
        ) => KeyLocation::Numpad,
        _ if (0x60..=0x6F).contains(&vk) => KeyLocation::Numpad,
        _ => KeyLocation::Standard,
    }
}

/// The logical key when neither a name nor any text is known.
pub(crate) fn unidentified(vk: i32) -> Key {
    Key::Unidentified(NativeKey::Windows(vk as u16))
}
