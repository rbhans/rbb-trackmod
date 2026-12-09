//! Thin macOS FFI: a global event tap (keys, modifiers, the pointer), key presses for the
//! numpad, and holding the pointer still while a widget has the trackpad.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::thread;
use std::time::Duration;

type CFTypeRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

const K_CG_HID_EVENT_TAP: u32 = 0;
const K_CG_SESSION_EVENT_TAP: u32 = 1;
const K_CG_HEAD_INSERT: u32 = 0;
const K_CG_TAP_DEFAULT: u32 = 0;
/// A source with its own modifier state, so held hotkey modifiers don't join typed keys.
const K_CG_SOURCE_PRIVATE: i32 = -1;

const EV_LEFT_DOWN: u32 = 1;
const EV_LEFT_UP: u32 = 2;
const EV_MOUSE_MOVED: u32 = 5;
const EV_LEFT_DRAGGED: u32 = 6;
const EV_KEY_DOWN: u32 = 10;
const EV_KEY_UP: u32 = 11;
const EV_FLAGS_CHANGED: u32 = 12;
const EV_TAP_DISABLED_TIMEOUT: u32 = 0xFFFF_FFFE;
const EV_TAP_DISABLED_USER: u32 = 0xFFFF_FFFF;
/// Every other pointer and gesture event: right and other buttons, scrolling, pinches, swipes.
const OTHER_POINTER: [u32; 15] = [3, 4, 7, 22, 25, 26, 27, 18, 19, 20, 29, 30, 31, 32, 34];

const FIELD_AUTOREPEAT: u32 = 8;
const FIELD_KEYCODE: u32 = 9;
const FIELD_USER_DATA: u32 = 42;

pub const FLAG_SHIFT: u64 = 0x0002_0000;
pub const FLAG_CTRL: u64 = 0x0004_0000;
pub const FLAG_ALT: u64 = 0x0008_0000;
pub const FLAG_CMD: u64 = 0x0010_0000;
pub const FLAG_FN: u64 = 0x0080_0000;
/// Modifiers a hotkey with a key can use. Fn is left out: arrow and function keys set it.
pub const KEY_MODS: u64 = FLAG_SHIFT | FLAG_CTRL | FLAG_ALT | FLAG_CMD;
/// Modifiers a hotkey made only of modifiers can use.
pub const CHORD_MODS: u64 = KEY_MODS | FLAG_FN;
const FLAG_NUMPAD: u64 = 0x0020_0000;
/// The "non-coalesced" bit a real keyboard sets on every event.
const BASE_FLAGS: u64 = 0x100;

/// Tag placed on events we synthesize so our own tap knows them: "TRKM" in the high half of
/// the event's user data, and what the key should arrive as in the low half (`Stroke::tag`).
const OUR_MAGIC: i64 = 0x5452_4B4D;
const TAG_SHIFT: i64 = 1 << 24;
const TAG_KEYPAD: i64 = 1 << 25;
const TAG_CTRL: i64 = 1 << 26;
const TAG_ALT: i64 = 1 << 27;
const TAG_CMD: i64 = 1 << 28;
/// Each modifier a key press can be sent with, and its bit in the event tag.
const TAG_MODS: [(u64, i64); 4] = [(FLAG_SHIFT, TAG_SHIFT), (FLAG_CTRL, TAG_CTRL), (FLAG_ALT, TAG_ALT), (FLAG_CMD, TAG_CMD)];

pub const KEY_ESC: u16 = 53;

type TapCallback = extern "C" fn(proxy: *mut c_void, ty: u32, event: CFTypeRef, user: *mut c_void) -> CFTypeRef;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(tap: u32, place: u32, options: u32, events_of_interest: u64, callback: TapCallback, user_info: *mut c_void) -> CFTypeRef;
    fn CGEventTapEnable(tap: CFTypeRef, enable: bool);
    fn CGEventGetIntegerValueField(event: CFTypeRef, field: u32) -> i64;
    fn CGEventSetIntegerValueField(event: CFTypeRef, field: u32, value: i64);
    fn CGEventGetFlags(event: CFTypeRef) -> u64;
    fn CGEventSetFlags(event: CFTypeRef, flags: u64);
    fn CGEventGetLocation(event: CFTypeRef) -> CGPoint;
    fn CGEventCreate(src: CFTypeRef) -> CFTypeRef;
    fn CGEventSourceCreate(state: i32) -> CFTypeRef;
    fn CGEventCreateKeyboardEvent(src: CFTypeRef, keycode: u16, down: bool) -> CFTypeRef;
    fn CGEventKeyboardSetUnicodeString(event: CFTypeRef, len: usize, s: *const u16);
    fn CGEventPost(tap: u32, event: CFTypeRef);
    fn CGPreflightPostEventAccess() -> bool;
    fn CGRequestPostEventAccess() -> bool;
    fn CGWarpMouseCursorPosition(point: CGPoint) -> i32;
    fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    fn AXIsProcessTrusted() -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: CFTypeRef;
    fn CFMachPortCreateRunLoopSource(alloc: CFTypeRef, port: CFTypeRef, order: isize) -> CFTypeRef;
    fn CFRunLoopGetCurrent() -> CFTypeRef;
    fn CFRunLoopAddSource(rl: CFTypeRef, src: CFTypeRef, mode: CFTypeRef);
    fn CFRunLoopRun();
    fn CFRelease(cf: CFTypeRef);
}

pub fn has_permission() -> bool {
    unsafe { AXIsProcessTrusted() || CGPreflightPostEventAccess() }
}

/// Shows the system "allow accessibility" prompt (once per launch at most).
pub fn request_permission() {
    unsafe {
        CGRequestPostEventAccess();
    }
}

pub fn open_accessibility_settings() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

// ---------------------------------------------------------------------------
// Event tap
// ---------------------------------------------------------------------------

/// What the tap saw. Modifiers are `CHORD_MODS` bits.
#[derive(Clone, Copy, Debug)]
pub enum Ev {
    KeyDown { code: u16, mods: u64, repeat: bool },
    KeyUp { code: u16 },
    /// A modifier went down or up; `mods` is what is held now.
    Mods { mods: u64 },
    /// The pointer moved (with or without the button down); where it is now.
    Move { x: f64, y: f64 },
    /// The trackpad was clicked (or tapped, with tap to click).
    Click,
    Release,
    /// Any other pointer or gesture event.
    OtherPointer,
}

static TAP_PORT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static TAP_RUNNING: AtomicBool = AtomicBool::new(false);
/// Returns true to swallow the event, so it never reaches the focused app.
type Handler = Box<dyn Fn(Ev) -> bool + Send + Sync>;
static HANDLER: std::sync::OnceLock<Handler> = std::sync::OnceLock::new();

pub fn tap_running() -> bool {
    TAP_RUNNING.load(Ordering::Relaxed)
}

extern "C" fn tap_cb(_p: *mut c_void, ty: u32, event: CFTypeRef, _u: *mut c_void) -> CFTypeRef {
    unsafe {
        if ty == EV_TAP_DISABLED_TIMEOUT || ty == EV_TAP_DISABLED_USER {
            let port = TAP_PORT.load(Ordering::Relaxed);
            if !port.is_null() {
                CGEventTapEnable(port, true);
            }
            return event;
        }
        let tag = CGEventGetIntegerValueField(event, FIELD_USER_DATA);
        if tag >> 32 == OUR_MAGIC {
            // One of our own key presses on its way to the focused app. The hotkey's modifiers
            // are usually still held, and macOS may have added them to the event; put back
            // exactly what the key was sent as, so "5" arrives as 5 and not as Ctrl-Option-5.
            let k = Stroke::from_tag(tag);
            CGEventSetFlags(event, k.flags());
            k.set_text(event);
            return event;
        }
        let ev = match ty {
            EV_KEY_DOWN => Ev::KeyDown {
                code: CGEventGetIntegerValueField(event, FIELD_KEYCODE) as u16,
                mods: CGEventGetFlags(event) & CHORD_MODS,
                repeat: CGEventGetIntegerValueField(event, FIELD_AUTOREPEAT) != 0,
            },
            EV_KEY_UP => Ev::KeyUp { code: CGEventGetIntegerValueField(event, FIELD_KEYCODE) as u16 },
            EV_FLAGS_CHANGED => Ev::Mods { mods: CGEventGetFlags(event) & CHORD_MODS },
            EV_MOUSE_MOVED | EV_LEFT_DRAGGED => {
                let p = CGEventGetLocation(event);
                Ev::Move { x: p.x, y: p.y }
            }
            EV_LEFT_DOWN => Ev::Click,
            EV_LEFT_UP => Ev::Release,
            _ => Ev::OtherPointer,
        };
        match HANDLER.get() {
            Some(h) if h(ev) => std::ptr::null_mut(),
            _ => event,
        }
    }
}

/// Starts the global listener on a background thread. Retries until accessibility permission
/// is granted. `handler` runs for every key and pointer event on the system; it must be fast.
pub fn start_listener(handler: impl Fn(Ev) -> bool + Send + Sync + 'static) {
    let _ = HANDLER.set(Box::new(handler));
    thread::spawn(|| unsafe {
        let mut mask = 0u64;
        for ty in [EV_KEY_DOWN, EV_KEY_UP, EV_FLAGS_CHANGED, EV_MOUSE_MOVED, EV_LEFT_DRAGGED, EV_LEFT_DOWN, EV_LEFT_UP] {
            mask |= 1u64 << ty;
        }
        for ty in OTHER_POINTER {
            mask |= 1u64 << ty;
        }
        let port = loop {
            let p = CGEventTapCreate(K_CG_SESSION_EVENT_TAP, K_CG_HEAD_INSERT, K_CG_TAP_DEFAULT, mask, tap_cb, std::ptr::null_mut());
            if !p.is_null() {
                break p;
            }
            thread::sleep(Duration::from_secs(2));
        };
        TAP_PORT.store(port, Ordering::Relaxed);
        let src = CFMachPortCreateRunLoopSource(std::ptr::null_mut(), port, 0);
        CFRunLoopAddSource(CFRunLoopGetCurrent(), src, kCFRunLoopCommonModes);
        CGEventTapEnable(port, true);
        TAP_RUNNING.store(true, Ordering::Relaxed);
        CFRunLoopRun();
    });
}

// ---------------------------------------------------------------------------
// The pointer
// ---------------------------------------------------------------------------

/// Where the pointer is, in screen points from the top left of the main display.
pub fn pointer() -> (f64, f64) {
    unsafe {
        let ev = CGEventCreate(std::ptr::null_mut());
        if ev.is_null() {
            return (0.0, 0.0);
        }
        let p = CGEventGetLocation(ev);
        CFRelease(ev);
        (p.x, p.y)
    }
}

/// Stops (or resumes) finger movement moving the pointer.
pub fn hold_pointer(hold: bool) {
    unsafe {
        CGAssociateMouseAndMouseCursorPosition(u32::from(!hold));
    }
}

/// Puts the pointer back at `at`, for when `hold_pointer` didn't keep it there. Reconnecting
/// the pointer straight after ends the quarter second in which macOS drops clicks after a warp.
pub fn put_pointer(at: (f64, f64)) {
    unsafe {
        CGWarpMouseCursorPosition(CGPoint { x: at.0, y: at.1 });
        CGAssociateMouseAndMouseCursorPosition(1);
    }
}

// ---------------------------------------------------------------------------
// Typing
// ---------------------------------------------------------------------------

/// A key press to make: the virtual key code, the modifiers it is sent with (`KEY_MODS`),
/// whether the key is on the number pad, and the character it types (for apps that read the
/// event's text).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub code: u16,
    pub mods: u64,
    pub keypad: bool,
    pub ch: Option<char>,
}

impl Stroke {
    /// The modifier flags the key arrives with: its own modifiers and the number pad mark,
    /// never whatever is held on the keyboard.
    fn flags(&self) -> u64 {
        BASE_FLAGS | (self.mods & KEY_MODS) | if self.keypad { FLAG_NUMPAD } else { 0 }
    }

    /// This key press as an event's user data.
    fn tag(&self) -> i64 {
        let mods = TAG_MODS.iter().filter(|(f, _)| self.mods & f != 0).fold(0, |acc, (_, t)| acc | t);
        (OUR_MAGIC << 32) | mods | if self.keypad { TAG_KEYPAD } else { 0 } | self.ch.map_or(0, |c| c as i64)
    }

    /// The key press an event's user data describes (the key code stays on the event).
    fn from_tag(tag: i64) -> Stroke {
        let ch = char::from_u32((tag & 0x1F_FFFF) as u32).filter(|c| *c != '\0');
        let mods = TAG_MODS.iter().filter(|(_, t)| tag & t != 0).fold(0, |acc, (f, _)| acc | f);
        Stroke { code: 0, mods, keypad: tag & TAG_KEYPAD != 0, ch }
    }

    /// Writes the character the key types onto the event, for apps that read the event's text.
    unsafe fn set_text(&self, event: CFTypeRef) {
        if let Some(c) = self.ch {
            let mut buf = [0u16; 2];
            let utf16 = c.encode_utf16(&mut buf);
            unsafe { CGEventKeyboardSetUnicodeString(event, utf16.len(), utf16.as_ptr()) };
        }
    }
}

/// Presses and releases one key in the focused app.
pub fn press(k: Stroke) {
    unsafe {
        let src = CGEventSourceCreate(K_CG_SOURCE_PRIVATE);
        for down in [true, false] {
            let ev = CGEventCreateKeyboardEvent(src, k.code, down);
            if ev.is_null() {
                continue;
            }
            CGEventSetFlags(ev, k.flags());
            k.set_text(ev);
            CGEventSetIntegerValueField(ev, FIELD_USER_DATA, k.tag());
            CGEventPost(K_CG_HID_EVENT_TAP, ev);
            CFRelease(ev);
        }
        if !src.is_null() {
            CFRelease(src);
        }
    }
}

/// Types text into the focused app, one character at a time. A new line presses Return and a
/// tab presses Tab. Call it off the listener threads: it paces itself.
pub fn type_text(text: &str) {
    for c in text.chars() {
        let k = match c {
            '\n' => Stroke { code: 36, mods: 0, keypad: false, ch: None },
            '\t' => Stroke { code: 48, mods: 0, keypad: false, ch: None },
            '\r' => continue,
            // The key code hardly matters: the character rides on the event.
            c => Stroke { code: 0, mods: 0, keypad: false, ch: Some(c) },
        };
        press(k);
        thread::sleep(Duration::from_millis(4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_press_survives_the_trip_through_the_event_tag() {
        for k in [
            Stroke { code: 0, mods: 0, keypad: true, ch: Some('5') },
            Stroke { code: 0, mods: FLAG_SHIFT, keypad: false, ch: Some('+') },
            Stroke { code: 0, mods: FLAG_CMD | FLAG_ALT, keypad: false, ch: None },
            Stroke { code: 0, mods: KEY_MODS, keypad: false, ch: Some('é') },
        ] {
            assert_eq!(Stroke::from_tag(k.tag()), k);
            assert_eq!(k.tag() >> 32, OUR_MAGIC);
        }
    }

    #[test]
    fn typed_keys_never_carry_the_hotkey_modifiers() {
        let five = Stroke { code: 87, mods: 0, keypad: true, ch: Some('5') };
        assert_eq!(five.flags() & (FLAG_CTRL | FLAG_ALT | FLAG_CMD | FLAG_FN | FLAG_SHIFT), 0);
        let plus = Stroke { code: 24, mods: FLAG_SHIFT, keypad: false, ch: Some('+') };
        assert_eq!(plus.flags() & CHORD_MODS, FLAG_SHIFT);
        let copy = Stroke { code: 8, mods: FLAG_CMD, keypad: false, ch: None };
        assert_eq!(copy.flags() & CHORD_MODS, FLAG_CMD);
    }
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

pub fn key_name(code: u16) -> String {
    const LETTERS: [(u16, char); 26] = [
        (0, 'A'), (1, 'S'), (2, 'D'), (3, 'F'), (4, 'H'), (5, 'G'), (6, 'Z'), (7, 'X'), (8, 'C'), (9, 'V'), (11, 'B'),
        (12, 'Q'), (13, 'W'), (14, 'E'), (15, 'R'), (16, 'Y'), (17, 'T'), (31, 'O'), (32, 'U'), (34, 'I'), (35, 'P'),
        (37, 'L'), (38, 'J'), (40, 'K'), (45, 'N'), (46, 'M'),
    ];
    const SYMBOLS: [(u16, char); 21] = [
        (18, '1'), (19, '2'), (20, '3'), (21, '4'), (23, '5'), (22, '6'), (26, '7'), (28, '8'), (25, '9'), (29, '0'),
        (27, '-'), (24, '='), (33, '['), (30, ']'), (42, '\\'), (41, ';'), (39, '\''), (43, ','), (47, '.'), (44, '/'), (50, '`'),
    ];
    let named = match code {
        36 => "Return", 48 => "Tab", 49 => "Space", 51 => "Delete", 53 => "Esc",
        122 => "F1", 120 => "F2", 99 => "F3", 118 => "F4", 96 => "F5", 97 => "F6",
        98 => "F7", 100 => "F8", 101 => "F9", 109 => "F10", 103 => "F11", 111 => "F12",
        105 => "F13", 107 => "F14", 113 => "F15", 106 => "F16", 64 => "F17",
        79 => "F18", 80 => "F19", 90 => "F20",
        123 => "←", 124 => "→", 125 => "↓", 126 => "↑",
        115 => "Home", 119 => "End", 116 => "PgUp", 121 => "PgDn", 117 => "Fwd Del",
        _ => "",
    };
    if !named.is_empty() {
        return named.into();
    }
    LETTERS.iter().chain(SYMBOLS.iter()).find(|(k, _)| *k == code).map_or_else(|| format!("Key {code}"), |(_, c)| c.to_string())
}

/// A hotkey as the menu bar writes it: modifiers, then the key if there is one.
pub fn hotkey_label(code: Option<u16>, mods: u64) -> String {
    let mut s = String::new();
    if mods & FLAG_FN != 0 { s.push_str("fn"); }
    if mods & FLAG_CTRL != 0 { s.push('⌃'); }
    if mods & FLAG_ALT != 0 { s.push('⌥'); }
    if mods & FLAG_SHIFT != 0 { s.push('⇧'); }
    if mods & FLAG_CMD != 0 { s.push('⌘'); }
    match code {
        Some(code) => s + &key_name(code),
        None => s,
    }
}
