//! Raw trackpad input and haptics through Apple's private MultitouchSupport framework: where
//! each finger is on the glass (which no public API gives a background app), and the
//! trackpad's actuator for ticks.
//!
//! The framework is loaded at run time, so the app still starts if a macOS update removes it;
//! the widgets then never engage and the window says no trackpad was found.

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;

type CFTypeRef = *mut c_void;

/// One contact, as the framework reports it (96 bytes).
#[repr(C)]
struct MTTouch {
    frame: i32,
    timestamp: f64,
    identifier: i32,
    state: i32,
    finger_id: i32,
    hand_id: i32,
    /// Position as fractions of the trackpad: x from the left, y from the bottom.
    norm_x: f32,
    norm_y: f32,
    vel_x: f32,
    vel_y: f32,
    size: f32,
    zero1: i32,
    angle: f32,
    major_axis: f32,
    minor_axis: f32,
    mm_x: f32,
    mm_y: f32,
    mm_vx: f32,
    mm_vy: f32,
    zero2: [i32; 2],
    density: f32,
}

/// Contact states: 4 is a finger landing, 5 a finger resting or moving on the glass.
const STATE_MAKE: i32 = 4;
const STATE_TOUCHING: i32 = 5;

type FrameCallback = extern "C" fn(device: CFTypeRef, touches: *const MTTouch, count: c_int, timestamp: f64, frame: c_int) -> c_int;

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: CFTypeRef;
    fn CFArrayGetCount(array: CFTypeRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> CFTypeRef;
    fn CFRunLoopRunInMode(mode: CFTypeRef, seconds: f64, return_after_source_handled: bool) -> i32;
}

/// The framework's functions, found by name.
struct Api {
    create_list: unsafe extern "C" fn() -> CFTypeRef,
    register: unsafe extern "C" fn(CFTypeRef, FrameCallback),
    start: unsafe extern "C" fn(CFTypeRef, c_int) -> c_int,
    device_id: unsafe extern "C" fn(CFTypeRef, *mut u64) -> c_int,
    actuator_create: unsafe extern "C" fn(u64) -> CFTypeRef,
    actuator_open: unsafe extern "C" fn(CFTypeRef) -> c_int,
    actuator_actuate: unsafe extern "C" fn(CFTypeRef, i32, u32, f32, f32) -> c_int,
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        const PATH: &CStr = c"/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport";
        let lib = dlopen(PATH.as_ptr(), 1);
        if lib.is_null() {
            return None;
        }
        let sym = |name: &CStr| {
            let p = dlsym(lib, name.as_ptr());
            (!p.is_null()).then_some(p)
        };
        // Each transmute turns a symbol's address into the C function it is.
        Some(Api {
            create_list: std::mem::transmute::<*mut c_void, _>(sym(c"MTDeviceCreateList")?),
            register: std::mem::transmute::<*mut c_void, _>(sym(c"MTRegisterContactFrameCallback")?),
            start: std::mem::transmute::<*mut c_void, _>(sym(c"MTDeviceStart")?),
            device_id: std::mem::transmute::<*mut c_void, _>(sym(c"MTDeviceGetDeviceID")?),
            actuator_create: std::mem::transmute::<*mut c_void, _>(sym(c"MTActuatorCreateFromDeviceID")?),
            actuator_open: std::mem::transmute::<*mut c_void, _>(sym(c"MTActuatorOpen")?),
            actuator_actuate: std::mem::transmute::<*mut c_void, _>(sym(c"MTActuatorActuate")?),
        })
    })
    .as_ref()
}

/// A finger on the glass. `x` runs from the left edge, `y` from the top edge, both 0 to 1.
#[derive(Clone, Copy, Debug)]
pub struct Finger {
    pub id: i32,
    pub x: f32,
    pub y: f32,
}

type Handler = Box<dyn Fn(u64, &[Finger]) + Send + Sync>;
static HANDLER: OnceLock<Handler> = OnceLock::new();
/// Started devices: the framework's device pointer and its ID.
static DEVICES: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());
static DEVICE_COUNT: AtomicUsize = AtomicUsize::new(0);
/// Open actuators by device ID (null when the device has none).
static ACTUATORS: Mutex<Option<HashMap<u64, usize>>> = Mutex::new(None);

/// How many trackpads are being read.
pub fn device_count() -> usize {
    DEVICE_COUNT.load(Ordering::Relaxed)
}

extern "C" fn on_frame(device: CFTypeRef, touches: *const MTTouch, count: c_int, _timestamp: f64, _frame: c_int) -> c_int {
    let Some(handler) = HANDLER.get() else { return 0 };
    let id = DEVICES.lock().unwrap().iter().find(|d| d.0 == device as usize).map_or(0, |d| d.1);
    let mut fingers: Vec<Finger> = Vec::new();
    if !touches.is_null() && count > 0 {
        let touches = unsafe { std::slice::from_raw_parts(touches, count as usize) };
        for t in touches {
            if t.state == STATE_MAKE || t.state == STATE_TOUCHING {
                fingers.push(Finger { id: t.identifier, x: t.norm_x, y: 1.0 - t.norm_y });
            }
        }
    }
    // Earliest finger first, so the one that landed first leads.
    fingers.sort_by_key(|f| f.id);
    handler(id, &fingers);
    0
}

/// Starts any trackpad not yet started (one connected after launch, say).
fn start_new_devices(api: &Api) {
    unsafe {
        let list = (api.create_list)();
        if list.is_null() {
            return;
        }
        let mut known = DEVICES.lock().unwrap();
        for i in 0..CFArrayGetCount(list) {
            let device = CFArrayGetValueAtIndex(list, i);
            if device.is_null() {
                continue;
            }
            let mut id = 0u64;
            (api.device_id)(device, &mut id);
            if known.iter().any(|d| d.1 == id) {
                continue;
            }
            (api.register)(device, on_frame);
            (api.start)(device, 0);
            known.push((device as usize, id));
        }
        DEVICE_COUNT.store(known.len(), Ordering::Relaxed);
        // The list is kept: the devices in it are in use for the life of the app.
    }
}

/// Reads every trackpad on a background thread. `handler` gets the device and the fingers on
/// it for each frame of touches (about 100 a second while touched); it must be fast.
pub fn start(handler: impl Fn(u64, &[Finger]) + Send + Sync + 'static) {
    let _ = HANDLER.set(Box::new(handler));
    thread::spawn(|| {
        let Some(api) = api() else { return };
        loop {
            start_new_devices(api);
            unsafe {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5.0, false);
            }
            // With nothing on this thread's run loop, the call above returns at once.
            thread::sleep(std::time::Duration::from_secs(5));
        }
    });
}

/// How hard a tick is: the actuator's built-in patterns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tick {
    Light = 3,
    Medium = 4,
    Strong = 6,
}

/// The open actuator of `device` (any trackpad's when `device` is 0), or null.
fn actuator(api: &Api, device: u64) -> CFTypeRef {
    let device = if device != 0 { device } else { DEVICES.lock().unwrap().first().map_or(0, |d| d.1) };
    if device == 0 {
        return std::ptr::null_mut();
    }
    let mut map = ACTUATORS.lock().unwrap();
    *map.get_or_insert_with(HashMap::new).entry(device).or_insert_with(|| unsafe {
        let a = (api.actuator_create)(device);
        if a.is_null() || (api.actuator_open)(a) != 0 { 0 } else { a as usize }
    }) as CFTypeRef
}

/// One tick on the trackpad. Felt only while a finger is on the glass.
pub fn tick(device: u64, strength: Tick) {
    let Some(api) = api() else { return };
    let a = actuator(api, device);
    if !a.is_null() {
        unsafe {
            (api.actuator_actuate)(a, strength as i32, 0, 0.0, 0.0);
        }
    }
}

/// Two ticks close together: the home key's signature.
pub fn double_tick(device: u64, strength: Tick) {
    tick(device, strength);
    thread::spawn(move || {
        thread::sleep(std::time::Duration::from_millis(85));
        tick(device, strength);
    });
}

/// What the framework reports on this Mac, for `--probe`.
pub fn probe() -> String {
    let Some(api) = api() else { return "MultitouchSupport could not be loaded.".into() };
    let mut out = String::new();
    unsafe {
        let list = (api.create_list)();
        let n = if list.is_null() { 0 } else { CFArrayGetCount(list) };
        out += &format!("{n} trackpad(s)\n");
        for i in 0..n {
            let device = CFArrayGetValueAtIndex(list, i);
            let mut id = 0u64;
            let status = (api.device_id)(device, &mut id);
            let a = (api.actuator_create)(id);
            let haptics = if a.is_null() {
                "no actuator".to_string()
            } else {
                match (api.actuator_open)(a) {
                    0 => "actuator opened".to_string(),
                    e => format!("actuator failed to open ({e:#x})"),
                }
            };
            out += &format!("  device {id} (id status {status}): {haptics}\n");
        }
    }
    out
}
