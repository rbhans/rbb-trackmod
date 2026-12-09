//! The radial launcher's geometry and its apps. Where the finger lands is the centre; the
//! direction it slides picks one of eight apps, and how far picks the inner or outer ring.
//! No Rune or AppKit here, so the geometry can be tested on its own.

use std::f32::consts::TAU;
use std::path::Path;

/// Eight directions times two rings.
pub const SLOTS: usize = 16;
pub const SECTORS: usize = 8;

/// The trackpad is wider than it is tall (a Magic Trackpad and most MacBook trackpads are
/// about 1.45 : 1). Distances are measured in trackpad heights, so x is stretched to match.
pub const ASPECT: f32 = 1.45;
/// Closer than this to where the finger landed is the centre: lifting there cancels.
pub const DEAD: f32 = 0.07;
/// Farther than this is the outer ring.
pub const RING: f32 = 0.24;
/// How far past a boundary the finger must go before the pick changes, so a finger resting on
/// a boundary doesn't tick over and over.
const HYST_D: f32 = 0.015;
const HYST_A: f32 = 0.07;

pub const DIRECTIONS: [&str; SECTORS] = ["up", "up right", "right", "down right", "down", "down left", "left", "up left"];

/// The finger's offset from where it landed, in trackpad heights, y pointing down.
pub fn vector(origin: (f32, f32), finger: (f32, f32)) -> (f32, f32) {
    ((finger.0 - origin.0) * ASPECT, finger.1 - origin.1)
}

/// The slot the finger picks (`None`: the centre). `prev` is the slot picked before, which
/// keeps the pick steady near boundaries.
pub fn radial(origin: (f32, f32), finger: (f32, f32), prev: Option<usize>) -> Option<usize> {
    let (dx, dy) = vector(origin, finger);
    let d = dx.hypot(dy);
    let dead = if prev.is_some() { DEAD - HYST_D } else { DEAD + HYST_D };
    if d < dead {
        return None;
    }
    let ring = match prev.map(|p| p / SECTORS) {
        Some(1) => usize::from(d > RING - HYST_D),
        _ => usize::from(d > RING + HYST_D),
    };
    // 0 is straight up, turning clockwise.
    let angle = dx.atan2(-dy).rem_euclid(TAU);
    let step = TAU / SECTORS as f32;
    let mut sector = (angle / step).round() as usize % SECTORS;
    if let Some(p) = prev.map(|p| p % SECTORS).filter(|p| *p != sector) {
        let off = (angle - p as f32 * step).rem_euclid(TAU);
        let off = off.min(TAU - off);
        if off < step / 2.0 + HYST_A {
            sector = p;
        }
    }
    Some(ring * SECTORS + sector)
}

/// Where a slot is, for people: "Inner ring, up right".
pub fn slot_name(slot: usize) -> String {
    let ring = if slot < SECTORS { "Inner" } else { "Outer" };
    format!("{ring} ring, {}", DIRECTIONS[slot % SECTORS])
}

/// The name an app goes by: its bundle's name without ".app".
pub fn app_name(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Apps for a new launcher: common ones this Mac has, inner ring first, clockwise from up.
pub fn defaults() -> Vec<String> {
    const WANT: [&[&str]; SLOTS] = [
        &["/Applications/Safari.app"],
        &["/System/Applications/Messages.app"],
        &["/System/Applications/Mail.app"],
        &["/System/Applications/Calendar.app"],
        &["/System/Library/CoreServices/Finder.app"],
        &["/System/Applications/Music.app"],
        &["/System/Applications/Notes.app"],
        &["/System/Applications/System Settings.app"],
        &["/System/Applications/Utilities/Terminal.app"],
        &["/System/Applications/Photos.app"],
        &["/System/Applications/Maps.app"],
        &["/System/Applications/Reminders.app"],
        &["/System/Applications/Preview.app"],
        &["/System/Applications/Calculator.app"],
        &["/System/Applications/App Store.app"],
        &["/System/Applications/FaceTime.app"],
    ];
    WANT.iter().map(|paths| paths.iter().find(|p| Path::new(p).exists()).map(|p| p.to_string()).unwrap_or_default()).collect()
}

/// Opens the app, or brings it to the front if it is running.
pub fn launch(path: &str) {
    if path.is_empty() {
        return;
    }
    if let Ok(mut child) = std::process::Command::new("open").arg("-a").arg(path).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Paths compare equal whatever trailing slash they carry.
pub fn same_app(a: &str, b: &str) -> bool {
    !a.is_empty() && a.trim_end_matches('/') == b.trim_end_matches('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: (f32, f32) = (0.5, 0.5);

    fn at(dx: f32, dy: f32) -> (f32, f32) {
        (O.0 + dx / ASPECT, O.1 + dy)
    }

    #[test]
    fn landing_is_the_centre() {
        assert_eq!(radial(O, O, None), None);
        assert_eq!(radial(O, at(0.03, 0.0), None), None);
    }

    #[test]
    fn directions_go_clockwise_from_up() {
        assert_eq!(radial(O, at(0.0, -0.15), None), Some(0));
        assert_eq!(radial(O, at(0.11, -0.11), None), Some(1));
        assert_eq!(radial(O, at(0.15, 0.0), None), Some(2));
        assert_eq!(radial(O, at(0.0, 0.15), None), Some(4));
        assert_eq!(radial(O, at(-0.15, 0.0), None), Some(6));
        assert_eq!(radial(O, at(-0.11, -0.11), None), Some(7));
    }

    #[test]
    fn far_is_the_outer_ring() {
        assert_eq!(radial(O, at(0.0, -0.35), None), Some(8));
        assert_eq!(radial(O, at(0.35, 0.0), None), Some(10));
    }

    #[test]
    fn the_pick_holds_near_a_boundary() {
        // Just past the boundary between up and up right, coming from up: still up.
        let a = TAU / 16.0 + 0.03;
        let p = at(0.15 * a.sin(), -0.15 * a.cos());
        assert_eq!(radial(O, p, None), Some(1));
        assert_eq!(radial(O, p, Some(0)), Some(0));
        // Just past the ring boundary, coming from the outer ring: still outer.
        assert_eq!(radial(O, at(0.0, -0.235), None), Some(0));
        assert_eq!(radial(O, at(0.0, -0.235), Some(8)), Some(8));
    }

    #[test]
    fn every_slot_has_a_name() {
        assert_eq!(slot_name(0), "Inner ring, up");
        assert_eq!(slot_name(13), "Outer ring, down left");
        assert_eq!(app_name("/Applications/Safari.app"), "Safari");
    }
}
