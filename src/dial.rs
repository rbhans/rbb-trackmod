//! The radial launcher's dial: two rings of app icons around a glossy hub, over slowly turning
//! ink. A bubble of liquid glass follows the finger, lightning runs from the hub to the app it
//! points at, and opening an app sends a shockwave through the dial.
//!
//! The full-screen overlay shown while the launcher has the trackpad and the preview in the
//! window are the same drawing, at different sizes.

use crate::gfx::{self, fx};
use crate::launcher::{self, SECTORS};
use crate::pad::{AMBER, BG, GREEN, Pad, cover, hex, ink, keycap};
use rune::tok::type_;
use rune::{Color, Cx, El, Image, ImageCache, SurfaceFit, TextStyle, col, el, row, spacer, text};
use std::f32::consts::TAU;

/// The dial's size the geometry below is written for; other sizes scale it.
const BASE: f32 = 440.0;
/// Ring radii and icon sizes at `BASE`.
const R_INNER: f32 = 110.0;
const R_OUTER: f32 = 180.0;
const ICON_INNER: f32 = 56.0;
const ICON_OUTER: f32 = 46.0;
const HUB: f32 = 52.0;
const PUCK: f32 = 19.0;
/// How far the bubble travels for a finger at the ring boundary: between the rings.
const PUCK_AT_RING: f32 = (R_INNER + R_OUTER) / 2.0;
/// Seconds the shockwave and sparkles of an opened app play.
pub const LAUNCH_FOR: f64 = 0.9;

/// Icons for each slot's app (none for an empty slot).
pub fn load_icons(cache: Option<&ImageCache>, apps: &[String]) -> Vec<Option<Image>> {
    // Through any symlink (Safari's is one), or the icon carries an alias arrow.
    apps.iter().map(|p| cache.filter(|_| !p.is_empty()).map(|c| c.app_icon(std::fs::canonicalize(p).unwrap_or_else(|_| p.into()), 64.0))).collect()
}

/// What a dial shows.
pub struct View<'a> {
    pub pad: &'a Pad,
    pub apps: &'a [String],
    pub icons: &'a [Option<Image>],
    pub running: &'a [bool],
    /// The window's preview: the slot being edited.
    pub editing: Option<usize>,
    pub t: f64,
}

impl View<'_> {
    fn app(&self, slot: usize) -> &str {
        self.apps.get(slot).map_or("", String::as_str)
    }

    /// What the hub says: the app picked, or what lifting now would do.
    fn hub_text(&self) -> (String, String) {
        // The ring shows in its effect, so the hub names just the direction.
        let way = |slot: usize| {
            let d = launcher::DIRECTIONS[slot % SECTORS];
            d[..1].to_uppercase() + &d[1..]
        };
        let p = self.pad;
        let shown = p.cell.or(p.committed(self.t).map(|c| c.0)).or(self.editing);
        match shown {
            Some(slot) if !self.app(slot).is_empty() => {
                let sub = if p.cell.is_none() && p.commit.is_some() { "Opening".into() } else { way(slot) };
                (launcher::app_name(self.app(slot)), sub)
            }
            Some(slot) => ("Empty".into(), way(slot)),
            None if p.finger.is_some() => ("Cancel".into(), "Lift here".into()),
            None => ("Launcher".into(), "Slide to an app".into()),
        }
    }
}

/// Which way the finger is heading from where it landed, as a unit vector, once it has left
/// the dead zone in the middle.
fn heading(p: &Pad) -> Option<(f32, f32)> {
    let (vx, vy) = launcher::vector(p.origin?, p.finger?);
    let len = vx.hypot(vy);
    (len > launcher::DEAD).then(|| (vx / len, vy / len))
}

/// Where slot `i`'s icon centre is, from the dial's centre, at scale `k`.
fn place(i: usize, k: f32) -> (f32, f32) {
    let r = if i < SECTORS { R_INNER } else { R_OUTER } * k;
    let a = (i % SECTORS) as f32 * TAU / SECTORS as f32;
    (r * a.sin(), -r * a.cos())
}

fn circle(key: &str, c: f32, r: f32) -> El {
    el().key(key.to_string()).absolute(c - r, c - r).size(2.0 * r, 2.0 * r).radius(r)
}

fn icon(v: &View, i: usize, c: f32, k: f32) -> El {
    let p = v.pad;
    let path = v.app(i);
    let size = if i < SECTORS { ICON_INNER } else { ICON_OUTER } * k;
    let (dx, dy) = place(i, k);
    let on = p.cell == Some(i) || (p.cell.is_none() && v.editing == Some(i));
    let launched = p.committed(v.t).filter(|c| c.0 == i).map(|c| c.1);
    let radius = size * 0.23;
    let mut tile = el().key(format!("slot-{i}")).absolute(c + dx - size / 2.0, c + dy - size / 2.0).size(size, size).radius(radius)
        .scale(if on { 1.3 } else if p.cell.is_some() { 0.9 } else { 1.0 })
        .opacity(if p.cell.is_some() && !on { 0.55 } else { 1.0 });
    match v.icons.get(i).and_then(Option::as_ref) {
        Some(img) if img.is_ready() && !img.is_not_found() => {
            tile = tile.pixels_fit(img.pixels(), SurfaceFit::Fit);
        }
        _ if path.is_empty() => {
            tile = tile.border(1.0, ink(if on { 0.5 } else { 0.14 })).center()
                .child(text("+").font(TextStyle::new(18.0 * k, 400.0)).color(ink(if on { 0.8 } else { 0.3 })));
        }
        _ => {
            let initial: String = launcher::app_name(path).chars().take(1).collect();
            tile = tile.fill(hex(BG)).border(1.0, ink(0.15)).center()
                .child(text(initial).font(TextStyle::new(20.0 * k, 600.0)).color(ink(0.8)));
        }
    }
    // The inner ring is electric, the outer ring fire.
    let outer = i >= SECTORS;
    let tint = if outer { gfx::AMBER } else { gfx::MINT };
    if on {
        let editing = v.editing.is_some() && p.cell.is_none();
        let neon = if editing { [tint, 0.7, 10.0, 0.0] } else { [tint, 1.1, 13.0, 0.0] };
        tile = tile.child(cover(fx(gfx::NEON, neon)).key(format!("slot-{i}-neon")).radius(radius).effect_bleed(34.0));
        if outer && !editing {
            tile = tile.child(cover(fx(gfx::FLAMES, [14.0 * k, 0.0, 0.0, 0.0])).key(format!("slot-{i}-flames")).radius(radius).effect_bleed(40.0));
        }
    }
    if let Some(at) = launched {
        tile = tile
            .child(cover(fx(gfx::RIPPLE, [at, gfx::INK, 0.0, 0.0])).key(format!("slot-{i}-ripple")).radius(radius).effect_bleed(40.0))
            .child(cover(fx(gfx::SPARKLES, [at, tint, 0.0, 0.0])).key(format!("slot-{i}-sparkles")).radius(radius).effect_bleed(48.0));
    }
    tile
}

fn running_dot(i: usize, c: f32, k: f32) -> El {
    let size = if i < SECTORS { ICON_INNER } else { ICON_OUTER } * k;
    let (dx, dy) = place(i, k);
    el().key(format!("running-{i}")).absolute(c + dx - 2.5, c + dy + size / 2.0 + 4.0 * k).size(5.0, 5.0).radius(2.5).fill(hex(GREEN))
        .child(cover(fx(gfx::HEARTBEAT, [gfx::GREEN, 0.0, 0.0, 0.0])).radius(2.5).effect_bleed(12.0))
}

/// The dial, `size` points across.
pub fn dial(v: &View, size: f32) -> El {
    let p = v.pad;
    let k = size / BASE;
    let c = size / 2.0;
    let ring = p.cell.map(|s| s / SECTORS);
    let mut d = el().key("dial").size(size, size);

    // A faint halo in the colour of the ring the finger is in: cool for the electric inner
    // ring, warm for the outer ring of fire.
    if let Some(n) = ring {
        let tint = if n == 0 { gfx::MINT } else { gfx::AMBER };
        d = d.child(cover(fx(gfx::GLOW, [tint, 0.18, 28.0 * k, 0.0])).key(format!("halo-{n}")).radius(c).effect_bleed(70.0 * k));
    }

    // The disc: dark glass with grain and a rim.
    d = d.child(circle("disc", c, c).fill(hex(BG)).border(1.0, ink(0.1))
        .child(cover(fx(gfx::GLASS, [0.0; 4])).radius(c))
        .child(cover(fx(gfx::GRAIN, [0.0; 4])).radius(c)));

    // The two ring tracks. The one the finger is in comes alive.
    for (n, r) in [(0, R_INNER * k), (1, R_OUTER * k)] {
        let mut track = circle(&format!("track-{n}"), c, r).border(1.0, ink(if ring == Some(n) { 0.0 } else { 0.07 }));
        if ring == Some(n) {
            track = match n {
                0 => track.child(cover(fx(gfx::VOLTAGE, [0.0; 4])).key("track-voltage").radius(r).effect_bleed(22.0)),
                _ => track.child(cover(fx(gfx::FLAMES, [20.0 * k, 0.0, 0.0, 0.0])).key("track-flames").radius(r).effect_bleed(44.0)),
            };
        }
        d = d.child(track);
    }

    // Detents between the directions, on the outer rim.
    for i in 0..SECTORS {
        let a = (i as f32 + 0.5) * TAU / SECTORS as f32;
        let r = c - 9.0 * k;
        d = d.child(el().key(format!("detent-{i}")).absolute(c + r * a.sin() - 1.5, c - r * a.cos() - 1.5).size(3.0, 3.0).radius(1.5).fill(ink(0.18)));
    }

    // Lightning from the hub to an inner-ring app the finger points at.
    if let Some(slot) = p.cell.filter(|s| *s < SECTORS) {
        let (dx, dy) = place(slot, k);
        d = d.child(cover(fx(gfx::ARC, [c, c, c + dx, c + dy])).key(format!("arc-{slot}")).effect_bleed(30.0));
    }

    for i in 0..launcher::SLOTS {
        d = d.child(icon(v, i, c, k));
        if v.running.get(i).copied().unwrap_or(false) {
            d = d.child(running_dot(i, c, k));
        }
    }

    // A shockwave through the dial from an app as it opens.
    if let Some((slot, at)) = p.committed(v.t) {
        let (dx, dy) = place(slot, k);
        d = d.child(circle("shock", c, c).key(format!("shock-{at}")).effect_backdrop(true)
            .child(cover(fx(gfx::SHOCK, [c + dx, c + dy, at, 14.0 * k])).effect_backdrop(true).radius(c)));
    }

    // A bubble of liquid glass where the finger is, bending the dial under it. Drawn under
    // the hub, so the hub stays readable when the finger is back in the middle.
    if let (Some(origin), Some(finger)) = (p.origin, p.finger) {
        let (vx, vy) = launcher::vector(origin, finger);
        let scale = PUCK_AT_RING * k / launcher::RING;
        let (mut x, mut y) = (vx * scale, vy * scale);
        let far = (c - PUCK * k - 4.0).max(1.0);
        let len = x.hypot(y);
        if len > far {
            (x, y) = (x * far / len, y * far / len);
        }
        let r = PUCK * k;
        d = d.child(circle("puck", c, r).offset(x, y)
            .child(cover(fx(gfx::LENS, [0.0; 4])).effect_backdrop(true).radius(r))
            .child(cover(el().border(1.0, ink(0.55))).radius(r))
            .child(cover(fx(gfx::RADAR, [gfx::INK, 0.0, 0.0, 0.0])).radius(r).effect_bleed(26.0)));
    }
    // The hub: a bead of liquid metal naming the pick, copper while lifting would cancel.
    let (name, sub) = v.hub_text();
    let cancel = p.finger.is_some() && p.cell.is_none();
    let hub_r = HUB * k;
    let metal = if cancel { 1.0 } else { 0.0 };
    let mut hub = circle("hub", c, hub_r).border(1.0, if cancel { hex(AMBER).alpha(0.7) } else { ink(0.35) })
        .child(cover(fx(gfx::METAL, [metal, 0.0, 0.0, 0.0])).radius(hub_r));
    // Ripples roll across the metal the way the finger is heading, and the bead leans after it.
    if let Some((dx, dy)) = heading(p) {
        for (n, phase) in [0.0, gfx::WAKE_EVERY * 0.5].into_iter().enumerate() {
            hub = hub.child(cover(fx(gfx::WAKE, [dx, dy, phase, 0.0])).key(format!("wake-{n}")).effect_backdrop(true).radius(hub_r));
        }
        hub = hub.offset(dx * 4.0 * k, dy * 4.0 * k);
    }
    if cancel {
        hub = hub.child(cover(fx(gfx::HEARTBEAT, [gfx::AMBER, 0.0, 0.0, 0.0])).key("hub-cancel").radius(hub_r).effect_bleed(20.0));
    }
    // The name sits on a dark glass pill so it reads over the metal's reflections.
    let label = col().items_center().gap(1.0 * k).px(9.0 * k).py(5.0 * k).radius(11.0 * k)
        .fill(hex(BG).alpha(0.78)).border(1.0, ink(0.12))
        .child(text(name).font(TextStyle::new(13.5 * k, 650.0)).color(ink(1.0)).truncate())
        .child(text(sub).font(TextStyle::new(8.5 * k, 520.0)).color(ink(0.6)).truncate());
    hub = hub.child(cover(col().center().px(6.0 * k).child(label)));
    d = d.child(hub);

    d
}

// ---------------------------------------------------------------------------
// The overlay
// ---------------------------------------------------------------------------

/// The full-screen overlay's state.
pub struct Dial {
    pub pad: Pad,
    pub apps: Vec<String>,
    pub icons: Vec<Option<Image>>,
    pub running: Vec<bool>,
    pub cache: Option<ImageCache>,
    /// The overlay's clock (seconds), for effect timing.
    pub t: f64,
}

impl Dial {
    pub fn new() -> Dial {
        Dial { pad: Pad::idle(crate::widgets::Kind::Launcher), apps: Vec::new(), icons: Vec::new(), running: Vec::new(), cache: None, t: 0.0 }
    }

    pub fn set_apps(&mut self, apps: Vec<String>) {
        if apps != self.apps || self.icons.len() != apps.len() {
            self.icons = load_icons(self.cache.as_ref(), &apps);
            self.apps = apps;
        }
    }
}

pub fn setup(d: &mut Dial, waker: rune::Waker) {
    d.cache = Some(ImageCache::new(waker));
    d.icons = load_icons(d.cache.as_ref(), &d.apps);
}

/// Each frame: keep the clock, and redraw while a launch plays out. (A loaded icon wakes the
/// overlay itself, through the image cache's waker.)
pub fn poll(d: &mut Dial, t: f64, _: &mut rune::Tx) -> bool {
    let was = d.pad.commit.is_some_and(|c| d.t - c.1 < LAUNCH_FOR + 0.2);
    d.t = t;
    was
}

/// The dial over a dimmed screen, with a hint below.
pub fn screen(d: &Dial) -> El {
    let v = View { pad: &d.pad, apps: &d.apps, icons: &d.icons, running: &d.running, editing: None, t: d.t };
    let hint = row().key("dial-hint").h(34.0).px(14.0).gap(10.0).radius(17.0).center_y().fill(hex(BG).alpha(0.92)).border(1.0, ink(0.08))
        .child(text("Slide toward an app, lift to open").font(type_::LABEL).color(ink(0.7)))
        .child(spacer().w(4.0))
        .child(keycap("esc"))
        .child(text("leave").font(type_::LABEL).color(ink(0.45)));
    col().key("dial-screen").w_full().h_full().center().gap(28.0).fill(Color::BLACK.alpha(0.42))
        .child(dial(&v, BASE))
        .child(hint)
}

pub fn view(d: &Dial, _: &mut Cx<Dial>) -> El {
    screen(d)
}
