//! Widgets you build yourself: a grid of buttons on the trackpad, each doing one thing.
//!
//! The settings hold them (`Saved::custom`); a copy lives here too, so the engine's threads
//! and the overlay can read a widget's grid and labels without reaching into the app state.

use serde::{Deserialize, Serialize};
use std::sync::RwLock;

use crate::mac;

/// The most widgets of your own, and the largest grid.
pub const MAX: usize = 6;
pub const MAX_COLS: u8 = 5;
pub const MAX_ROWS: u8 = 4;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Custom {
    pub name: String,
    pub cols: u8,
    pub rows: u8,
    /// Row by row, from the top left. Always `cols * rows` long once loaded.
    pub cells: Vec<Button>,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Button {
    /// Shown on the trackpad. Empty: a summary of the action.
    pub label: String,
    pub action: Do,
}

/// What a button does.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Do {
    #[default]
    Nothing,
    /// Press a key with modifiers, as a keyboard shortcut.
    Keys { code: u16, mods: u64 },
    /// Type this text into the focused app.
    Text(String),
    /// Open this app.
    App(String),
    /// Open a link, or a file or folder.
    Open(String),
    /// Run a shell command.
    Shell(String),
}

/// The kinds of action, in the order the editor offers them.
pub const KINDS: [&str; 6] = ["None", "Keys", "Text", "App", "Open", "Shell"];

impl Do {
    pub fn kind(&self) -> usize {
        match self {
            Do::Nothing => 0,
            Do::Keys { .. } => 1,
            Do::Text(_) => 2,
            Do::App(_) => 3,
            Do::Open(_) => 4,
            Do::Shell(_) => 5,
        }
    }

    /// An empty action of the kind at `KINDS[i]`.
    pub fn of_kind(i: usize) -> Do {
        match i {
            1 => Do::Keys { code: crate::engine::NO_KEY, mods: 0 },
            2 => Do::Text(String::new()),
            3 => Do::App(String::new()),
            4 => Do::Open(String::new()),
            5 => Do::Shell(String::new()),
            _ => Do::Nothing,
        }
    }

    /// The action's text, for the kinds that have one.
    pub fn value(&self) -> Option<&str> {
        match self {
            Do::Text(v) | Do::App(v) | Do::Open(v) | Do::Shell(v) => Some(v),
            _ => None,
        }
    }

    pub fn set_value(&mut self, v: String) {
        match self {
            Do::Text(t) | Do::App(t) | Do::Open(t) | Do::Shell(t) => *t = v,
            _ => {}
        }
    }

    pub fn is_set(&self) -> bool {
        match self {
            Do::Nothing => false,
            Do::Keys { code, mods } => *code != crate::engine::NO_KEY || *mods != 0,
            _ => self.value().is_some_and(|v| !v.trim().is_empty()),
        }
    }

    /// A short name for the action, for a button with no label of its own.
    pub fn summary(&self) -> String {
        if !self.is_set() {
            return String::new();
        }
        match self {
            Do::Nothing => String::new(),
            Do::Keys { code, mods } => mac::hotkey_label((*code != crate::engine::NO_KEY).then_some(*code), *mods),
            Do::Text(t) => clip(t, 12),
            Do::App(p) => crate::launcher::app_name(p),
            Do::Open(u) => clip(u.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www."), 14),
            Do::Shell(c) => clip(c, 12),
        }
    }
}

fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n - 1).collect::<String>() + "…" }
}

impl Button {
    /// What the trackpad shows.
    pub fn shown(&self) -> String {
        if self.label.trim().is_empty() { self.action.summary() } else { self.label.trim().to_string() }
    }
}

impl Default for Custom {
    fn default() -> Self {
        Custom::new("My widget".into())
    }
}

impl Custom {
    /// A new widget: three by two buttons, the first few filled in as examples.
    pub fn new(name: String) -> Custom {
        let mut c = Custom { name, cols: 3, rows: 2, cells: Vec::new() };
        c.fit();
        // ⌘C, ⌘V, ⌘Z: something to try straight away.
        for (i, code) in [8u16, 9, 6].into_iter().enumerate() {
            c.cells[i].action = Do::Keys { code, mods: mac::FLAG_CMD };
        }
        c
    }

    /// Clamps the grid's size and gives it exactly one button per spot.
    pub fn fit(&mut self) {
        self.cols = self.cols.clamp(1, MAX_COLS);
        self.rows = self.rows.clamp(1, MAX_ROWS);
        self.cells.resize(usize::from(self.cols) * usize::from(self.rows), Button::default());
    }

    /// Changes the grid's size, keeping each button where it was.
    pub fn resize(&mut self, cols: u8, rows: u8) {
        let (cols, rows) = (cols.clamp(1, MAX_COLS), rows.clamp(1, MAX_ROWS));
        let mut cells = vec![Button::default(); usize::from(cols) * usize::from(rows)];
        for r in 0..rows.min(self.rows) {
            for c in 0..cols.min(self.cols) {
                let from = usize::from(r) * usize::from(self.cols) + usize::from(c);
                cells[usize::from(r) * usize::from(cols) + usize::from(c)] = self.cells.get(from).cloned().unwrap_or_default();
            }
        }
        (self.cols, self.rows, self.cells) = (cols, rows, cells);
    }

    /// The button found by feel, which ticks twice: the middle one, if the grid has one.
    pub fn home(&self) -> Option<usize> {
        (self.cols % 2 == 1 && self.rows % 2 == 1 && self.cols * self.rows > 1)
            .then(|| usize::from(self.rows / 2) * usize::from(self.cols) + usize::from(self.cols / 2))
    }
}

// ---------------------------------------------------------------------------
// The copy the engine reads
// ---------------------------------------------------------------------------

static WIDGETS: RwLock<Vec<Custom>> = RwLock::new(Vec::new());

pub fn publish(widgets: &[Custom]) {
    *WIDGETS.write().unwrap() = widgets.to_vec();
}

/// Reads widget `n`, if it exists.
pub fn with<T>(n: u8, f: impl FnOnce(&Custom) -> T) -> Option<T> {
    WIDGETS.read().unwrap().get(usize::from(n)).map(f)
}

// ---------------------------------------------------------------------------
// Doing it
// ---------------------------------------------------------------------------

/// Carries out button `cell` of widget `n`. Off the listener threads: typing a long text or
/// waiting on a command must not hold up keys and touches.
pub fn run(n: u8, cell: usize) {
    let Some(action) = with(n, |c| c.cells.get(cell).map(|b| b.action.clone())).flatten() else { return };
    if !action.is_set() {
        return;
    }
    std::thread::spawn(move || match action {
        Do::Nothing => {}
        Do::Keys { code, mods } => {
            if code != crate::engine::NO_KEY {
                mac::press(mac::Stroke { code, mods, keypad: false, ch: None });
            }
        }
        Do::Text(t) => mac::type_text(&t),
        Do::App(p) => crate::launcher::launch(&p),
        Do::Open(u) => open(&u),
        Do::Shell(c) => shell(&c),
    });
}

/// Opens a link, or a file or folder (`~` is your home folder). A bare domain is a link.
fn open(target: &str) {
    let t = target.trim();
    let home = dirs::home_dir().unwrap_or_default();
    let arg = if let Some(rest) = t.strip_prefix("~/") {
        home.join(rest).to_string_lossy().into_owned()
    } else if t.contains("://") || t.starts_with('/') || t.starts_with("mailto:") {
        t.to_string()
    } else if t.contains('.') && !t.contains(' ') {
        format!("https://{t}")
    } else {
        t.to_string()
    };
    if let Ok(mut child) = std::process::Command::new("/usr/bin/open").arg(arg).spawn() {
        let _ = child.wait();
    }
}

/// Runs a command in your login shell, from your home folder, as Terminal would.
fn shell(cmd: &str) {
    let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let home = dirs::home_dir().unwrap_or_else(|| "/".into());
    if let Ok(mut child) = std::process::Command::new(sh).args(["-lc", cmd]).current_dir(home)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()
    {
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_keeps_buttons_in_place() {
        let mut c = Custom::new("t".into());
        c.cells[4].label = "middle".into();
        c.resize(4, 3);
        assert_eq!(c.cells.len(), 12);
        assert_eq!(c.cells[5].label, "middle");
        assert!(matches!(c.cells[0].action, Do::Keys { code: 8, .. }));
        c.resize(1, 1);
        assert_eq!(c.cells.len(), 1);
        assert!(matches!(c.cells[0].action, Do::Keys { code: 8, .. }));
    }

    #[test]
    fn only_odd_grids_have_a_middle() {
        let mut c = Custom::new("t".into());
        assert_eq!(c.home(), None);
        c.resize(3, 3);
        assert_eq!(c.home(), Some(4));
        c.resize(5, 1);
        assert_eq!(c.home(), Some(2));
        c.resize(1, 1);
        assert_eq!(c.home(), None);
    }

    #[test]
    fn a_button_shows_its_label_or_what_it_does() {
        let mut b = Button { label: String::new(), action: Do::Keys { code: 8, mods: mac::FLAG_CMD } };
        assert_eq!(b.shown(), "⌘C");
        b.action = Do::Open("https://www.example.com/a/long/path".into());
        assert_eq!(b.shown(), "example.com/a…");
        b.label = " Docs ".into();
        assert_eq!(b.shown(), "Docs");
        assert_eq!(Button::default().shown(), "");
    }
}
