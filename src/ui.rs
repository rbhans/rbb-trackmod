//! The window, in the look of rbb-keystroke (the rune.recipes palette and setting cards).

use crate::engine::NO_KEY;
use crate::gfx::{self, fx};
use crate::pad::{self, AMBER, BG, CARD, DEEP_GREEN, GREEN, LINE, Pad, cover, hex, ink, keycap};
use crate::widgets::Kind;
use crate::launcher::{self, SECTORS, SLOTS};
use crate::custom::{self, Do};
use crate::{Rec, State, dial, mac};
use rune::tok::type_;
use rune::{Color, Cx, El, FileDialogOptions, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, SegmentedControl, Switch, TextInput};
use std::sync::OnceLock;

pub const SIZE: (f32, f32) = (540.0, 900.0);

const DISPLAY: TextStyle = TextStyle::new(28.0, 640.0);
const ROW_H: f32 = 56.0;
/// The preview's trackpad, and the launcher's dial.
const PREVIEW: (f32, f32) = (330.0, 220.0);
const DIAL: f32 = 340.0;

const HAPTICS: [&str; 4] = ["Off", "Light", "Medium", "Strong"];

// Scenes with a burst are meant to be snapped at `--at 1.2`.
pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("demo", demo),
    ("numpad-live", |s| {
        demo(s);
        s.live = Pad { kind: Kind::Numpad, engaged: true, cell: Some(5), centered: true, finger: Some((0.37, 0.39)), finger2: None, origin: None, commit: None };
    }),
    ("numpad-typed", |s| {
        demo(s);
        s.live = Pad { kind: Kind::Numpad, engaged: true, cell: Some(2), centered: false, finger: Some((0.7, 0.2)), finger2: None, origin: None, commit: Some((2, 1.0)) };
    }),
    ("windows", |s| { demo(s); s.selected = 1 }),
    ("windows-live", |s| {
        demo(s);
        s.selected = 1;
        s.live = Pad { kind: Kind::Windows, engaged: true, cell: Some(5), centered: true, finger: Some((0.84, 0.5)), finger2: None, origin: None, commit: None };
    }),
    ("windows-thirds", |s| {
        demo(s);
        s.selected = 1;
        s.live = Pad { kind: Kind::Windows, engaged: true, cell: Some(12), centered: true, finger: Some((0.15, 0.45)), finger2: Some((0.5, 0.4)), origin: None, commit: None };
    }),
    ("overlay-numpad", |s| {
        demo(s);
        s.overlay_scene = true;
        s.live = Pad { kind: Kind::Numpad, engaged: true, cell: Some(5), centered: true, finger: Some((0.37, 0.39)), finger2: None, origin: None, commit: None };
    }),
    ("overlay-typed", |s| {
        demo(s);
        s.overlay_scene = true;
        s.live = Pad { kind: Kind::Numpad, engaged: true, cell: None, centered: false, finger: None, finger2: None, origin: None, commit: Some((10, 1.0)) };
    }),
    ("overlay-windows", |s| {
        demo(s);
        s.overlay_scene = true;
        s.live = Pad { kind: Kind::Windows, engaged: true, cell: Some(13), centered: true, finger: Some((0.45, 0.45)), finger2: Some((0.85, 0.4)), origin: None, commit: None };
    }),
    ("overlay-idle", |s| {
        demo(s);
        s.overlay_scene = true;
        s.live = Pad { engaged: true, ..Pad::idle(Kind::Windows) };
    }),
    ("launcher", |s| { demo(s); s.selected = 2 }),
    ("launcher-live", |s| {
        demo(s);
        s.selected = 2;
        s.live = launcher_pad(Some(2), Some((0.62, 0.52)), None);
    }),
    ("overlay-launcher", |s| {
        demo(s);
        s.overlay_scene = true;
        s.live = launcher_pad(Some(1), Some((0.57, 0.42)), None);
    }),
    ("overlay-launcher-outer", |s| {
        demo(s);
        s.overlay_scene = true;
        s.live = launcher_pad(Some(14), Some((0.29, 0.5)), None);
    }),
    ("overlay-launcher-cancel", |s| {
        demo(s);
        s.overlay_scene = true;
        s.live = launcher_pad(None, Some((0.51, 0.51)), None);
    }),
    ("overlay-launch", |s| {
        demo(s);
        s.overlay_scene = true;
        s.live = launcher_pad(None, None, Some((2, 1.0)));
    }),
    ("recording", |s| { demo(s); s.recording = Some(Rec::Hotkey(0)) }),
    ("custom", |s| { demo(s); with_custom(s); }),
    ("custom-text", |s| {
        demo(s);
        with_custom(s);
        s.select_button(3);
    }),
    ("custom-live", |s| {
        demo(s);
        with_custom(s);
        s.live = Pad { kind: Kind::Custom(0), engaged: true, cell: Some(1), centered: true, finger: Some((0.5, 0.27)), finger2: None, origin: None, commit: None };
    }),
    ("overlay-custom", |s| {
        demo(s);
        with_custom(s);
        s.overlay_scene = true;
        s.live = Pad { kind: Kind::Custom(0), engaged: true, cell: Some(4), centered: true, finger: Some((0.49, 0.74)), finger2: None, origin: None, commit: None };
    }),
    ("needs-permission", |s| { demo(s); s.permitted = false }),
    ("no-trackpad", |s| { demo(s); s.trackpads = 0 }),
    ("paused", |s| { demo(s); s.saved.enabled = false }),
];

/// The launcher with a finger that landed in the middle of the trackpad.
fn launcher_pad(cell: Option<usize>, finger: Option<(f32, f32)>, commit: Option<(usize, f64)>) -> Pad {
    let origin = finger.map(|_| (0.5, 0.5));
    Pad { kind: Kind::Launcher, engaged: true, cell, centered: true, finger, finger2: None, origin, commit }
}

/// A widget of your own, for the scenes: six buttons, one of each kind of action.
fn with_custom(s: &mut State) {
    s.add_custom();
    s.edit_custom(|c| {
        c.name = "Writing".into();
        c.cells[3] = custom::Button { label: "Sign off".into(), action: Do::Text("Thanks, talk soon!".into()) };
        c.cells[4] = custom::Button { label: String::new(), action: Do::App("/System/Applications/Notes.app".into()) };
        c.cells[5] = custom::Button { label: "Docs".into(), action: Do::Open("https://rune.recipes".into()) };
    });
    let n = s.selected;
    s.edit(n, |w| (w.key_code, w.modifiers) = (NO_KEY, mac::FLAG_CTRL | mac::FLAG_SHIFT));
    s.sync_fields();
}

fn demo(s: &mut State) {
    s.saved = crate::Saved::default();
    s.selected = 0;
    s.recording = None;
    s.permitted = true;
    s.trackpads = 1;
    s.live = Pad::idle(Kind::Numpad);
    s.overlay_scene = false;
    s.slot = 0;
    // Icons load on a worker; a snapshot waits for them.
    if s.images.is_none() {
        s.images = Some(rune::ImageCache::new(std::sync::Arc::new(|| {})));
    }
    s.load_apps();
    for icon in s.icons.iter().flatten() {
        let _ = icon.wait();
    }
    s.running = (0..SLOTS).map(|i| matches!(i, 0 | 2 | 4 | 8)).collect();
}

fn kit() -> &'static Kit {
    static KIT: OnceLock<Kit> = OnceLock::new();
    KIT.get_or_init(|| {
        // Rune's neutral dark kit, with the brand green as its accent (switches, focus rings).
        let mut k = Kit::neutral(true);
        let (green, deep) = (hex(GREEN), hex(DEEP_GREEN));
        k.c.bg_accent = deep;
        k.c.text_accent = green;
        k.c.icon_accent = green;
        k.c.border_focus = green;
        k.c.border_active = green;
        k
    })
}

fn hint(k: &str, what: &str) -> El {
    row().gap(6.0).center_y().child(keycap(k)).child(text(what.to_string()).font(type_::LABEL).color(ink(0.45)))
}

fn section(title: &str) -> El {
    text(title.to_string()).font(type_::SECTION).color(ink(0.45))
}

fn card(key: &str, rows: Vec<El>) -> El {
    let mut c = col().key(key.to_string()).w_full().radius(12.0).fill(hex(CARD)).border(1.0, hex(LINE)).clip_rounded(12.0);
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        c = c.child(r);
        if i + 1 < n {
            c = c.child(el().key(format!("{key}-sep-{i}")).w_full().h(1.0).fill(hex(LINE)));
        }
    }
    c
}

fn setting_row(key: &str, title: &str, detail: &str, end: El) -> El {
    row().key(key.to_string()).w_full().h(58.0).px(16.0).gap(12.0).center_y()
        .child(col().gap(3.0).grow(1.0).shrink()
            .child(text(title.to_string()).font(type_::TITLE).color(ink(1.0)))
            .child(text(detail.to_string()).font(type_::BODY).color(ink(0.5)).truncate()))
        .child(end)
}

/// The trackpad the engine reports, when a widget has it.
fn engaged(s: &State) -> Option<&Pad> {
    s.live.engaged.then_some(&s.live)
}

/// The header: title, status and each widget's hotkey, over slow waves.
fn top(s: &State) -> El {
    let (dot, tint, label) = if !s.permitted {
        (AMBER, gfx::AMBER, "Needs Accessibility".to_string())
    } else if s.trackpads == 0 {
        (AMBER, gfx::AMBER, "No trackpad".to_string())
    } else if !s.saved.enabled {
        (AMBER, gfx::AMBER, "Widgets off".to_string())
    } else if let Some(p) = engaged(s) {
        (GREEN, gfx::GREEN, format!("{} on", p.kind.name()))
    } else {
        (GREEN, gfx::GREEN, "Ready".to_string())
    };
    let status_dot = el().size(7.0, 7.0).radius(3.5).fill(hex(dot))
        .child(cover(fx(gfx::HEARTBEAT, [tint, 0.0, 0.0, 0.0])).radius(3.5).effect_bleed(18.0));
    let badge = row().key("badge").h(26.0).px(10.0).gap(8.0).radius(13.0).center_y().fill(Color::BLACK.alpha(0.35)).border(1.0, ink(0.08))
        .child(status_dot)
        .child(text(label).font(type_::LABEL).color(ink(0.8)));
    let mut line = row().gap(8.0).center_y();
    // Widgets with no hotkey can't be reached, so they aren't listed.
    let reachable = s.saved.widgets.iter().filter(|w| w.key_code != NO_KEY || w.modifiers != 0);
    for (i, w) in reachable.enumerate() {
        if i > 0 {
            line = line.child(el().size(3.0, 3.0).radius(1.5).fill(ink(0.25)));
        }
        line = line.child(keycap(&w.hotkey())).child(text(w.kind.name()).font(type_::BODY).color(ink(if w.enabled { 1.0 } else { 0.4 })));
    }
    let mut hero = col().key("hero").w_full().radius(14.0).border(1.0, ink(0.07)).px(20.0).pt(18.0).pb(16.0).gap(12.0)
        .child(cover(fx(gfx::WAVES, [0.0; 4])).radius(14.0));
    if engaged(s).is_some() {
        hero = hero.child(cover(fx(gfx::LIVE_BORDER, [1.5, 0.0, 0.0, 0.0])).key("hero-live").radius(14.0));
    }
    hero.child(row().w_full().gap(12.0).center_y()
            .child(text(crate::APP_NAME).font(DISPLAY).color(ink(1.0)))
            .child(spacer())
            .child(badge))
        .child(line)
}

fn permission_banner() -> El {
    let open = Button::new("Open Settings").variant(ButtonVariant::Contrast)
        .on_press(|_: &mut State| mac::open_accessibility_settings()).build(kit());
    card("permission", vec![setting_row(
        "permission-row",
        "Allow Accessibility",
        "rbb-trackmod needs it to see hotkeys, type and move windows.",
        open,
    )])
}

/// The last row of the widget list: make a widget of your own.
fn new_widget_row(s: &State) -> El {
    let full = s.saved.custom.len() >= custom::MAX;
    let plus = row().size(8.0, 8.0).center().child(text("+").font(type_::TITLE).color(hex(GREEN)));
    let mut r = row().key("new-widget").w_full().h(ROW_H).px(16.0).gap(12.0).center_y()
        .child(plus)
        .child(col().gap(3.0).grow(1.0).shrink()
            .child(text("New widget").font(type_::TITLE).color(ink(if full { 0.4 } else { 0.9 })))
            .child(text(if full { "That's the most you can have." } else { "Your own grid of buttons: shortcuts, text, apps, links." }).font(type_::BODY).color(ink(0.45)).truncate()));
    if !full {
        r = r.hover(ink(0.04)).role("button").label("New widget").focusable(true).on_press(|s: &mut State| s.add_custom());
    }
    r
}

fn widget_row(s: &State, i: usize) -> El {
    let w = &s.saved.widgets[i];
    let on = i == s.selected;
    let live = engaged(s).is_some_and(|p| p.kind == w.kind);
    let mut dot = el().size(8.0, 8.0).radius(4.0).fill(if on { hex(GREEN) } else { ink(0.18) });
    if on {
        dot = dot.child(cover(fx(gfx::GLOW, [gfx::GREEN, 0.7, 8.0, 0.0])).radius(4.0).effect_bleed(20.0));
    }
    let mut r = row().key(format!("widget-{i}")).w_full().h(ROW_H).px(16.0).gap(12.0).center_y()
        .fill(if on { ink(0.05) } else { Color::TRANSPARENT })
        .hover(ink(0.04))
        .role("radio").checked(on).label(w.kind.name()).focusable(true)
        .on_press(move |s: &mut State| s.select(i));
    if live {
        r = r.child(cover(fx(gfx::SHIMMER, [0.0; 4])).key(format!("widget-{i}-live")));
    }
    r = r.child(dot)
        .child(col().gap(3.0).grow(1.0).shrink()
            .child(text(w.kind.name()).font(type_::TITLE).color(if on { ink(1.0) } else { ink(0.8) }))
            .child(text(w.kind.detail()).font(type_::BODY).color(ink(0.45)).truncate()));
    if !w.enabled {
        r = r.child(text("Off").font(type_::LABEL).color(ink(0.4)));
    }
    r.child(keycap(&w.hotkey()))
}

/// The selected widget on a trackpad: live while it has the real one.
fn preview(s: &State) -> El {
    let w = s.widget();
    // A widget of your own shows the button being edited.
    let idle = Pad { cell: w.kind.is_custom().then_some(s.button), ..Pad::idle(w.kind) };
    let live = engaged(s).filter(|p| p.kind == w.kind);
    let p = live.unwrap_or(&idle);
    let how = if w.toggle { "Press" } else { "Hold" };
    let caption = match (live, if live.is_some() { p.picked(s.t) } else { None }) {
        (Some(_), Some(label)) => row().key("picked").gap(8.0).center_y()
            .child(text(label).font(type_::TITLE).color(ink(1.0)))
            .child(text(if p.cell.is_none() { "done" } else if p.centered { "centred" } else { "" }).font(type_::LABEL).color(hex(GREEN))),
        (Some(_), None) => row().key("touch").center_y().child(text("Touch the trackpad").font(type_::BODY).color(ink(0.6))),
        (None, _) => row().key("try").gap(6.0).center_y()
            .child(text(how).font(type_::BODY).color(ink(0.5)))
            .child(keycap(&w.hotkey()))
            .child(text(format!("and touch the trackpad to {}", w.kind.verb())).font(type_::BODY).color(ink(0.5))),
    };
    let drawing = if w.kind == Kind::Launcher {
        let v = dial::View { pad: p, apps: &s.saved.apps, icons: &s.icons, running: &s.running, editing: live.is_none().then_some(s.slot), t: s.t };
        dial::dial(&v, DIAL)
    } else {
        pad::surface(p, PREVIEW.0, PREVIEW.1, s.t)
    };
    let caption = if w.kind == Kind::Launcher && live.is_some() { row().key("dial-live").child(text("Lift to open, or lift in the middle to cancel").font(type_::BODY).color(ink(0.6))) } else { caption };
    let mut c = col().key("preview").w_full().radius(12.0).fill(hex(CARD)).border(1.0, hex(LINE)).clip_rounded(12.0).py(if w.kind == Kind::Launcher { 30.0 } else { 18.0 }).gap(if w.kind == Kind::Launcher { 26.0 } else { 14.0 }).items_center()
        .child(drawing)
        .child(caption);
    if live.is_some() {
        c = c.child(cover(fx(gfx::LIVE_BORDER, [1.5, 0.0, 0.0, 0.0])).key("preview-live").radius(12.0));
    }
    c
}

fn hotkey_end(s: &State, i: usize) -> El {
    let k = kit();
    let w = &s.saved.widgets[i];
    if s.recording == Some(Rec::Hotkey(i)) {
        let live = row().key("recording").h(24.0).px(10.0).radius(7.0).center_y().fill(hex(AMBER).alpha(0.1))
            .child(text("Press keys… (Esc)").font(type_::LABEL).color(hex(AMBER)))
            .child(cover(fx(gfx::CHARGED, [gfx::AMBER, 0.0, 0.0, 0.0])).radius(7.0).effect_bleed(14.0));
        return row().gap(10.0).center_y()
            .child(live)
            .child(Button::new("Cancel").variant(ButtonVariant::GhostMuted).on_press(|s: &mut State| s.set_recording(None)).build(k));
    }
    let mut r = row().gap(8.0).center_y().child(keycap(&w.hotkey()));
    if !w.has_default_hotkey() {
        r = r.child(Button::new(if w.kind.is_custom() { "Clear" } else { "Reset" }).variant(ButtonVariant::GhostMuted).on_press(move |s: &mut State| {
            s.edit(i, |w| {
                let d = crate::Widget::new(w.kind);
                (w.key_code, w.modifiers) = (d.key_code, d.modifiers);
            });
        }).build(k));
    }
    let unset = w.key_code == NO_KEY && w.modifiers == 0;
    r.child(Button::new(if unset { "Set" } else { "Change" }).variant(ButtonVariant::Neutral).on_press(move |s: &mut State| s.set_recording(Some(Rec::Hotkey(i)))).build(k))
}

fn widget_settings(s: &State) -> El {
    let k = kit();
    let i = s.selected.min(s.saved.widgets.len() - 1);
    let w = &s.saved.widgets[i];
    let hotkey_detail = if w.key_code == NO_KEY && w.modifiers == 0 {
        "Pick one no other app uses."
    } else if w.key_code == NO_KEY {
        "Modifiers alone, or with a key."
    } else {
        "A key, with or without modifiers."
    };
    let mode = SegmentedControl::new(&["Hold", "Toggle"], Some(usize::from(w.toggle))).fit()
        .on_pick(move |s: &mut State, pick, _| s.edit(i, |w| w.toggle = pick == 1))
        .build(k);
    let (lift_title, lift_detail) = match w.kind {
        Kind::Numpad => ("Type on lift", "Lifting your finger types, as well as clicking."),
        Kind::Windows => ("Snap on lift", "Lifting your fingers snaps, as well as clicking."),
        Kind::Launcher => ("Open on lift", "Lifting your finger opens the app, as well as clicking."),
        Kind::Custom(_) => ("Press on lift", "Lifting your finger presses the button, as well as clicking."),
    };
    let mut rows = Vec::new();
    if w.kind.is_custom() {
        let name = TextInput::new(&s.name_edit).placeholder("Untitled").width(Some(200.0))
            .on_edit(|s: &mut State| &mut s.name_edit)
            .on_change(|s: &mut State, _| {
                let name = s.name_edit.text.clone();
                s.edit_custom(|c| c.name = name);
            })
            .build(k).key("name-field");
        rows.push(setting_row("name", "Name", "Shown on the overlay.", name));
    }
    rows.extend([
        setting_row("hotkey", "Hotkey", hotkey_detail, hotkey_end(s, i)),
        setting_row("mode", "Stays on", if w.toggle { "Until you press the hotkey again." } else { "While you hold the hotkey." }, mode),
        setting_row("lift", lift_title, lift_detail,
            Switch::new(w.on_lift).hide_label().label(lift_title).on_toggle(move |s: &mut State| s.edit(i, |w| w.on_lift = !w.on_lift)).build(k)),
    ]);
    if w.kind == Kind::Numpad {
        let keys = SegmentedControl::new(&["Number pad", "Number row"], Some(usize::from(w.number_row))).fit()
            .on_pick(move |s: &mut State, pick, _| s.edit(i, |w| w.number_row = pick == 1))
            .build(k);
        rows.push(setting_row("keys", "Types as", "For apps that ignore the number pad.", keys));
    }
    rows.push(setting_row("enabled", "Widget on", "Turn this widget off without quitting.",
        Switch::new(w.enabled).hide_label().label("Widget on").on_toggle(move |s: &mut State| s.edit(i, |w| w.enabled = !w.enabled)).build(k)));
    if w.kind.is_custom() {
        rows.push(setting_row("delete", "Delete widget", "Its buttons go too. This can't be undone.",
            Button::new("Delete").variant(ButtonVariant::Danger).on_press(|s: &mut State| s.remove_custom()).build(k)));
    }
    card("widget-settings", rows)
}

/// One slot in the launcher's app grid.
fn slot_tile(s: &State, i: usize) -> El {
    const SIZE: f32 = 40.0;
    let on = s.slot == i;
    let path = &s.saved.apps[i];
    let mut t = el().key(format!("tile-{i}")).size(SIZE, SIZE).radius(10.0).focusable(true).role("radio").checked(on)
        .label(if path.is_empty() { launcher::slot_name(i) } else { launcher::app_name(path) })
        .help(launcher::slot_name(i))
        .on_press(move |s: &mut State| s.slot = i);
    match s.icons.get(i).and_then(Option::as_ref) {
        Some(img) if img.is_ready() && !img.is_not_found() => t = t.pixels_fit(img.pixels(), SurfaceFit::Fit),
        _ if path.is_empty() => t = t.border(1.0, ink(0.12)).hover(ink(0.04)).center().child(text("+").font(type_::BODY).color(ink(0.3))),
        _ => {
            let initial: String = launcher::app_name(path).chars().take(1).collect();
            t = t.fill(hex(BG)).border(1.0, ink(0.15)).center().child(text(initial).font(type_::TITLE).color(ink(0.8)));
        }
    }
    if on {
        t = t.child(cover(fx(gfx::NEON, [gfx::GREEN, 0.8, 9.0, 0.0])).key("tile-neon").radius(10.0).effect_bleed(24.0));
    }
    t
}

fn apps(s: &State) -> El {
    let k = kit();
    let slot = s.slot.min(SLOTS - 1);
    let mut grid = col().key("app-grid").w_full().padding(16.0).gap(12.0);
    for (ring, name) in [(0, "Inner ring"), (1, "Outer ring")] {
        let mut r = row().w_full().gap(12.0).center_y();
        for i in ring * SECTORS..(ring + 1) * SECTORS {
            r = r.child(slot_tile(s, i));
        }
        grid = grid.child(text(name).font(type_::LABEL).color(ink(0.45))).child(r);
    }
    let path = &s.saved.apps[slot];
    let title = if path.is_empty() { "Empty".to_string() } else { launcher::app_name(path) };
    let choose = Button::new("Choose…").variant(ButtonVariant::Neutral).on_press_tx(move |_: &mut State, tx: &mut Tx| {
        let options = FileDialogOptions { title: "Choose an app".into(), directory: Some("/Applications".into()), ..Default::default() }.filter("Apps", &["app"]);
        tx.open_file(options, move |s: &mut State, result, _| {
            if let Ok(Some(path)) = result {
                s.set_app(slot, Some(path.to_string_lossy().into_owned()));
            }
        });
    }).build(k);
    let mut end = row().gap(8.0).center_y();
    if !path.is_empty() {
        end = end.child(Button::new("Clear").variant(ButtonVariant::GhostMuted).on_press(move |s: &mut State| s.set_app(slot, None)).build(k));
    }
    let picked = setting_row("slot", &title, &launcher::slot_name(slot), end.child(choose));
    card("apps", vec![grid, picked])
}

/// A small "− n +" control.
fn stepper(key: &str, value: u8, min: u8, max: u8, set: fn(&mut State, u8)) -> El {
    let k = kit();
    let step = |label: &'static str, to: u8, ok: bool| {
        Button::new(label).variant(ButtonVariant::GhostMuted).control_size(ControlSize::Small).disabled(!ok)
            .on_press(move |s: &mut State| set(s, to)).build(k)
    };
    row().key(key.to_string()).gap(2.0).center_y()
        .child(step("−", value.saturating_sub(1), value > min))
        .child(row().w(18.0).center().child(text(value.to_string()).font(type_::TITLE).color(ink(1.0))))
        .child(step("+", value + 1, value < max))
}

/// One button in the editor's grid.
fn button_tile(s: &State, c: &custom::Custom, i: usize) -> El {
    let on = s.button == i;
    let b = &c.cells[i];
    let shown = b.shown();
    let set = b.action.is_set();
    let mut t = row().key(format!("button-{i}")).w(1.0).grow(1.0).h(44.0).px(6.0).radius(9.0).center()
        .fill(if on { hex(DEEP_GREEN).alpha(0.7) } else { ink(if set { 0.06 } else { 0.02 }) })
        .border(1.0, if on { hex(GREEN) } else { ink(if set { 0.1 } else { 0.07 }) })
        .hover(ink(0.08)).focusable(true).role("radio").checked(on)
        .label(if shown.is_empty() { format!("Button {}", i + 1) } else { shown.clone() })
        .on_press(move |s: &mut State| s.select_button(i))
        .child(text(if shown.is_empty() { "+".to_string() } else { shown }).font(TextStyle::new(12.5, 560.0))
            .color(if on { ink(1.0) } else { ink(if set { 0.82 } else { 0.3 }) }).truncate());
    if on {
        t = t.child(cover(fx(gfx::NEON, [gfx::GREEN, 0.8, 9.0, 0.0])).key("button-neon").radius(9.0).effect_bleed(24.0));
    }
    if c.home() == Some(i) {
        t = t.child(el().key("button-home").absolute(0.0, 0.0).w_full().h_full().pin(None, None, Some(0.0), Some(5.0)).center()
            .child(el().size(12.0, 2.0).radius(1.0).fill(hex(GREEN).alpha(0.75))));
    }
    t
}

/// The editor for a widget of your own: its grid, and what the selected button does.
fn buttons(s: &State) -> El {
    let k = kit();
    let Some(c) = s.custom() else { return el() };
    let i = s.button.min(c.cells.len() - 1);
    let b = &c.cells[i];
    let size = row().gap(6.0).center_y()
        .child(stepper("cols", c.cols, 1, custom::MAX_COLS, |s, v| { let r = s.custom().map_or(1, |c| c.rows); s.edit_custom(|c| c.resize(v, r)); s.sync_fields(); }))
        .child(text("×").font(type_::BODY).color(ink(0.4)))
        .child(stepper("rows", c.rows, 1, custom::MAX_ROWS, |s, v| { let w = s.custom().map_or(1, |c| c.cols); s.edit_custom(|c| c.resize(w, v)); s.sync_fields(); }));
    let mut grid = col().key("button-grid").w_full().padding(16.0).gap(8.0);
    for r in 0..usize::from(c.rows) {
        let mut line = row().w_full().gap(8.0);
        for col in 0..usize::from(c.cols) {
            line = line.child(button_tile(s, c, r * usize::from(c.cols) + col));
        }
        grid = grid.child(line);
    }
    let label = TextInput::new(&s.label_edit).placeholder(if b.action.summary().is_empty() { "Optional".to_string() } else { b.action.summary() }).width(Some(200.0))
        .on_edit(|s: &mut State| &mut s.label_edit)
        .on_change(|s: &mut State, _| {
            let label = s.label_edit.text.clone();
            s.edit_button(|b| b.label = label);
        })
        .build(k).key(format!("label-{i}"));
    let kinds = SegmentedControl::new(&custom::KINDS, Some(b.action.kind())).fit()
        .on_pick(|s: &mut State, pick, _| {
            if s.recording == Some(Rec::Keys) {
                s.set_recording(None);
            }
            s.edit_button(|b| if b.action.kind() != pick { b.action = Do::of_kind(pick) });
            s.sync_fields();
        })
        .build(k);
    let mut rows = vec![
        setting_row("grid", "Grid", "Columns by rows, on the whole trackpad.", size),
        grid,
        setting_row("label", &format!("Button {}", i + 1), "Its label. Empty shows what it does.", label),
        row().key("kinds").w_full().h(52.0).px(16.0).center_y().child(kinds),
    ];
    let value = |placeholder: &str| {
        TextInput::new(&s.value_edit).placeholder(placeholder).width(Some(220.0))
            .on_edit(|s: &mut State| &mut s.value_edit)
            .on_change(|s: &mut State, _| {
                let v = s.value_edit.text.clone();
                s.edit_button(|b| b.action.set_value(v));
            })
            .build(k).key(format!("value-{i}"))
    };
    match &b.action {
        Do::Nothing => {}
        Do::Keys { code, mods } => {
            let end = if s.recording == Some(Rec::Keys) {
                row().gap(10.0).center_y()
                    .child(row().key("recording-keys").h(24.0).px(10.0).radius(7.0).center_y().fill(hex(AMBER).alpha(0.1))
                        .child(text("Press keys… (Esc)").font(type_::LABEL).color(hex(AMBER)))
                        .child(cover(fx(gfx::CHARGED, [gfx::AMBER, 0.0, 0.0, 0.0])).radius(7.0).effect_bleed(14.0)))
                    .child(Button::new("Cancel").variant(ButtonVariant::GhostMuted).on_press(|s: &mut State| s.set_recording(None)).build(k))
            } else {
                let set = b.action.is_set();
                let mut r = row().gap(8.0).center_y();
                if set {
                    r = r.child(keycap(&mac::hotkey_label((*code != NO_KEY).then_some(*code), *mods)));
                }
                r.child(Button::new(if set { "Change" } else { "Record" }).variant(ButtonVariant::Neutral)
                    .on_press(|s: &mut State| s.set_recording(Some(Rec::Keys))).build(k))
            };
            rows.push(setting_row("keys", "Shortcut", "The keys it presses, like ⌘C.", end));
        }
        Do::Text(_) => rows.push(setting_row("text", "Text", "Typed into the app you're in.", value("Hello"))),
        Do::Open(_) => rows.push(setting_row("open", "Link or file", "A web address, or a path like ~/Documents.", value("example.com"))),
        Do::Shell(_) => rows.push(setting_row("shell", "Command", "Runs in your shell, from your home folder.", value("say hello"))),
        Do::App(path) => {
            let title = if path.is_empty() { "App".to_string() } else { launcher::app_name(path) };
            let choose = Button::new("Choose…").variant(ButtonVariant::Neutral).on_press_tx(|_: &mut State, tx: &mut Tx| {
                let options = FileDialogOptions { title: "Choose an app".into(), directory: Some("/Applications".into()), ..Default::default() }.filter("Apps", &["app"]);
                tx.open_file(options, |s: &mut State, result, _| {
                    if let Ok(Some(path)) = result {
                        let path = path.to_string_lossy().into_owned();
                        s.edit_button(|b| b.action = Do::App(path));
                    }
                });
            }).build(k);
            rows.push(setting_row("app", &title, if path.is_empty() { "No app chosen yet." } else { "Opens, or comes to the front." }, choose));
        }
    }
    card("buttons", rows)
}

fn general(s: &State) -> El {
    let k = kit();
    let haptics = SegmentedControl::new(&HAPTICS, Some(usize::from(s.saved.haptics.min(3)))).fit()
        .on_pick(|s: &mut State, pick, _| {
            s.saved.haptics = pick as u8;
            s.publish();
        })
        .build(k);
    card("general", vec![
        setting_row("haptics", "Haptics", "Tick strength.", haptics),
        setting_row("overlay", "Show overlay", "Draws the trackpad on screen while a widget is on.",
            Switch::new(s.saved.show_overlay).hide_label().label("Show overlay").on_toggle(|s: &mut State| {
                s.saved.show_overlay = !s.saved.show_overlay;
                s.publish();
            }).build(k)),
        setting_row("all", "Widgets on", "Turn every widget off without quitting.",
            Switch::new(s.saved.enabled).hide_label().label("Widgets on").on_toggle(|s: &mut State| {
                s.saved.enabled = !s.saved.enabled;
                s.publish();
            }).build(k)),
        setting_row("menu-bar", "Menu bar only", "No Dock icon. Open this window from the menu bar.",
            Switch::new(s.saved.menu_bar_only).hide_label().label("Menu bar only")
                .on_toggle(|s: &mut State| s.set_menu_bar_only(!s.saved.menu_bar_only)).build(k)),
    ])
}

fn footer() -> El {
    row().key("footer").w_full().h(28.0).gap(16.0).center_y()
        .child(hint("esc", "leave a widget"))
        .child(spacer())
        .child(hint("⌘W", "hide to menu bar"))
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    if s.overlay_scene && s.live.kind == Kind::Launcher {
        let d = dial::Dial { pad: s.live.clone(), apps: s.saved.apps.clone(), icons: s.icons.clone(), running: s.running.clone(), cache: None, t: s.t };
        return el().w_full().h_full().fill(hex("#3d4a55")).child(cover(dial::screen(&d)));
    }
    if s.overlay_scene {
        let hud = pad::Hud { pad: s.live.clone(), on_lift: s.saved.widgets.iter().any(|w| w.kind == s.live.kind && w.on_lift), t: s.t };
        return row().w_full().h_full().center().fill(hex("#3d4a55")).child(pad::hud_panel(&hud));
    }
    let mut body = col().key("body").w_full().gap(14.0).child(top(s));
    if !s.permitted {
        body = body.child(permission_banner());
    }
    let mut rows: Vec<El> = (0..s.saved.widgets.len()).map(|i| widget_row(s, i)).collect();
    rows.push(new_widget_row(s));
    body = body
        .child(section("Widgets"))
        .child(card("widgets", rows))
        .child(preview(s))
        .child(section(&s.widget().kind.name()))
        .child(widget_settings(s));
    if s.widget().kind == Kind::Launcher {
        body = body.child(section("Apps")).child(apps(s));
    }
    if s.widget().kind.is_custom() {
        body = body.child(section("Buttons")).child(buttons(s));
    }
    body = body
        .child(section("General"))
        .child(general(s));
    let page = col().w_full().h_full().fill(hex(BG)).padding(28.0).pt(40.0).gap(14.0)
        .child(cover(fx(gfx::GRAIN, [0.0; 4])))
        .child(col().key("page-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
        .child(footer());
    rune_kit::root(page, Vec::new())
}
