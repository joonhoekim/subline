//! What a key is bound to in `[keys.bind]`, as written there: an action's name,
//! `spawn:<command>`, `workspace:<n>`, `grid:<n>`, `send-to-grid:<n>`, or `none`.

use std::fmt;

use crate::Action;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    /// One of [`crate::ACTIONS`], by its name.
    Action(&'static str),
    Spawn(String),
    /// A cell of the grid at hand, 1-based (`workspace:<n>`).
    Cell(usize),
    /// A grid on the focused display, 1-based.
    Grid(usize),
    /// The focused window to a grid, 1-based.
    SendToGrid(usize),
    /// `none`: the built-in binding for the keys is turned off.
    Unbind,
}

impl Bound {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text == "none" {
            return Some(Self::Unbind);
        }
        if let Some(command) = text.strip_prefix("spawn:") {
            return Some(Self::Spawn(command.trim().to_owned()));
        }
        let numbered = |prefix: &str| text.strip_prefix(prefix).and_then(|n| n.trim().parse().ok()).filter(|&n: &usize| n >= 1);
        if text.starts_with("workspace:") {
            return numbered("workspace:").map(Self::Cell);
        }
        if text.starts_with("grid:") {
            return numbered("grid:").map(Self::Grid);
        }
        if text.starts_with("send-to-grid:") {
            return numbered("send-to-grid:").map(Self::SendToGrid);
        }
        Action::get(text).map(|a| Self::Action(a.name))
    }
}

/// As written in the file.
impl fmt::Display for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Action(name) => f.write_str(name),
            Self::Spawn(command) => write!(f, "spawn:{command}"),
            Self::Cell(n) => write!(f, "workspace:{n}"),
            Self::Grid(n) => write!(f, "grid:{n}"),
            Self::SendToGrid(n) => write!(f, "send-to-grid:{n}"),
            Self::Unbind => f.write_str("none"),
        }
    }
}

/// A key combination as its modifiers and key name ("Mod+Shift+J": `main` and `shift`, "J").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    /// The Mod key (`Mod` or `Super` in the file).
    pub main: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub key: String,
}

impl Combo {
    /// `None` when a modifier is unknown or the key is missing.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop()?.to_owned();
        let mut combo = Combo { main: false, shift: false, ctrl: false, alt: false, key };
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "mod" | "super" => combo.main = true,
                "shift" => combo.shift = true,
                "ctrl" | "control" => combo.ctrl = true,
                "alt" => combo.alt = true,
                _ => return None,
            }
        }
        (!combo.key.is_empty()).then_some(combo)
    }

    /// As written in the file: "Mod+Shift+J".
    pub fn text(&self) -> String {
        let mut out = String::new();
        for (on, name) in [(self.main, "Mod+"), (self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                out.push_str(name);
            }
        }
        out + &self.key
    }

    fn same(&self, other: &Combo) -> bool {
        (self.main, self.shift, self.ctrl, self.alt) == (other.main, other.shift, other.ctrl, other.alt) && self.key.eq_ignore_ascii_case(&other.key)
    }
}

/// Whether two key combinations name the same keys.
pub fn same_combo(a: &str, b: &str) -> bool {
    match (Combo::parse(a), Combo::parse(b)) {
        (Some(a), Some(b)) => a.same(&b),
        _ => a.trim().eq_ignore_ascii_case(b.trim()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_read_is_written_back() {
        for text in ["focus-column-left", "spawn:foot -e htop", "workspace:3", "grid:2", "send-to-grid:9", "none"] {
            assert_eq!(Bound::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Bound::parse(" grid: 2 "), Some(Bound::Grid(2)));
        for text in ["workspace:0", "grid:x", "send-to-grid:", "fly", ""] {
            assert_eq!(Bound::parse(text), None, "{text}");
        }
    }
}
