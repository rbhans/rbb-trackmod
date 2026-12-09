//! rbb-trackmod: hold a hotkey and the trackpad becomes a widget. The Numpad widget turns it
//! into a number pad you find by feel (the trackpad ticks at each key's centre, twice on 5);
//! the Windows widget turns it into a map of the screen for snapping the focused window; the
//! Launcher is a radial dial of apps; and you can build widgets of your own (`custom`).

mod ax;
mod custom;
mod dial;
mod engine;
mod gfx;
mod launcher;
mod mac;
mod pad;
mod touch;
mod ui;
mod widgets;

use engine::NO_KEY;
use pad::{Hud, Pad};
use rune::{Align, App, AppHandle, AppSpec, DisplayTarget, KeyEvent, OverlayHandle, OverlayOptions, OverlayPlacement, OverlaySpec, ScreenEdge, Tray, TrayEvent, TrayItem, TraySpec, Tx};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use widgets::Kind;

// ---------------------------------------------------------------------------
// Saved settings
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Widget {
    pub kind: Kind,
    pub enabled: bool,
    /// `NO_KEY` for a hotkey made only of modifiers.
    pub key_code: u16,
    pub modifiers: u64,
    /// Press to turn on and again to turn off, rather than holding.
    pub toggle: bool,
    /// Lifting the finger acts, as well as clicking.
    pub on_lift: bool,
    /// Numpad: type with the number row's keys.
    pub number_row: bool,
}

impl Widget {
    /// Hold Ctrl + Option for the numpad, Ctrl + Cmd for windows: both under the left hand,
    /// leaving the right on the trackpad.
    pub fn new(kind: Kind) -> Widget {
        let (modifiers, on_lift) = match kind {
            Kind::Numpad => (mac::FLAG_CTRL | mac::FLAG_ALT, false),
            Kind::Windows => (mac::FLAG_CTRL | mac::FLAG_CMD, true),
            Kind::Launcher => (mac::FLAG_ALT | mac::FLAG_CMD, true),
            // Yours start with no hotkey: you pick one that's free.
            Kind::Custom(_) => (0, false),
        };
        Widget { kind, enabled: true, key_code: NO_KEY, modifiers, toggle: false, on_lift, number_row: false }
    }

    pub fn hotkey(&self) -> String {
        let label = mac::hotkey_label((self.key_code != NO_KEY).then_some(self.key_code), self.modifiers);
        if label.is_empty() { "None".into() } else { label }
    }

    pub fn has_default_hotkey(&self) -> bool {
        let d = Widget::new(self.kind);
        self.key_code == d.key_code && self.modifiers == d.modifiers
    }
}

impl Default for Widget {
    fn default() -> Self {
        Widget::new(Kind::Numpad)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// Off: no widget answers its hotkey.
    pub enabled: bool,
    /// No Dock icon; the window opens from the menu bar icon.
    pub menu_bar_only: bool,
    /// Draw the trackpad on screen while a widget has it.
    pub show_overlay: bool,
    /// 0 off, 1 light, 2 medium, 3 strong.
    pub haptics: u8,
    pub widgets: Vec<Widget>,
    /// The launcher's apps by slot (empty: none): inner ring, then outer, clockwise from up.
    pub apps: Vec<String>,
    /// Widgets of your own. `widgets` holds each one's hotkey and options after the built-in
    /// widgets', in the same order.
    pub custom: Vec<custom::Custom>,
}

impl Default for Saved {
    fn default() -> Self {
        Self { enabled: true, menu_bar_only: false, show_overlay: true, haptics: 2, widgets: Kind::ALL.map(Widget::new).to_vec(), apps: launcher::defaults(), custom: Vec::new() }
    }
}

pub const APP_NAME: &str = "rbb-trackmod";
pub const BUNDLE_ID: &str = "xyz.robboborben.rbb-trackmod";

fn config_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join(APP_NAME).join("config.json")
}

impl Saved {
    fn load() -> Saved {
        let mut s: Saved = std::fs::read_to_string(config_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // One of each widget, in the usual order, whatever the file held: the built-in ones,
        // then yours.
        s.custom.truncate(custom::MAX);
        for c in &mut s.custom {
            c.fit();
        }
        let kinds = Kind::ALL.into_iter().chain((0..s.custom.len()).map(|n| Kind::Custom(n as u8)));
        s.widgets = kinds.map(|kind| s.widgets.iter().find(|w| w.kind == kind).cloned().unwrap_or_else(|| Widget::new(kind))).collect();
        s.haptics = s.haptics.min(3);
        s.apps.resize(launcher::SLOTS, String::new());
        s
    }

    fn save(&self) {
        let path = config_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    fn cfg(&self) -> engine::Cfg {
        engine::Cfg {
            enabled: self.enabled,
            haptics: self.haptics,
            binds: self.widgets.iter().map(|w| engine::Bind {
                kind: w.kind,
                // A widget with no hotkey can't be reached.
                enabled: w.enabled && (w.key_code != NO_KEY || w.modifiers != 0),
                key_code: w.key_code,
                modifiers: w.modifiers,
                toggle: w.toggle,
                on_lift: w.on_lift,
                number_row: w.number_row,
            }).collect(),
        }
    }
}

/// Saves off the UI thread, keeping only the newest settings when edits come faster than
/// saves. Headless runs (snapshots) never save.
fn save_later(saved: &Saved) {
    static SAVER: OnceLock<std::sync::mpsc::Sender<Saved>> = OnceLock::new();
    if rune::is_headless() {
        return;
    }
    let tx = SAVER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Saved>();
        std::thread::spawn(move || {
            while let Ok(mut s) = rx.recv() {
                std::thread::sleep(Duration::from_millis(250));
                while let Ok(newer) = rx.try_recv() {
                    s = newer;
                }
                s.save();
            }
        });
        tx
    });
    let _ = tx.send(saved.clone());
}

/// Loaded in `main` before the window starts, taken by `init`.
static LOADED: Mutex<Option<Saved>> = Mutex::new(None);

// ---------------------------------------------------------------------------
// What the engine's threads reach
// ---------------------------------------------------------------------------

static HANDLE: OnceLock<AppHandle<State>> = OnceLock::new();
static TRAY: Mutex<Option<Tray>> = Mutex::new(None);
static HUD: Mutex<Option<OverlayHandle<Hud>>> = Mutex::new(None);
static DIAL: Mutex<Option<OverlayHandle<dial::Dial>>> = Mutex::new(None);
static DIAL_UP: AtomicBool = AtomicBool::new(false);
/// When the launcher last opened an app, so the dial stays to show it.
static LAUNCHED_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static SHOW_OVERLAY: AtomicBool = AtomicBool::new(true);
static OVERLAY_UP: AtomicBool = AtomicBool::new(false);
/// Each widget's "act on lift", for the overlay's hint.
static ON_LIFT: Mutex<Vec<bool>> = Mutex::new(Vec::new());

fn with_app(f: impl FnOnce(&mut State, &mut Tx) + Send + 'static) {
    if let Some(h) = HANDLE.get() {
        h.update(f);
    }
}

/// The engine's news, on one of its threads: pass it to the overlays and the window.
fn on_update(u: engine::Update) {
    let wanted = u.engaged && SHOW_OVERLAY.load(Ordering::Relaxed);
    let launcher = u.kind == Kind::Launcher;
    if let Some(hud) = HUD.lock().unwrap().as_ref() {
        let show = wanted && !launcher;
        if show {
            let on_lift = ON_LIFT.lock().unwrap().get(u.widget).copied().unwrap_or(false);
            hud.update(move |h, _| {
                h.pad.apply(u, h.t);
                h.on_lift = on_lift;
            });
        }
        if show != OVERLAY_UP.swap(show, Ordering::Relaxed) {
            if show { hud.show() } else { hud.hide() }
        }
    }
    if let Some(dial) = DIAL.lock().unwrap().as_ref() {
        let show = wanted && launcher;
        if u.commit.is_some() && launcher {
            *LAUNCHED_AT.lock().unwrap() = Some(std::time::Instant::now());
        }
        if show {
            dial.update(move |d, _| d.pad.apply(u, d.t));
        }
        if show != DIAL_UP.swap(show, Ordering::Relaxed) {
            if show {
                // Which apps are running, looked up on the main thread as the dial opens.
                with_app(|s, _| s.refresh_running());
                dial.fade_in(Duration::from_millis(140));
            } else {
                hide_dial(dial.clone());
            }
        }
    }
    with_app(move |s, _| {
        s.live.apply(u, s.t);
        if u.engaged && s.selected != u.widget {
            s.select(u.widget);
        }
    });
}

/// Fades the dial out, after letting an app that was just opened finish its shockwave.
fn hide_dial(dial: OverlayHandle<dial::Dial>) {
    let since = LAUNCHED_AT.lock().unwrap().map(|at| at.elapsed());
    let wait = since.map(|s| Duration::from_secs_f64(0.55).saturating_sub(s)).unwrap_or_default();
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        if !DIAL_UP.load(Ordering::Relaxed) {
            dial.fade_out(Duration::from_millis(220));
        }
    });
}

fn hooks() -> engine::Hooks {
    engine::Hooks {
        update: Box::new(on_update),
        // On the main thread: screens are AppKit's, and a slow app must not stall the listeners.
        snap: Box::new(|part| with_app(move |_, _| { ax::snap_focused_window(part); })),
        launch: Box::new(|slot| with_app(move |s, _| launcher::launch(s.saved.apps.get(slot).map_or("", String::as_str)))),
        recorded: Box::new(|widget, hotkey| {
            with_app(move |s, _| match s.recording.take() {
                Some(Rec::Keys) => {
                    // A shortcut for a button needs a key; modifiers alone press nothing.
                    if let Some((code, mods)) = hotkey.filter(|h| h.0 != NO_KEY) {
                        s.edit_button(|b| b.action = custom::Do::Keys { code, mods });
                    }
                }
                _ => {
                    if let (Some((code, mods)), Some(w)) = (hotkey, s.saved.widgets.get_mut(widget)) {
                        (w.key_code, w.modifiers) = (code, mods);
                        s.publish();
                    }
                }
            })
        }),
    }
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

/// What a key press being recorded is for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rec {
    /// A widget's hotkey.
    Hotkey(usize),
    /// The shortcut the selected button presses.
    Keys,
}

pub struct State {
    pub saved: Saved,
    /// The widget whose settings and preview are showing.
    pub selected: usize,
    pub recording: Option<Rec>,
    /// The button being edited, in the selected widget of your own.
    pub button: usize,
    /// The editor's text fields: the widget's name, the button's label and its action's text.
    pub name_edit: rune::TextEdit,
    pub label_edit: rune::TextEdit,
    pub value_edit: rune::TextEdit,
    pub permitted: bool,
    /// How many trackpads are being read.
    pub trackpads: usize,
    /// The trackpad as the engaged widget sees it.
    pub live: Pad,
    /// The launcher slot being edited.
    pub slot: usize,
    /// Each launcher slot's icon, and whether its app is running.
    pub icons: Vec<Option<rune::Image>>,
    pub running: Vec<bool>,
    pub images: Option<rune::ImageCache>,
    /// Rune's clock (seconds), for effect timing.
    pub t: f64,
    /// Scenes only: draw the overlay's panel in the window. Headless runs draw no overlays,
    /// so this is how a snapshot shows one.
    pub overlay_scene: bool,
}

fn init() -> State {
    let saved = LOADED.lock().unwrap().take().unwrap_or_else(Saved::load);
    let mut s = State {
        saved,
        selected: 0,
        recording: None,
        button: 0,
        name_edit: rune::TextEdit::new(""),
        label_edit: rune::TextEdit::new(""),
        value_edit: rune::TextEdit::new(""),
        permitted: mac::has_permission() && mac::tap_running(),
        trackpads: touch::device_count(),
        live: Pad::idle(Kind::Numpad),
        slot: 0,
        icons: Vec::new(),
        running: Vec::new(),
        images: None,
        t: 0.0,
        overlay_scene: false,
    };
    s.publish();
    s
}

/// Each frame: keep the clock for effects, and redraw while a burst runs out or an icon loads.
fn poll(s: &mut State, t: f64, _: &mut Tx) -> bool {
    let was = s.live.settling(s.t);
    s.t = t;
    was
}

impl State {
    pub fn widget(&self) -> &Widget {
        &self.saved.widgets[self.selected.min(self.saved.widgets.len() - 1)]
    }

    /// Loads the launcher's icons for the window, and hands its apps to the dial.
    pub fn load_apps(&mut self) {
        self.icons = dial::load_icons(self.images.as_ref(), &self.saved.apps);
        self.running.resize(self.saved.apps.len(), false);
        if let Some(d) = DIAL.lock().unwrap().as_ref() {
            let apps = self.saved.apps.clone();
            d.update(move |d, _| d.set_apps(apps));
        }
    }

    /// Looks up which launcher apps are running. Main thread only.
    pub fn refresh_running(&mut self) {
        let open = ax::running_app_paths();
        self.running = self.saved.apps.iter().map(|a| open.iter().any(|o| launcher::same_app(a, o))).collect();
        if let Some(d) = DIAL.lock().unwrap().as_ref() {
            let running = self.running.clone();
            d.update(move |d, _| d.running = running);
        }
    }

    pub fn set_app(&mut self, slot: usize, path: Option<String>) {
        if let Some(a) = self.saved.apps.get_mut(slot) {
            *a = path.unwrap_or_default();
            self.load_apps();
            self.publish();
        }
    }

    /// Hands the current settings to the engine and the menu bar, and saves them.
    pub fn publish(&mut self) {
        custom::publish(&self.saved.custom);
        engine::set_cfg(self.saved.cfg());
        SHOW_OVERLAY.store(self.saved.show_overlay, Ordering::Relaxed);
        *ON_LIFT.lock().unwrap() = self.saved.widgets.iter().map(|w| w.on_lift).collect();
        if let Some(tray) = TRAY.lock().unwrap().as_ref() {
            tray.set_menu(tray_menu(&self.saved));
        }
        save_later(&self.saved);
    }

    /// Changes one widget's settings.
    pub fn edit(&mut self, widget: usize, f: impl FnOnce(&mut Widget)) {
        if let Some(w) = self.saved.widgets.get_mut(widget) {
            f(w);
            self.publish();
        }
    }

    pub fn set_recording(&mut self, rec: Option<Rec>) {
        self.recording = rec;
        engine::record(rec.map(|r| match r {
            Rec::Hotkey(w) => w,
            Rec::Keys => self.selected,
        }));
    }

    /// Shows a widget's settings.
    pub fn select(&mut self, widget: usize) {
        if self.recording.is_some() {
            self.set_recording(None);
        }
        self.selected = widget.min(self.saved.widgets.len() - 1);
        self.button = 0;
        self.sync_fields();
    }

    /// The selected widget, if it is one of yours: its index in `saved.custom`.
    pub fn custom_index(&self) -> Option<usize> {
        match self.widget().kind {
            Kind::Custom(n) => Some(usize::from(n)).filter(|n| *n < self.saved.custom.len()),
            _ => None,
        }
    }

    pub fn custom(&self) -> Option<&custom::Custom> {
        self.custom_index().map(|n| &self.saved.custom[n])
    }

    pub fn select_button(&mut self, button: usize) {
        if self.recording == Some(Rec::Keys) {
            self.set_recording(None);
        }
        self.button = button;
        self.sync_fields();
    }

    /// Fills the editor's text fields from the selected widget and button.
    pub fn sync_fields(&mut self) {
        let (name, label, value) = match self.custom() {
            Some(c) => {
                let b = c.cells.get(self.button).cloned().unwrap_or_default();
                (c.name.clone(), b.label, b.action.value().unwrap_or("").to_string())
            }
            None => Default::default(),
        };
        self.name_edit = rune::TextEdit::new(name);
        self.label_edit = rune::TextEdit::new(label);
        self.value_edit = rune::TextEdit::new(value);
    }

    /// Changes the selected widget of your own.
    pub fn edit_custom(&mut self, f: impl FnOnce(&mut custom::Custom)) {
        if let Some(n) = self.custom_index() {
            f(&mut self.saved.custom[n]);
            self.button = self.button.min(self.saved.custom[n].cells.len() - 1);
            self.publish();
        }
    }

    /// Changes the selected button.
    pub fn edit_button(&mut self, f: impl FnOnce(&mut custom::Button)) {
        let button = self.button;
        self.edit_custom(|c| {
            if let Some(b) = c.cells.get_mut(button) {
                f(b);
            }
        });
    }

    /// Makes a new widget of your own and shows it.
    pub fn add_custom(&mut self) {
        let n = self.saved.custom.len();
        if n >= custom::MAX {
            return;
        }
        let name = if n == 0 { "My widget".to_string() } else { format!("My widget {}", n + 1) };
        self.saved.custom.push(custom::Custom::new(name));
        self.saved.widgets.push(Widget::new(Kind::Custom(n as u8)));
        self.publish();
        self.select(self.saved.widgets.len() - 1);
    }

    /// Deletes the selected widget of your own. The ones after it move up a place.
    pub fn remove_custom(&mut self) {
        let Some(n) = self.custom_index() else { return };
        self.saved.custom.remove(n);
        self.saved.widgets.retain(|w| w.kind != Kind::Custom(n as u8));
        for w in &mut self.saved.widgets {
            if let Kind::Custom(m) = w.kind
                && usize::from(m) > n
            {
                w.kind = Kind::Custom(m - 1);
            }
        }
        self.publish();
        self.select(self.selected.saturating_sub(1));
    }

    pub fn set_menu_bar_only(&mut self, on: bool) {
        self.saved.menu_bar_only = on;
        if let Some(h) = HANDLE.get() {
            h.set_dock_icon(!on);
            // Leaving the Dock can drop the window behind others; bring it back.
            h.focus();
        }
        self.publish();
    }
}

// ---------------------------------------------------------------------------
// Menu bar icon
// ---------------------------------------------------------------------------

fn tray_menu(saved: &Saved) -> Vec<TrayItem> {
    let mut items: Vec<TrayItem> = saved
        .widgets
        .iter()
        .enumerate()
        .map(|(i, w)| TrayItem::check(format!("widget:{i}"), format!("{}   {}", w.kind.name(), w.hotkey()), w.enabled))
        .collect();
    items.push(TrayItem::Separator);
    items.push(TrayItem::check("enabled", "Widgets on", saved.enabled));
    items.push(TrayItem::action("open", "Open rbb-trackmod…"));
    items.push(TrayItem::action("quit", "Quit"));
    items
}

/// The menu bar icon: a trackpad with its nine detents (assets/tray.svg, rasterised to 36×36
/// RGBA), used as a template image so macOS tints it for the menu bar.
fn tray_icon() -> rune::TrayIcon {
    const N: u32 = 36;
    rune::TrayIcon::rgba(N, N, include_bytes!("../assets/tray.rgba").to_vec()).template(true)
}

fn install_tray(app: AppHandle<State>) {
    let spec = TraySpec::new(BUNDLE_ID, APP_NAME, tray_icon()).tooltip(APP_NAME);
    let tray = Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => {
            app.open();
            app.focus();
        }
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => {
                app.open();
                app.focus();
            }
            "quit" => app.quit(),
            "enabled" => app.update(|s, _| {
                s.saved.enabled = !s.saved.enabled;
                s.publish();
            }),
            id => {
                if let Some(i) = id.strip_prefix("widget:").and_then(|n| n.parse().ok()) {
                    app.update(move |s, _| s.edit(i, |w| w.enabled = !w.enabled));
                }
            }
        },
        _ => {}
    });
    if let Ok(tray) = tray {
        *TRAY.lock().unwrap() = Some(tray);
    }
}

// ---------------------------------------------------------------------------

/// Cmd-W closes the window (the app keeps running in the menu bar), Cmd-Q quits.
fn on_key(_: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        rune::Key::Command('w') => tx.close_window(),
        rune::Key::Command('q') => tx.quit(),
        _ => return false,
    }
    true
}

fn main() {
    if std::env::args().any(|a| a == "--probe") {
        print!("{}", touch::probe());
        println!("accessibility: {}", if mac::has_permission() { "allowed" } else { "not allowed" });
        return;
    }
    let headless = rune::is_headless();
    let permitted = mac::has_permission();
    if !headless && !permitted {
        mac::request_permission();
    }
    let saved = Saved::load();
    let menu_bar_only = saved.menu_bar_only && !headless;
    *LOADED.lock().unwrap() = Some(saved);
    let mut app = App::new(AppSpec {
        on_key: Some(on_key),
        setup: Some(|s, waker| {
            // A snapshot scene may have loaded the icons already.
            if s.images.is_none() {
                s.images = Some(rune::ImageCache::new(waker));
                s.load_apps();
            }
        }),
        min_size: Some((460.0, 560.0)),
        scenes: ui::SCENES,
        poll: Some(poll),
        ..AppSpec::new(APP_NAME, ui::SIZE, init, ui::view)
    })
    .compositor(gfx::Gfx::default())
    // The slow background effects don't need the display's full rate.
    .ambient_fps(30.0)
    .keep_running();
    if menu_bar_only {
        app = app.accessory();
        // Start in the menu bar only, unless the window has something to ask for.
        if permitted {
            app = app.windowless();
        }
    }
    if headless {
        app.run();
        return;
    }
    // The trackpad drawn on screen while a widget has it: above everything, on the display
    // the pointer is on, never taking clicks or keys.
    let hud = app.overlay(
        OverlaySpec::new("trackmod-hud", pad::HUD_SIZE, pad::hud_view)
            .options(OverlayOptions {
                placement: Some(OverlayPlacement::Edge { edge: ScreenEdge::Bottom, margin: 72.0, align: Align::Center, inset: 0.0 }),
                display: DisplayTarget::UnderPointer,
                ..OverlayOptions::default()
            })
            .poll(pad::hud_poll)
            .compositor(gfx::Gfx::default()),
        Hud { pad: Pad::idle(Kind::Numpad), on_lift: false, t: 0.0 },
    );
    *HUD.lock().unwrap() = Some(hud);
    // The launcher's dial: over the whole display the pointer is on, the screen dimmed under it.
    let mut dial_state = dial::Dial::new();
    dial_state.apps = LOADED.lock().unwrap().as_ref().map(|s| s.apps.clone()).unwrap_or_default();
    let dial_handle = app.overlay(
        OverlaySpec::new("trackmod-dial", (640.0, 640.0), dial::view)
            .options(OverlayOptions {
                placement: Some(OverlayPlacement::FullScreen),
                display: DisplayTarget::UnderPointer,
                ..OverlayOptions::default()
            })
            .setup(dial::setup)
            .poll(dial::poll)
            .compositor(gfx::Gfx::default()),
        dial_state,
    );
    *DIAL.lock().unwrap() = Some(dial_handle);
    let handle = app.handle();
    let _ = HANDLE.set(handle.clone());
    engine::set_hooks(hooks());
    mac::start_listener(engine::on_event);
    touch::start(engine::on_touch);
    install_tray(handle.clone());
    // Permission is granted, and trackpads come and go, outside the app.
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(800));
            let ok = mac::has_permission() && mac::tap_running();
            let pads = touch::device_count();
            handle.update_if(move |s, _| {
                let changed = s.permitted != ok || s.trackpads != pads;
                (s.permitted, s.trackpads) = (ok, pads);
                changed
            });
        }
    });
    app.run();
}
