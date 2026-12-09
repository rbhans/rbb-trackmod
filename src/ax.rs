//! Moving the focused window through the Accessibility API, and the usable area of each
//! screen (inside the menu bar and the Dock) from AppKit.
//!
//! Everything here runs on the main thread: AppKit requires it for screens, and an app that
//! is slow to answer then stalls only this app's window, never the trackpad or key listeners.

use std::ffi::{CStr, c_char, c_void};

type CFTypeRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct CGSize {
    w: f64,
    h: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

const AX_VALUE_POINT: u32 = 1;
const AX_VALUE_SIZE: u32 = 2;
const UTF8: u32 = 0x0800_0100;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateSystemWide() -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(element: CFTypeRef, attribute: CFTypeRef, value: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(element: CFTypeRef, attribute: CFTypeRef, value: CFTypeRef) -> i32;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> CFTypeRef;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(alloc: CFTypeRef, s: *const c_char, encoding: u32) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
}

/// Sends a message that takes no arguments and returns an object or a number.
unsafe fn send<R>(obj: *mut c_void, sel: &CStr) -> R {
    unsafe {
        let f: extern "C" fn(*mut c_void, *mut c_void) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        f(obj, sel_registerName(sel.as_ptr()))
    }
}

/// Sends a message that returns a rectangle. Intel Macs return large structs another way.
unsafe fn send_rect(obj: *mut c_void, sel: &CStr) -> CGRect {
    unsafe {
        #[cfg(target_arch = "x86_64")]
        {
            let f: extern "C" fn(*mut CGRect, *mut c_void, *mut c_void) = std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
            let mut r = CGRect::default();
            f(&mut r, obj, sel_registerName(sel.as_ptr()));
            r
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            send::<CGRect>(obj, sel)
        }
    }
}

/// The bundle paths of the apps running now. Main thread only.
pub fn running_app_paths() -> Vec<String> {
    unsafe {
        let class = objc_getClass(c"NSWorkspace".as_ptr());
        if class.is_null() {
            return Vec::new();
        }
        let ws: *mut c_void = send(class, c"sharedWorkspace");
        let list: *mut c_void = if ws.is_null() { std::ptr::null_mut() } else { send(ws, c"runningApplications") };
        if list.is_null() {
            return Vec::new();
        }
        let count: usize = send(list, c"count");
        let at: extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let item = sel_registerName(c"objectAtIndex:".as_ptr());
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let app = at(list, item, i);
            let url: *mut c_void = if app.is_null() { std::ptr::null_mut() } else { send(app, c"bundleURL") };
            let path: *mut c_void = if url.is_null() { std::ptr::null_mut() } else { send(url, c"path") };
            let utf8: *const c_char = if path.is_null() { std::ptr::null() } else { send(path, c"UTF8String") };
            if !utf8.is_null() {
                out.push(CStr::from_ptr(utf8).to_string_lossy().into_owned());
            }
        }
        out
    }
}

/// A rectangle in screen points from the top left of the main display: x, y, width, height.
pub type Rect = [f64; 4];

/// Each screen's full frame and usable area. Main thread only.
fn screens() -> Vec<(Rect, Rect)> {
    unsafe {
        let class = objc_getClass(c"NSScreen".as_ptr());
        if class.is_null() {
            return Vec::new();
        }
        let list: *mut c_void = send(class, c"screens");
        if list.is_null() {
            return Vec::new();
        }
        let count: usize = send(list, c"count");
        let at: extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let item = sel_registerName(c"objectAtIndex:".as_ptr());
        let frames: Vec<(CGRect, CGRect)> = (0..count)
            .map(|i| {
                let screen = at(list, item, i);
                (send_rect(screen, c"frame"), send_rect(screen, c"visibleFrame"))
            })
            .collect();
        // AppKit measures up from the bottom of the first screen; windows are placed down
        // from its top.
        let Some(main_height) = frames.first().map(|f| f.0.size.h) else { return Vec::new() };
        let flip = |r: CGRect| [r.origin.x, main_height - (r.origin.y + r.size.h), r.size.w, r.size.h];
        frames.into_iter().map(|(frame, visible)| (flip(frame), flip(visible))).collect()
    }
}

/// Where `part` (x, y, width, height as fractions) of `area` is.
pub fn part_of(area: Rect, part: [f64; 4]) -> Rect {
    [area[0] + area[2] * part[0], area[1] + area[3] * part[1], area[2] * part[2], area[3] * part[3]]
}

/// The usable area of the screen holding most of `window`; the first screen's if none does.
fn area_for(window: Rect, screens: &[(Rect, Rect)]) -> Option<Rect> {
    let overlap = |s: &Rect| {
        let w = (window[0] + window[2]).min(s[0] + s[2]) - window[0].max(s[0]);
        let h = (window[1] + window[3]).min(s[1] + s[3]) - window[1].max(s[1]);
        w.max(0.0) * h.max(0.0)
    };
    let best = screens.iter().max_by(|a, b| overlap(&a.0).total_cmp(&overlap(&b.0)))?;
    Some(if overlap(&best.0) > 0.0 { best.1 } else { screens[0].1 })
}

struct Attr(CFTypeRef);

impl Attr {
    fn new(name: &CStr) -> Attr {
        Attr(unsafe { CFStringCreateWithCString(std::ptr::null_mut(), name.as_ptr(), UTF8) })
    }
}

impl Drop for Attr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

unsafe fn copy(element: CFTypeRef, name: &CStr) -> Option<CFTypeRef> {
    let attr = Attr::new(name);
    let mut out: CFTypeRef = std::ptr::null_mut();
    let err = unsafe { AXUIElementCopyAttributeValue(element, attr.0, &mut out) };
    (err == 0 && !out.is_null()).then_some(out)
}

unsafe fn set<T>(element: CFTypeRef, name: &CStr, kind: u32, value: &T) -> bool {
    unsafe {
        let v = AXValueCreate(kind, (value as *const T).cast());
        if v.is_null() {
            return false;
        }
        let attr = Attr::new(name);
        let err = AXUIElementSetAttributeValue(element, attr.0, v);
        CFRelease(v);
        err == 0
    }
}

unsafe fn get<T: Default>(element: CFTypeRef, name: &CStr, kind: u32) -> Option<T> {
    unsafe {
        let v = copy(element, name)?;
        let mut out = T::default();
        let ok = AXValueGetValue(v, kind, (&mut out as *mut T).cast());
        CFRelease(v);
        ok.then_some(out)
    }
}

/// Moves the focused window to `part` (fractions) of the usable area of its screen. Returns
/// false if there is no focused window or it refused to move. Main thread only.
pub fn snap_focused_window(part: [f64; 4]) -> bool {
    unsafe {
        let system = AXUIElementCreateSystemWide();
        if system.is_null() {
            return false;
        }
        let app = copy(system, c"AXFocusedApplication");
        CFRelease(system);
        let Some(app) = app else { return false };
        // An app that doesn't answer shouldn't hold this one up for long.
        AXUIElementSetMessagingTimeout(app, 1.0);
        let window = copy(app, c"AXFocusedWindow").or_else(|| copy(app, c"AXMainWindow"));
        CFRelease(app);
        let Some(window) = window else { return false };
        let moved = (|| {
            let at: CGPoint = get(window, c"AXPosition", AX_VALUE_POINT)?;
            let size: CGSize = get(window, c"AXSize", AX_VALUE_SIZE)?;
            let area = area_for([at.x, at.y, size.w, size.h], &screens())?;
            let [x, y, w, h] = part_of(area, part);
            let (to, new_size) = (CGPoint { x, y }, CGSize { w, h });
            // Size, move, size: a window against a screen edge can't grow until it has moved,
            // and one moved first may be pushed back by its old size.
            set(window, c"AXSize", AX_VALUE_SIZE, &new_size);
            let ok = set(window, c"AXPosition", AX_VALUE_POINT, &to);
            set(window, c"AXSize", AX_VALUE_SIZE, &new_size);
            ok.then_some(())
        })();
        CFRelease(window);
        moved.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: (Rect, Rect) = ([0.0, 0.0, 1440.0, 900.0], [0.0, 25.0, 1440.0, 805.0]);
    const SIDE: (Rect, Rect) = ([1440.0, 0.0, 1920.0, 1080.0], [1440.0, 0.0, 1920.0, 1080.0]);

    #[test]
    fn a_window_snaps_on_the_screen_it_is_mostly_on() {
        let screens = [MAIN, SIDE];
        assert_eq!(area_for([100.0, 100.0, 800.0, 600.0], &screens), Some(MAIN.1));
        assert_eq!(area_for([1300.0, 100.0, 800.0, 600.0], &screens), Some(SIDE.1));
        // Off every screen: the first one.
        assert_eq!(area_for([9000.0, 9000.0, 10.0, 10.0], &screens), Some(MAIN.1));
    }

    #[test]
    fn halves_stay_inside_the_menu_bar_and_dock() {
        assert_eq!(part_of(MAIN.1, [0.5, 0.0, 0.5, 1.0]), [720.0, 25.0, 720.0, 805.0]);
        assert_eq!(part_of(MAIN.1, [0.0, 0.5, 0.5, 0.5]), [0.0, 427.5, 720.0, 402.5]);
    }
}
