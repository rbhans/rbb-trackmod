//! Drawing the trackpad as a widget sees it: the numpad's keys or the screen's zones, the
//! finger on it and the cell it picks. The overlay shown while a widget has the trackpad and
//! the preview in the window are the same drawing.

use crate::engine::Update;
use crate::gfx::{self, fx};
use crate::widgets::{Action, Kind, SPAN_FIRST};
use rune::tok::type_;
use rune::{Color, Cx, El, TextStyle, col, el, row, spacer, text};

// robboborben.xyz brand colours, as in rbb-keystroke: paper, soft, line, green-bright, green,
// ink, and a warm warning tone.
pub const BG: &str = "#181818";
pub const CARD: &str = "#202020";
pub const LINE: &str = "#303030";
pub const GREEN: &str = "#6d9b7f";
pub const DEEP_GREEN: &str = "#315c45";
pub const INK: &str = "#f0f0e9";
pub const AMBER: &str = "#d9805f";

pub fn hex(s: &str) -> Color {
    rune::color::hex(s).unwrap_or(Color::WHITE)
}

pub fn ink(a: f32) -> Color {
    hex(INK).alpha(a)
}

/// Pins an element over its parent's whole padding box.
pub fn cover(e: El) -> El {
    e.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// A small key label.
pub fn keycap(label: &str) -> El {
    row().h(20.0).px(6.0).radius(5.0).center_y().fill(ink(0.1)).child(text(label.to_string()).font(type_::LABEL).color(ink(0.8)))
}

/// Seconds a cell's ripple and sparkles last after it is acted on.
const COMMIT_FOR: f64 = 0.9;
const KEY_FONT: TextStyle = TextStyle::new(17.0, 560.0);
const CUSTOM_FONT: TextStyle = TextStyle::new(13.0, 560.0);
const PICK_FONT: TextStyle = TextStyle::new(20.0, 620.0);

/// What a trackpad drawing shows.
#[derive(Clone, PartialEq, Debug)]
pub struct Pad {
    pub kind: Kind,
    pub engaged: bool,
    pub cell: Option<usize>,
    pub centered: bool,
    pub finger: Option<(f32, f32)>,
    pub finger2: Option<(f32, f32)>,
    /// Where this touch landed (the launcher's centre).
    pub origin: Option<(f32, f32)>,
    /// The last cell acted on, and when (on the clock of the surface drawing it).
    pub commit: Option<(usize, f64)>,
}

impl Pad {
    pub fn idle(kind: Kind) -> Pad {
        Pad { kind, engaged: false, cell: None, centered: false, finger: None, finger2: None, origin: None, commit: None }
    }

    /// Takes the engine's news. `t` is the clock of the surface this is drawn on.
    pub fn apply(&mut self, u: Update, t: f64) {
        let commit = match u.commit {
            Some(cell) => Some((cell, t)),
            None => self.commit.filter(|_| u.engaged && u.kind == self.kind),
        };
        *self = Pad { kind: u.kind, engaged: u.engaged, cell: u.cell, centered: u.centered, finger: u.finger, finger2: u.finger2, origin: u.origin, commit };
    }

    /// The cell whose ripple is still running.
    pub fn committed(&self, t: f64) -> Option<(usize, f32)> {
        self.commit.filter(|c| t - c.1 < COMMIT_FOR).map(|c| (c.0, c.1 as f32))
    }

    /// True while something drawn only for a while is still showing.
    pub fn settling(&self, t: f64) -> bool {
        self.commit.is_some_and(|c| t - c.1 < COMMIT_FOR + 0.2)
    }

    /// The name of what is picked, or of what was just done.
    pub fn picked(&self, t: f64) -> Option<String> {
        let cell = self.cell.or(self.committed(t).map(|c| c.0))?;
        let label = self.kind.label(cell);
        Some(if label.is_empty() { "Nothing set".into() } else { label })
    }
}

fn finger_dot(key: &str, at: (f32, f32), w: f32, h: f32) -> El {
    const R: f32 = 8.0;
    let (x, y) = ((at.0.clamp(0.0, 1.0) * w - R).clamp(0.0, w - 2.0 * R), (at.1.clamp(0.0, 1.0) * h - R).clamp(0.0, h - 2.0 * R));
    el().key(key.to_string()).absolute(x, y).size(2.0 * R, 2.0 * R).radius(R).fill(ink(0.12)).border(1.5, ink(0.9))
        .child(cover(fx(gfx::RADAR, [gfx::INK, 0.0, 0.0, 0.0])).radius(R).effect_bleed(28.0))
}

/// The burst a cell gives when it is acted on.
fn burst(key: &str, at: f32, radius: f32) -> [El; 2] {
    [
        cover(fx(gfx::RIPPLE, [at, gfx::INK, 0.0, 0.0])).key(format!("{key}-ripple")).radius(radius),
        cover(fx(gfx::SPARKLES, [at, gfx::INK, 0.0, 0.0])).key(format!("{key}-sparkles")).radius(radius).effect_bleed(34.0),
    ]
}

/// One key of a grid: where it is, what it says, whether it is the home key, and whether it
/// stands out (the numpad's digits) or sits back (its other keys, and empty buttons).
struct Key {
    rect: [f32; 4],
    label: String,
    home: bool,
    strong: bool,
}

fn numpad(p: &Pad, w: f32, h: f32, t: f64) -> Vec<El> {
    let keys = p.kind.cells().iter().map(|c| Key {
        rect: c.rect,
        label: c.label.to_string(),
        home: c.home,
        strong: matches!(c.action, Action::Key(crate::widgets::PadKey::Digit(_))),
    });
    grid(p, keys.collect(), KEY_FONT, w, h, t)
}

/// A widget of your own: its buttons, labelled with what they do.
fn custom(p: &Pad, n: u8, w: f32, h: f32, t: f64) -> Vec<El> {
    let keys = crate::custom::with(n, |c| {
        let home = c.home();
        c.cells.iter().enumerate().map(|(i, b)| Key {
            rect: crate::widgets::grid_rect(c.cols, c.rows, i),
            label: b.shown(),
            home: home == Some(i),
            strong: b.action.is_set(),
        }).collect()
    }).unwrap_or_default();
    grid(p, keys, CUSTOM_FONT, w, h, t)
}

fn grid(p: &Pad, keys: Vec<Key>, font: TextStyle, w: f32, h: f32, t: f64) -> Vec<El> {
    const GAP: f32 = 3.0;
    const EDGE: f32 = 7.0;
    let (iw, ih) = (w - 2.0 * EDGE, h - 2.0 * EDGE);
    let committed = p.committed(t);
    keys.into_iter().enumerate().map(|(i, c)| {
        let [cx, cy, cw, ch] = c.rect;
        let (x, y, cw, ch) = (EDGE + cx * iw + GAP, EDGE + cy * ih + GAP, cw * iw - 2.0 * GAP, ch * ih - 2.0 * GAP);
        let on = p.cell == Some(i);
        let digit = c.strong;
        let mut k = row().key(format!("key-{i}")).absolute(x, y).size(cw, ch).radius(9.0).center().px(6.0)
            .fill(if on { hex(DEEP_GREEN).alpha(if p.centered { 0.95 } else { 0.6 }) } else { ink(if digit { 0.06 } else { 0.03 }) })
            .border(1.0, if on { hex(GREEN) } else { ink(0.07) });
        if on {
            let (strength, reach) = if p.centered { (1.15, 13.0) } else { (0.45, 8.0) };
            k = k.child(cover(fx(gfx::NEON, [gfx::GREEN, strength, reach, 0.0])).key(format!("key-{i}-neon")).radius(9.0).effect_bleed(30.0));
        } else if c.home {
            k = k.child(cover(fx(gfx::AURA, [gfx::GREEN, 0.32, 8.0, 0.0])).key("home-aura").radius(9.0).effect_bleed(22.0));
        }
        if let Some((_, at)) = committed.filter(|c| c.0 == i) {
            for e in burst(&format!("key-{i}"), at, 9.0) {
                k = k.child(e);
            }
        }
        k = k.child(text(c.label).font(font).color(if on { ink(1.0) } else { ink(if digit { 0.82 } else { 0.5 }) }).truncate());
        if c.home {
            // The bump you feel for on a real number pad's 5.
            k = k.child(el().key("home-bar").absolute((cw - 14.0) / 2.0, ch - 9.0).size(14.0, 2.5).radius(1.25).fill(hex(GREEN).alpha(if on { 1.0 } else { 0.75 })));
        }
        k
    }).collect()
}

fn windows(p: &Pad, w: f32, h: f32, t: f64) -> Vec<El> {
    const BAR: f32 = 16.0;
    const EDGE: f32 = 5.0;
    let mut out = Vec::new();
    // The screen: a menu bar, then the area windows can use.
    out.push(row().key("menu-bar").absolute(EDGE + 2.0, EDGE).size(w - 2.0 * EDGE - 4.0, 9.0).radius(4.5).px(7.0).gap(3.0).center_y().fill(ink(0.07))
        .child(el().size(4.0, 4.0).radius(2.0).fill(ink(0.35)))
        .child(el().size(14.0, 2.5).radius(1.25).fill(ink(0.18)))
        .child(el().size(10.0, 2.5).radius(1.25).fill(ink(0.18))));
    let area = [EDGE, BAR, w - 2.0 * EDGE, h - BAR - EDGE];
    let two = p.finger2.is_some() || p.cell.is_some_and(|c| c >= SPAN_FIRST);
    if two {
        for i in 1..3 {
            out.push(el().key(format!("third-{i}")).absolute(w * i as f32 / 3.0, BAR + 4.0).size(1.0, h - BAR - EDGE - 8.0).fill(ink(0.12)));
        }
    }
    if !two {
        // Where each zone's middle is: the spots that tick.
        for (i, c) in p.kind.cells().iter().take(SPAN_FIRST).enumerate() {
            let [cx, cy, cw, ch] = c.rect;
            let on = p.cell == Some(i);
            let r = if on || c.home { 3.0 } else { 2.0 };
            let mut dot = el().key(format!("zone-{i}")).absolute((cx + cw / 2.0) * w - r, (cy + ch / 2.0) * h - r).size(2.0 * r, 2.0 * r).radius(r)
                .fill(if on { ink(0.95) } else if c.home { hex(GREEN).alpha(0.9) } else { ink(0.22) });
            if c.home && p.cell.is_none() {
                dot = dot.child(cover(fx(gfx::AURA, [gfx::GREEN, 0.55, 8.0, 0.0])).key("home-aura").radius(r).effect_bleed(20.0));
            }
            out.push(dot);
        }
    }
    let committed = p.committed(t);
    let shown = p.cell.or(committed.map(|c| c.0));
    if let Some(Action::Snap(part)) = shown.map(|c| p.kind.cells()[c].action) {
        let part = part.map(|v| v as f32);
        let (x, y, fw, fh) = (area[0] + area[2] * part[0] + 2.0, area[1] + area[3] * part[1] + 2.0, area[2] * part[2] - 4.0, area[3] * part[3] - 4.0);
        let live = p.cell.is_some();
        let mut frame = col().key("target").absolute(x, y).size(fw, fh).radius(7.0)
            .fill(hex(DEEP_GREEN).alpha(if live && p.centered { 0.7 } else { 0.4 }))
            .border(1.5, hex(GREEN));
        if live {
            let (strength, reach) = if p.centered { (1.1, 13.0) } else { (0.45, 8.0) };
            frame = frame.child(cover(fx(gfx::NEON, [gfx::GREEN, strength, reach, 0.0])).key("target-neon").radius(7.0).effect_bleed(30.0));
        }
        if let Some((_, at)) = committed {
            for e in burst("target", at, 7.0) {
                frame = frame.child(e);
            }
        }
        // A window's title bar.
        frame = frame.child(row().w_full().h(11.0).px(6.0).gap(3.0).center_y()
            .child(el().size(3.5, 3.5).radius(1.75).fill(ink(0.75)))
            .child(el().size(3.5, 3.5).radius(1.75).fill(ink(0.45)))
            .child(el().size(3.5, 3.5).radius(1.75).fill(ink(0.45))));
        out.push(frame);
    }
    out
}

/// The trackpad, `w` by `h` points, as the widget in `p` sees it.
pub fn surface(p: &Pad, w: f32, h: f32, t: f64) -> El {
    const R: f32 = 16.0;
    let mut s = el().key(format!("pad-{:?}", p.kind)).size(w, h).radius(R).border(1.0, if p.engaged { hex(GREEN).alpha(0.5) } else { hex(LINE) })
        .child(cover(fx(gfx::GLASS, [0.0; 4])).radius(R));
    if p.engaged {
        s = s.child(cover(fx(gfx::SHIMMER, [0.0; 4])).key("shimmer").radius(R));
    }
    let cells = match p.kind {
        Kind::Numpad => numpad(p, w, h, t),
        Kind::Windows | Kind::Launcher => windows(p, w, h, t),
        Kind::Custom(n) => custom(p, n, w, h, t),
    };
    for c in cells {
        s = s.child(c);
    }
    for (key, at) in [("finger", p.finger), ("finger-2", p.finger2)] {
        if let Some(at) = at {
            s = s.child(finger_dot(key, at, w, h));
        }
    }
    s
}

// ---------------------------------------------------------------------------
// The overlay
// ---------------------------------------------------------------------------

/// The overlay's state: the trackpad, and what a lift does.
pub struct Hud {
    pub pad: Pad,
    pub on_lift: bool,
    /// The overlay's clock (seconds), for effect timing.
    pub t: f64,
}

const PAD: (f32, f32) = (324.0, 216.0);
const PANEL: (f32, f32) = (PAD.0 + 36.0, PAD.1 + 118.0);
/// The overlay window: the panel plus room for its glow.
pub const HUD_SIZE: (f32, f32) = (PANEL.0 + 96.0, PANEL.1 + 96.0);

/// Each frame: keep the clock, and redraw while a burst runs out.
pub fn hud_poll(h: &mut Hud, t: f64, _: &mut rune::Tx) -> bool {
    let was = h.pad.settling(h.t);
    h.t = t;
    was
}

pub fn hud_view(h: &Hud, _: &mut Cx<Hud>) -> El {
    row().key("hud").w_full().h_full().center().child(hud_panel(h))
}

/// The overlay's panel.
pub fn hud_panel(h: &Hud) -> El {
    let p = &h.pad;
    const R: f32 = 26.0;
    let dot = el().size(7.0, 7.0).radius(3.5).fill(hex(GREEN))
        .child(cover(fx(gfx::HEARTBEAT, [gfx::GREEN, 0.0, 0.0, 0.0])).radius(3.5).effect_bleed(18.0));
    let head = row().w_full().h(24.0).gap(9.0).center_y()
        .child(dot)
        .child(text(p.kind.name()).font(type_::TITLE).color(ink(1.0)))
        .child(spacer())
        .child(keycap("esc"))
        .child(text("leave").font(type_::LABEL).color(ink(0.45)));
    let hint = match (p.kind, h.on_lift) {
        (Kind::Numpad, false) => "Slide to a key, click to type",
        (Kind::Numpad, true) => "Slide to a key, lift or click to type",
        (Kind::Windows, false) => "One finger for zones, two for thirds, click to snap",
        (Kind::Windows, true) => "One finger for zones, two for thirds, lift to snap",
        (Kind::Launcher, _) => "Slide toward an app",
        (Kind::Custom(_), false) => "Slide to a button, click to press it",
        (Kind::Custom(_), true) => "Slide to a button, lift or click to press it",
    };
    let foot = match p.picked(h.t) {
        Some(label) => row().key("picked").w_full().h(30.0).gap(10.0).center_y()
            .child(text(label).font(PICK_FONT).color(ink(1.0)))
            .child(spacer())
            .child(text(if p.cell.is_none() { "Done" } else if p.centered { "Centred" } else { "" }).font(type_::LABEL).color(hex(GREEN))),
        None => row().key("hint").w_full().h(30.0).center_y().child(text(hint).font(type_::BODY).color(ink(0.5)).truncate()),
    };
    col().key("panel").size(PANEL.0, PANEL.1).radius(R).fill(hex(BG).alpha(0.96)).px(18.0).pt(16.0).pb(14.0).gap(12.0)
        .child(cover(fx(gfx::GLOW, [gfx::GREEN, 0.22, 20.0, 0.0])).key("panel-glow").radius(R).effect_bleed(46.0))
        .child(cover(fx(gfx::GRAIN, [0.0; 4])).radius(R))
        .child(cover(fx(gfx::LIVE_BORDER, [1.5, 0.0, 0.0, 0.0])).key("panel-border").radius(R))
        .child(head)
        .child(surface(p, PAD.0, PAD.1, h.t))
        .child(foot)
}
