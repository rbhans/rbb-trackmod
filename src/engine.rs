//! The engine: decides when a widget has the trackpad, follows the fingers while it does, and
//! carries out what a click or a lift picks.
//!
//! It runs on two system threads (the key and pointer listener, and the trackpad reader), so
//! it does nothing slow: it ticks the trackpad, posts key presses, and hands everything else
//! to the hooks set by `main.rs`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::mac::{self, Ev, Stroke};
use crate::touch::{self, Finger, Tick};
use crate::widgets::{Action, Kind, PadKey};

/// A hotkey made only of modifiers has this for its key.
pub const NO_KEY: u16 = 0xFFFF;

/// How a widget is switched on, and its options.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bind {
    pub kind: Kind,
    pub enabled: bool,
    pub key_code: u16,
    pub modifiers: u64,
    /// Press once to turn on and again to turn off, rather than holding.
    pub toggle: bool,
    /// Lifting the finger acts, as well as clicking.
    pub on_lift: bool,
    /// Numpad: type with the number row's keys rather than the number pad's.
    pub number_row: bool,
}

impl Bind {
    fn chord_only(&self) -> bool {
        self.key_code == NO_KEY
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Cfg {
    pub enabled: bool,
    /// 0 off, 1 light, 2 medium, 3 strong.
    pub haptics: u8,
    pub binds: Vec<Bind>,
}

/// What the overlay and the window draw.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Update {
    pub widget: usize,
    pub kind: Kind,
    pub engaged: bool,
    pub cell: Option<usize>,
    pub centered: bool,
    pub finger: Option<(f32, f32)>,
    pub finger2: Option<(f32, f32)>,
    /// Where this touch landed (the launcher's centre).
    pub origin: Option<(f32, f32)>,
    /// This update is a cell being acted on.
    pub commit: Option<usize>,
}

pub struct Hooks {
    pub update: Box<dyn Fn(Update) + Send + Sync>,
    /// Move the focused window to this part of its screen.
    pub snap: Box<dyn Fn([f64; 4]) + Send + Sync>,
    /// Open the app in this launcher slot.
    pub launch: Box<dyn Fn(usize) + Send + Sync>,
    /// A hotkey was recorded for this widget (`None`: cancelled).
    pub recorded: Box<dyn Fn(usize, Option<(u16, u64)>) + Send + Sync>,
}

static HOOKS: OnceLock<Hooks> = OnceLock::new();

/// A modifier-only hotkey must be held this long before its widget takes the trackpad, so
/// passing through the same modifiers on the way to a shortcut does nothing. A finger on the
/// trackpad skips the wait.
const CHORD_DELAY: Duration = Duration::from_millis(140);
/// How long after a lift a click still belongs to that touch (tap to click arrives late).
const TAP_WINDOW: Duration = Duration::from_millis(400);
/// How far a finger moves (as a fraction of the trackpad) before it is redrawn.
const REDRAW_STEP: f32 = 0.008;

/// What keeps the widget on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Held {
    Key(u16),
    Chord,
    Toggle,
}

struct Active {
    widget: usize,
    held: Held,
    /// Where the pointer was when the widget took over, and stays.
    anchor: (f64, f64),
    touching: bool,
    cell: Option<usize>,
    centered: bool,
    /// This cell's middle has ticked.
    ticked: bool,
    /// This touch has had two fingers down; one lifting must not change the pick.
    multi: bool,
    /// This touch has clicked, so lifting does nothing more.
    clicked: bool,
    /// The cell under the last touch and when it lifted.
    last: Option<(usize, Instant)>,
    /// A lift just acted; the click of the same tap must not act again.
    no_click_until: Option<Instant>,
    finger: Option<(f32, f32)>,
    finger2: Option<(f32, f32)>,
    origin: Option<(f32, f32)>,
}

/// A modifier-only hotkey being held.
struct Chord {
    widget: usize,
    /// No other key has been pressed since.
    clean: bool,
    serial: u64,
}

struct Engine {
    cfg: Cfg,
    active: Option<Active>,
    chord: Option<Chord>,
    serial: u64,
    /// Keys whose press was swallowed, so their release is too.
    swallow_up: Vec<u16>,
    /// Modifiers seen while recording a hotkey.
    rec_mods: u64,
}

static ENGINE: Mutex<Engine> =
    Mutex::new(Engine { cfg: Cfg { enabled: false, haptics: 0, binds: Vec::new() }, active: None, chord: None, serial: 0, swallow_up: Vec::new(), rec_mods: 0 });
/// A widget has the trackpad.
static ENGAGED: AtomicBool = AtomicBool::new(false);
/// A modifier-only hotkey is held and waiting: a touch should engage it.
static WATCH: AtomicBool = AtomicBool::new(false);
/// A click was swallowed; its release must be too, even if the widget has let go since.
static RELEASE_PENDING: AtomicBool = AtomicBool::new(false);
/// The widget whose hotkey is being recorded, plus one (0: none).
static RECORDING: AtomicUsize = AtomicUsize::new(0);

pub fn set_hooks(hooks: Hooks) {
    let _ = HOOKS.set(hooks);
}

pub fn set_cfg(cfg: Cfg) {
    let mut e = ENGINE.lock().unwrap();
    let keep = cfg.enabled && e.active.as_ref().is_some_and(|a| cfg.binds.get(a.widget).is_some_and(|b| b.enabled));
    if !keep {
        e.disengage();
    }
    e.chord = None;
    WATCH.store(false, Ordering::Relaxed);
    e.cfg = cfg;
}

/// Starts (or stops) recording a hotkey for a widget. While recording, no hotkey acts.
pub fn record(widget: Option<usize>) {
    let mut e = ENGINE.lock().unwrap();
    e.disengage();
    e.chord = None;
    e.rec_mods = 0;
    WATCH.store(false, Ordering::Relaxed);
    RECORDING.store(widget.map_or(0, |w| w + 1), Ordering::Relaxed);
}

/// The key press a numpad key makes.
pub fn stroke(key: PadKey, number_row: bool) -> Stroke {
    const KEYPAD: [u16; 10] = [82, 83, 84, 85, 86, 87, 88, 89, 91, 92];
    const ROW: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    let pick = |keypad: u16, row: u16, shift: bool, ch: Option<char>| {
        let mods = if shift { mac::FLAG_SHIFT } else { 0 };
        if number_row { Stroke { code: row, mods, keypad: false, ch } } else { Stroke { code: keypad, mods: 0, keypad: true, ch } }
    };
    match key {
        PadKey::Digit(d) => {
            let d = usize::from(d.min(9));
            pick(KEYPAD[d], ROW[d], false, char::from_digit(d as u32, 10))
        }
        PadKey::Dot => pick(65, 47, false, Some('.')),
        PadKey::Plus => pick(69, 24, true, Some('+')),
        PadKey::Minus => pick(78, 27, false, Some('-')),
        PadKey::Enter => pick(76, 36, false, None),
        PadKey::Back => Stroke { code: 51, mods: 0, keypad: false, ch: None },
        PadKey::Tab => Stroke { code: 48, mods: 0, keypad: false, ch: None },
    }
}

/// One tick (two on a home cell) at the chosen strength, `bump` steps stronger.
fn haptic(level: u8, bump: u8, device: u64, home: bool) {
    let strength = match level {
        0 => return,
        _ => match level + bump {
            1 => Tick::Light,
            2 => Tick::Medium,
            _ => Tick::Strong,
        },
    };
    if home { touch::double_tick(device, strength) } else { touch::tick(device, strength) }
}

fn moved(from: Option<(f32, f32)>, to: Option<(f32, f32)>) -> bool {
    match (from, to) {
        (Some(a), Some(b)) => (a.0 - b.0).abs() > REDRAW_STEP || (a.1 - b.1).abs() > REDRAW_STEP,
        (None, None) => false,
        _ => true,
    }
}

impl Engine {
    fn emit(&self, commit: Option<usize>) {
        let (Some(a), Some(hooks)) = (&self.active, HOOKS.get()) else { return };
        (hooks.update)(Update {
            widget: a.widget,
            kind: self.cfg.binds[a.widget].kind,
            engaged: true,
            cell: a.cell,
            centered: a.centered,
            finger: a.finger,
            finger2: a.finger2,
            origin: a.origin,
            commit,
        });
    }

    fn engage(&mut self, widget: usize, held: Held) {
        self.disengage();
        let anchor = mac::pointer();
        mac::hold_pointer(true);
        self.active = Some(Active {
            widget, held, anchor,
            touching: false, cell: None, centered: false, ticked: false, multi: false, clicked: false,
            last: None, no_click_until: None, finger: None, finger2: None, origin: None,
        });
        ENGAGED.store(true, Ordering::Relaxed);
        self.emit(None);
    }

    fn disengage(&mut self) {
        let Some(a) = self.active.take() else { return };
        mac::hold_pointer(false);
        ENGAGED.store(false, Ordering::Relaxed);
        if let Some(hooks) = HOOKS.get() {
            let kind = self.cfg.binds.get(a.widget).map_or(Kind::Numpad, |b| b.kind);
            (hooks.update)(Update { widget: a.widget, kind, engaged: false, cell: None, centered: false, finger: None, finger2: None, origin: None, commit: None });
        }
    }

    /// The held modifier-only hotkey takes the trackpad, if it still may.
    fn engage_from_chord(&mut self) {
        WATCH.store(false, Ordering::Relaxed);
        let Some(c) = &self.chord else { return };
        let widget = c.widget;
        if c.clean && self.active.is_none() && self.cfg.binds.get(widget).is_some_and(|b| !b.toggle) {
            self.engage(widget, Held::Chord);
        }
    }

    fn commit(&mut self, cell: usize) {
        let Some(a) = &self.active else { return };
        let bind = self.cfg.binds[a.widget];
        if let Kind::Custom(n) = bind.kind {
            crate::custom::run(n, cell);
            self.emit(Some(cell));
            return;
        }
        match bind.kind.cells()[cell].action {
            Action::Key(k) => mac::press(stroke(k, bind.number_row)),
            Action::Snap(part) => {
                if let Some(hooks) = HOOKS.get() {
                    (hooks.snap)(part);
                }
            }
            Action::Launch(slot) => {
                if let Some(hooks) = HOOKS.get() {
                    (hooks.launch)(slot);
                }
            }
        }
        self.emit(Some(cell));
    }

    fn pointer(&mut self, ev: Ev) -> bool {
        let Some(a) = self.active.as_mut() else { return false };
        match ev {
            Ev::Move { x, y } => {
                if (x - a.anchor.0).abs() > 0.5 || (y - a.anchor.1).abs() > 0.5 {
                    mac::put_pointer(a.anchor);
                }
            }
            Ev::Click => {
                RELEASE_PENDING.store(true, Ordering::Relaxed);
                let now = Instant::now();
                if a.no_click_until.is_some_and(|until| now < until) {
                    return true;
                }
                let cell = if a.touching { a.cell } else { a.last.filter(|l| now.duration_since(l.1) < TAP_WINDOW).map(|l| l.0) };
                if let Some(cell) = cell {
                    a.clicked = a.touching;
                    a.last = None;
                    self.commit(cell);
                }
            }
            Ev::Release => RELEASE_PENDING.store(false, Ordering::Relaxed),
            _ => {}
        }
        true
    }

    fn touch(&mut self, device: u64, fingers: &[Finger]) {
        let haptics = self.cfg.haptics;
        let Some(a) = self.active.as_mut() else { return };
        let bind = self.cfg.binds[a.widget];
        if fingers.is_empty() {
            if !a.touching {
                return;
            }
            let now = Instant::now();
            let cell = a.cell.take();
            let act = cell.filter(|_| bind.on_lift && !a.clicked);
            a.last = if act.is_some() { None } else { cell.map(|c| (c, now)) };
            if act.is_some() {
                a.no_click_until = Some(now + TAP_WINDOW);
            }
            (a.touching, a.multi, a.clicked, a.centered, a.ticked) = (false, false, false, false, false);
            (a.finger, a.finger2, a.origin) = (None, None, None);
            match act {
                Some(cell) => self.commit(cell),
                None => self.emit(None),
            }
            return;
        }
        let points: Vec<(f32, f32)> = fingers.iter().map(|f| (f.x, f.y)).collect();
        if !a.touching {
            a.origin = points.first().copied();
        }
        a.touching = true;
        let two = bind.kind == Kind::Windows && points.len() >= 2;
        a.multi |= two;
        let mut changed = false;
        // After a two-finger pick, the first finger to lift must not turn it into a one-finger one.
        if two || !a.multi {
            let hit = bind.kind.hit(&points, a.origin, a.cell);
            let cell = hit.map(|h| h.cell);
            if cell != a.cell {
                // The launcher ticks on every crossing, back to the centre too.
                if bind.kind == Kind::Launcher && cell.is_none() {
                    haptic(haptics, 0, device, false);
                }
                (a.cell, a.ticked) = (cell, false);
                changed = true;
            }
            let centered = hit.is_some_and(|h| h.centered);
            changed |= centered != a.centered;
            a.centered = centered;
            if let (true, false, Some(cell)) = (centered, a.ticked, cell) {
                a.ticked = true;
                // The launcher's outer ring ticks a step harder than its inner one.
                let bump = u8::from(bind.kind == Kind::Launcher && cell >= crate::launcher::SECTORS);
                haptic(haptics, bump, device, bind.kind.home(cell));
            }
        }
        let (first, second) = (points.first().copied(), if two { points.get(1).copied() } else { None });
        if moved(a.finger, first) || moved(a.finger2, second) {
            (a.finger, a.finger2) = (first, second);
            changed = true;
        }
        if changed {
            self.emit(None);
        }
    }

    fn swallow_key(&mut self, code: u16) -> bool {
        if !self.swallow_up.contains(&code) {
            self.swallow_up.push(code);
        }
        true
    }

    fn recording_key(&mut self, widget: usize, ev: Ev) -> bool {
        let done = |result: Option<(u16, u64)>| {
            RECORDING.store(0, Ordering::Relaxed);
            if let Some(hooks) = HOOKS.get() {
                (hooks.recorded)(widget, result);
            }
        };
        match ev {
            Ev::KeyDown { code, mods, repeat } => {
                if !repeat {
                    let mods = mods & mac::KEY_MODS;
                    done(if code == mac::KEY_ESC && mods == 0 { None } else { Some((code, mods)) });
                    self.rec_mods = 0;
                }
                self.swallow_key(code)
            }
            Ev::Mods { mods } => {
                // Modifiers pressed and let go with no key between them: a modifier-only hotkey.
                if mods != 0 {
                    self.rec_mods |= mods;
                } else if self.rec_mods != 0 {
                    done(Some((NO_KEY, self.rec_mods)));
                    self.rec_mods = 0;
                }
                false
            }
            _ => false,
        }
    }

    fn key(&mut self, ev: Ev) -> bool {
        if let Ev::KeyUp { code } = ev {
            if self.active.as_ref().is_some_and(|a| a.held == Held::Key(code)) {
                self.disengage();
            }
            let n = self.swallow_up.len();
            self.swallow_up.retain(|c| *c != code);
            return self.swallow_up.len() != n;
        }
        let recording = RECORDING.load(Ordering::Relaxed);
        if recording != 0 {
            return self.recording_key(recording - 1, ev);
        }
        match ev {
            Ev::KeyDown { code, mods, repeat } => {
                let mods = mods & mac::KEY_MODS;
                if self.active.is_some() && code == mac::KEY_ESC && mods == 0 {
                    self.disengage();
                    return self.swallow_key(code);
                }
                let bound = self.cfg.enabled.then(|| self.cfg.binds.iter().position(|b| b.enabled && b.key_code == code && b.modifiers & mac::KEY_MODS == mods)).flatten();
                if let Some(widget) = bound {
                    let on = self.active.as_ref().is_some_and(|a| a.widget == widget);
                    if !repeat {
                        if self.cfg.binds[widget].toggle {
                            if on { self.disengage() } else { self.engage(widget, Held::Toggle) }
                        } else if !on {
                            self.engage(widget, Held::Key(code));
                        }
                    }
                    return self.swallow_key(code);
                }
                // Any other key while modifiers are held means a shortcut, not the widget.
                if let Some(c) = self.chord.as_mut() {
                    c.clean = false;
                    WATCH.store(false, Ordering::Relaxed);
                    if self.active.as_ref().is_some_and(|a| a.held == Held::Chord) {
                        self.disengage();
                    }
                }
                false
            }
            Ev::Mods { mods } => {
                if let Some(c) = &self.chord
                    && self.cfg.binds.get(c.widget).is_none_or(|b| b.modifiers != mods)
                {
                    let (widget, clean) = (c.widget, c.clean);
                    self.chord = None;
                    WATCH.store(false, Ordering::Relaxed);
                    let on = self.active.as_ref().is_some_and(|a| a.widget == widget);
                    if self.cfg.binds.get(widget).is_some_and(|b| b.toggle) {
                        if clean {
                            if on { self.disengage() } else { self.engage(widget, Held::Toggle) }
                        }
                    } else if self.active.as_ref().is_some_and(|a| a.widget == widget && a.held == Held::Chord) {
                        self.disengage();
                    }
                }
                if self.chord.is_none() && mods != 0 && self.cfg.enabled {
                    if let Some(widget) = self.cfg.binds.iter().position(|b| b.enabled && b.chord_only() && b.modifiers == mods) {
                        self.serial += 1;
                        let serial = self.serial;
                        self.chord = Some(Chord { widget, clean: true, serial });
                        if !self.cfg.binds[widget].toggle {
                            WATCH.store(true, Ordering::Relaxed);
                            std::thread::spawn(move || {
                                std::thread::sleep(CHORD_DELAY);
                                let mut e = ENGINE.lock().unwrap();
                                if e.chord.as_ref().is_some_and(|c| c.serial == serial) {
                                    e.engage_from_chord();
                                }
                            });
                        }
                    }
                }
                false
            }
            _ => false,
        }
    }
}

/// For every key and pointer event on the system. Returns true to swallow it.
pub fn on_event(ev: Ev) -> bool {
    match ev {
        Ev::KeyDown { .. } | Ev::KeyUp { .. } | Ev::Mods { .. } => ENGINE.lock().unwrap().key(ev),
        _ if ENGAGED.load(Ordering::Relaxed) => ENGINE.lock().unwrap().pointer(ev),
        Ev::Release => RELEASE_PENDING.swap(false, Ordering::Relaxed),
        _ => false,
    }
}

/// For every frame of touches on a trackpad.
pub fn on_touch(device: u64, fingers: &[Finger]) {
    if ENGAGED.load(Ordering::Relaxed) {
        ENGINE.lock().unwrap().touch(device, fingers);
    } else if WATCH.load(Ordering::Relaxed) && !fingers.is_empty() {
        let mut e = ENGINE.lock().unwrap();
        e.engage_from_chord();
        e.touch(device, fingers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numpad_keys_use_the_number_pad_or_the_number_row() {
        assert_eq!(stroke(PadKey::Digit(5), false), Stroke { code: 87, mods: 0, keypad: true, ch: Some('5') });
        assert_eq!(stroke(PadKey::Digit(5), true), Stroke { code: 23, mods: 0, keypad: false, ch: Some('5') });
        assert_eq!(stroke(PadKey::Plus, true), Stroke { code: 24, mods: mac::FLAG_SHIFT, keypad: false, ch: Some('+') });
        assert_eq!(stroke(PadKey::Enter, false).code, 76);
        assert_eq!(stroke(PadKey::Enter, true).code, 36);
    }

    #[test]
    fn a_finger_is_redrawn_only_after_it_moves() {
        assert!(!moved(Some((0.5, 0.5)), Some((0.503, 0.5))));
        assert!(moved(Some((0.5, 0.5)), Some((0.52, 0.5))));
        assert!(moved(None, Some((0.5, 0.5))));
        assert!(!moved(None, None));
    }
}
