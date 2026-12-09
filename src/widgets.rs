//! The widgets: what each one puts on the trackpad and what a spot on it does. No macOS calls
//! here, so the layouts can be tested on their own.
//!
//! Positions are fractions of the trackpad: x from the left edge, y from the top edge.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Numpad,
    Windows,
    Launcher,
    /// One you built yourself: `Saved::custom[n]`, read through `crate::custom`.
    Custom(u8),
}

/// A key the numpad types.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PadKey {
    Digit(u8),
    Dot,
    Plus,
    Minus,
    Back,
    Tab,
    Enter,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Key(PadKey),
    /// Move the focused window to this part of its screen: x, y, width, height as fractions.
    Snap([f64; 4]),
    /// Open the app in this launcher slot.
    Launch(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub label: &'static str,
    /// x, y, width, height on the trackpad. Cells picked with two fingers have no area.
    pub rect: [f32; 4],
    pub action: Action,
    /// The cell found by feel: it ticks twice.
    pub home: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit {
    pub cell: usize,
    /// The finger is over the middle of the cell (or the cell has no middle to find).
    pub centered: bool,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Numpad, Kind::Windows, Kind::Launcher];

    pub fn name(self) -> String {
        match self {
            Kind::Numpad => "Numpad".into(),
            Kind::Windows => "Windows".into(),
            Kind::Launcher => "Launcher".into(),
            Kind::Custom(n) => crate::custom::with(n, |c| c.name.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Untitled".into()),
        }
    }

    pub fn detail(self) -> String {
        match self {
            Kind::Numpad => "The trackpad becomes a number pad.".into(),
            Kind::Windows => "The trackpad becomes a map of your screen.".into(),
            Kind::Launcher => "Flick toward an app to open it.".into(),
            Kind::Custom(n) => crate::custom::with(n, |c| {
                let set = c.cells.iter().filter(|b| b.action.is_set()).count();
                format!("Your own: {} by {}, {set} of {} buttons set.", c.cols, c.rows, c.cells.len())
            }).unwrap_or_default(),
        }
    }

    /// What a click does, for hints.
    pub fn verb(self) -> &'static str {
        match self {
            Kind::Numpad => "type",
            Kind::Windows => "snap",
            Kind::Launcher => "open an app",
            Kind::Custom(_) => "press a button",
        }
    }

    /// The built-in widgets' cells. A widget of your own has none here: see `custom`.
    pub fn cells(self) -> &'static [Cell] {
        match self {
            Kind::Numpad => &NUMPAD,
            Kind::Windows => &WINDOWS,
            Kind::Launcher => &LAUNCHER,
            Kind::Custom(_) => &[],
        }
    }

    pub fn is_custom(self) -> bool {
        matches!(self, Kind::Custom(_))
    }

    /// What cell `cell` is called.
    pub fn label(self, cell: usize) -> String {
        match self {
            Kind::Custom(n) => crate::custom::with(n, |c| c.cells.get(cell).map(|b| b.shown())).flatten().unwrap_or_default(),
            _ => self.cells().get(cell).map_or("", |c| c.label).to_string(),
        }
    }

    /// Cell `cell` is the one found by feel, which ticks twice.
    pub fn home(self, cell: usize) -> bool {
        match self {
            Kind::Custom(n) => crate::custom::with(n, |c| c.home() == Some(cell)).unwrap_or(false),
            _ => self.cells().get(cell).is_some_and(|c| c.home),
        }
    }

    /// The cell under these fingers (earliest finger first). `origin` is where this touch
    /// landed and `prev` the cell picked before, for the launcher, which works from both.
    pub fn hit(self, fingers: &[(f32, f32)], origin: Option<(f32, f32)>, prev: Option<usize>) -> Option<Hit> {
        let &(x, y) = fingers.first()?;
        if self == Kind::Launcher {
            let cell = crate::launcher::radial(origin.unwrap_or((x, y)), (x, y), prev)?;
            return Some(Hit { cell, centered: true });
        }
        if self == Kind::Windows && fingers.len() >= 2 {
            let col = |x: f32| ((x.clamp(0.0, 0.999) * 3.0) as usize).min(2);
            let (a, b) = (col(x), col(fingers[1].0));
            let (lo, hi) = (a.min(b), a.max(b));
            let cell = SPANS.iter().position(|s| *s == (lo, hi))?;
            return Some(Hit { cell: SPAN_FIRST + cell, centered: true });
        }
        let (x, y) = (x.clamp(0.0, 0.999), y.clamp(0.0, 0.999));
        if let Kind::Custom(n) = self {
            let (cols, rows) = crate::custom::with(n, |c| (c.cols, c.rows))?;
            return Some(grid_hit(cols, rows, x, y));
        }
        let cells = self.cells();
        let cell = cells.iter().position(|c| {
            let [cx, cy, w, h] = c.rect;
            w > 0.0 && x >= cx && x < cx + w && y >= cy && y < cy + h
        })?;
        let [cx, cy, w, h] = cells[cell].rect;
        let dx = (x - (cx + w / 2.0)).abs() / w;
        let dy = (y - (cy + h / 2.0)).abs() / h;
        Some(Hit { cell, centered: dx < CENTER && dy < CENTER })
    }
}

/// How far from a cell's middle still counts as its middle, as a fraction of the cell's size.
const CENTER: f32 = 0.27;

/// The cell of an even grid under a point (each in 0..1), row by row from the top left.
pub fn grid_hit(cols: u8, rows: u8, x: f32, y: f32) -> Hit {
    let (cols, rows) = (f32::from(cols.max(1)), f32::from(rows.max(1)));
    let (fx, fy) = (x.clamp(0.0, 0.999) * cols, y.clamp(0.0, 0.999) * rows);
    let (c, r) = (fx.floor(), fy.floor());
    let centered = (fx - c - 0.5).abs() < CENTER && (fy - r - 0.5).abs() < CENTER;
    Hit { cell: (r * cols + c) as usize, centered }
}

/// Where cell `i` of an even grid sits on the trackpad: x, y, width, height.
pub fn grid_rect(cols: u8, rows: u8, i: usize) -> [f32; 4] {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let (w, h) = (1.0 / f32::from(cols), 1.0 / f32::from(rows));
    let (c, r) = (i % usize::from(cols), i / usize::from(cols));
    [c as f32 * w, r as f32 * h, w, h]
}

const fn key(label: &'static str, col: usize, row: usize, k: PadKey) -> Cell {
    Cell { label, rect: [col as f32 * 0.25, row as f32 * 0.25, 0.25, 0.25], action: Action::Key(k), home: matches!(k, PadKey::Digit(5)) }
}

static NUMPAD: [Cell; 16] = [
    key("7", 0, 0, PadKey::Digit(7)), key("8", 1, 0, PadKey::Digit(8)), key("9", 2, 0, PadKey::Digit(9)), key("⌫", 3, 0, PadKey::Back),
    key("4", 0, 1, PadKey::Digit(4)), key("5", 1, 1, PadKey::Digit(5)), key("6", 2, 1, PadKey::Digit(6)), key("−", 3, 1, PadKey::Minus),
    key("1", 0, 2, PadKey::Digit(1)), key("2", 1, 2, PadKey::Digit(2)), key("3", 2, 2, PadKey::Digit(3)), key("+", 3, 2, PadKey::Plus),
    key("0", 0, 3, PadKey::Digit(0)), key(".", 1, 3, PadKey::Dot), key("⇥", 2, 3, PadKey::Tab), key("⏎", 3, 3, PadKey::Enter),
];

const T: f32 = 1.0 / 3.0;
const H: f64 = 0.5;
const T3: f64 = 1.0 / 3.0;

const fn zone(label: &'static str, col: usize, row: usize, frame: [f64; 4]) -> Cell {
    Cell { label, rect: [col as f32 * T, row as f32 * T, T, T], action: Action::Snap(frame), home: col == 1 && row == 1 }
}

const fn span(label: &'static str, frame: [f64; 4]) -> Cell {
    Cell { label, rect: [0.0; 4], action: Action::Snap(frame), home: false }
}

/// One finger: nine zones. Two fingers: the columns between them (see `SPANS`).
static WINDOWS: [Cell; 15] = [
    zone("Top left", 0, 0, [0.0, 0.0, H, H]), zone("Top half", 1, 0, [0.0, 0.0, 1.0, H]), zone("Top right", 2, 0, [H, 0.0, H, H]),
    zone("Left half", 0, 1, [0.0, 0.0, H, 1.0]), zone("Full screen", 1, 1, [0.0, 0.0, 1.0, 1.0]), zone("Right half", 2, 1, [H, 0.0, H, 1.0]),
    zone("Bottom left", 0, 2, [0.0, H, H, H]), zone("Bottom half", 1, 2, [0.0, H, 1.0, H]), zone("Bottom right", 2, 2, [H, H, H, H]),
    span("Left third", [0.0, 0.0, T3, 1.0]), span("Middle third", [T3, 0.0, T3, 1.0]), span("Right third", [2.0 * T3, 0.0, T3, 1.0]),
    span("Left two thirds", [0.0, 0.0, 2.0 * T3, 1.0]), span("Right two thirds", [T3, 0.0, 2.0 * T3, 1.0]), span("Full width", [0.0, 0.0, 1.0, 1.0]),
];

const fn slot(i: usize) -> Cell {
    Cell { label: crate::launcher::DIRECTIONS[i % crate::launcher::SECTORS], rect: [0.0; 4], action: Action::Launch(i), home: i % crate::launcher::SECTORS == 0 }
}

/// Inner ring then outer, each clockwise from up. Up is home.
static LAUNCHER: [Cell; crate::launcher::SLOTS] = [
    slot(0), slot(1), slot(2), slot(3), slot(4), slot(5), slot(6), slot(7),
    slot(8), slot(9), slot(10), slot(11), slot(12), slot(13), slot(14), slot(15),
];

/// Index of the first two-finger cell in `WINDOWS`.
pub const SPAN_FIRST: usize = 9;
/// The (first, last) columns each two-finger cell covers, in `WINDOWS` order.
const SPANS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (0, 2)];

#[cfg(test)]
mod tests {
    use super::*;

    fn label(kind: Kind, fingers: &[(f32, f32)]) -> &'static str {
        kind.cells()[kind.hit(fingers, None, None).unwrap().cell].label
    }

    #[test]
    fn a_grid_of_your_own_is_hit_row_by_row() {
        assert_eq!(grid_hit(3, 2, 0.1, 0.1), Hit { cell: 0, centered: false });
        assert_eq!(grid_hit(3, 2, 0.5, 0.75), Hit { cell: 4, centered: true });
        assert_eq!(grid_hit(3, 2, 1.4, 1.2).cell, 5);
        assert_eq!(grid_hit(1, 1, 0.5, 0.5), Hit { cell: 0, centered: true });
        assert_eq!(grid_rect(4, 2, 5), [0.25, 0.5, 0.25, 0.5]);
    }

    #[test]
    fn numpad_is_laid_out_like_a_number_pad() {
        assert_eq!(label(Kind::Numpad, &[(0.1, 0.1)]), "7");
        assert_eq!(label(Kind::Numpad, &[(0.375, 0.375)]), "5");
        assert_eq!(label(Kind::Numpad, &[(0.1, 0.9)]), "0");
        assert_eq!(label(Kind::Numpad, &[(0.99, 0.99)]), "⏎");
        // Off the edge still counts as the nearest cell.
        assert_eq!(label(Kind::Numpad, &[(1.2, -0.1)]), "⌫");
    }

    #[test]
    fn only_the_middle_of_a_cell_is_centered() {
        assert!(Kind::Numpad.hit(&[(0.375, 0.375)], None, None).unwrap().centered);
        assert!(!Kind::Numpad.hit(&[(0.26, 0.375)], None, None).unwrap().centered);
        assert!(!Kind::Numpad.hit(&[(0.375, 0.49)], None, None).unwrap().centered);
    }

    #[test]
    fn five_is_the_only_home_key() {
        let homes: Vec<&str> = Kind::Numpad.cells().iter().filter(|c| c.home).map(|c| c.label).collect();
        assert_eq!(homes, ["5"]);
    }

    #[test]
    fn one_finger_picks_a_zone() {
        assert_eq!(label(Kind::Windows, &[(0.1, 0.5)]), "Left half");
        assert_eq!(label(Kind::Windows, &[(0.5, 0.5)]), "Full screen");
        assert_eq!(label(Kind::Windows, &[(0.9, 0.9)]), "Bottom right");
    }

    #[test]
    fn two_fingers_span_columns() {
        assert_eq!(label(Kind::Windows, &[(0.1, 0.5), (0.2, 0.4)]), "Left third");
        assert_eq!(label(Kind::Windows, &[(0.5, 0.5), (0.9, 0.4)]), "Right two thirds");
        assert_eq!(label(Kind::Windows, &[(0.9, 0.5), (0.1, 0.4)]), "Full width");
    }

    #[test]
    fn the_launcher_picks_by_direction_from_the_landing_point() {
        let k = Kind::Launcher;
        assert_eq!(k.hit(&[(0.2, 0.3)], Some((0.2, 0.3)), None), None);
        assert_eq!(k.hit(&[(0.3, 0.3)], Some((0.2, 0.3)), None).map(|h| h.cell), Some(2));
        assert!(k.cells()[0].home && k.cells()[8].home && !k.cells()[1].home);
    }

    #[test]
    fn every_snap_stays_on_the_screen() {
        for c in Kind::Windows.cells() {
            let Action::Snap([x, y, w, h]) = c.action else { panic!("{} is not a snap", c.label) };
            assert!(x >= 0.0 && y >= 0.0 && x + w <= 1.0 + 1e-9 && y + h <= 1.0 + 1e-9, "{}", c.label);
        }
    }
}
