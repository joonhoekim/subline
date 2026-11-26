//! What a key is bound to in `[keys.bind]`, as written there: an action's name,
//! `spawn:<command>`, `terminal:<command>`, `files`, `browser`, `cell:<n>`, `grid:<n>`,
//! `send-to-grid:<n>`, `drawer` with what it opens (`drawer:terminal`, `drawer:spawn:<command>`),
//! `drawer:<edge zone>`, or `none`.

use std::fmt;

use crate::Action;

/// The edge zones by name, an edge then its zone, as `[edges]` has them.
pub const ZONES: [&str; 12] = [
    "top.left",
    "top.center",
    "top.right",
    "bottom.left",
    "bottom.center",
    "bottom.right",
    "left.top",
    "left.center",
    "left.bottom",
    "right.top",
    "right.center",
    "right.bottom",
];

/// What is opened, as a window or in a drawer: the app the person has chosen for a kind of
/// thing, so the binding follows that choice, or a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opens {
    /// Nothing: an empty drawer, which takes the next window.
    Nothing,
    /// The terminal (`launch.terminal`, or the one found), running the command if there is one.
    Terminal(String),
    /// The default file manager.
    Files,
    /// The default web browser.
    Browser,
    Spawn(String),
}

impl Opens {
    /// As written after `drawer:`; nothing written is nothing opened.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let command = |prefix: &str| {
            text.strip_prefix(prefix)
                .map(|c| c.trim().to_owned())
                .filter(|c| !c.is_empty())
        };
        match text {
            "" => Some(Self::Nothing),
            "terminal" => Some(Self::Terminal(String::new())),
            "files" => Some(Self::Files),
            "browser" => Some(Self::Browser),
            _ => command("terminal:")
                .map(Self::Terminal)
                .or_else(|| command("spawn:").map(Self::Spawn)),
        }
    }
}

impl fmt::Display for Opens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => Ok(()),
            Self::Terminal(command) if command.is_empty() => f.write_str("terminal"),
            Self::Terminal(command) => write!(f, "terminal:{command}"),
            Self::Files => f.write_str("files"),
            Self::Browser => f.write_str("browser"),
            Self::Spawn(command) => write!(f, "spawn:{command}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    Action(Action),
    Spawn(String),
    /// A cell of the grid at hand, 1-based (`cell:<n>`).
    Cell(usize),
    /// A grid on the focused display, 1-based.
    Grid(usize),
    /// The focused window to a grid, 1-based.
    SendToGrid(usize),
    /// The terminal running a command, the default file manager or browser, as a window
    /// (`terminal:<command>`, `files`, `browser`). The terminal alone is the `terminal` action.
    Open(Opens),
    /// A drawer comes out or goes away: an edge zone's own when a zone is bound to it, else one
    /// that belongs to this binding. Coming out empty it opens what it says and takes the window
    /// that makes.
    Drawer(Opens),
    /// The drawer of an edge zone, by the zone's name (`drawer:left.bottom`): for a key.
    DrawerAt(&'static str),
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
        let numbered = |prefix: &str| {
            text.strip_prefix(prefix)
                .and_then(|n| n.trim().parse().ok())
                .filter(|&n: &usize| n >= 1)
        };
        if text.starts_with("cell:") {
            return numbered("cell:").map(Self::Cell);
        }
        if text.starts_with("grid:") {
            return numbered("grid:").map(Self::Grid);
        }
        if text.starts_with("send-to-grid:") {
            return numbered("send-to-grid:").map(Self::SendToGrid);
        }
        if text == "drawer" {
            return Some(Self::Drawer(Opens::Nothing));
        }
        if let Some(rest) = text.strip_prefix("drawer:") {
            return ZONES
                .iter()
                .find(|z| **z == rest.trim())
                .map(|z| Self::DrawerAt(z))
                .or_else(|| {
                    Opens::parse(rest)
                        .filter(|o| *o != Opens::Nothing)
                        .map(Self::Drawer)
                });
        }
        if matches!(text, "files" | "browser") || text.starts_with("terminal:") {
            return Opens::parse(text).map(Self::Open);
        }
        Action::named(text).map(Self::Action)
    }
}

/// As written in the file.
impl fmt::Display for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Action(action) => f.write_str(action.name()),
            Self::Spawn(command) => write!(f, "spawn:{command}"),
            Self::Cell(n) => write!(f, "cell:{n}"),
            Self::Grid(n) => write!(f, "grid:{n}"),
            Self::SendToGrid(n) => write!(f, "send-to-grid:{n}"),
            Self::Open(opens) => write!(f, "{opens}"),
            Self::Drawer(Opens::Nothing) => f.write_str("drawer"),
            Self::Drawer(opens) => write!(f, "drawer:{opens}"),
            Self::DrawerAt(zone) => write!(f, "drawer:{zone}"),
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
        let mut combo = Combo {
            main: false,
            shift: false,
            ctrl: false,
            alt: false,
            key,
        };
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
        for (on, name) in [
            (self.main, "Mod+"),
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if on {
                out.push_str(name);
            }
        }
        out + &self.key
    }

    fn same(&self, other: &Combo) -> bool {
        (self.main, self.shift, self.ctrl, self.alt)
            == (other.main, other.shift, other.ctrl, other.alt)
            && self.key.eq_ignore_ascii_case(&other.key)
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
        for text in [
            "focus-left",
            "spawn:foot -e htop",
            "cell:3",
            "grid:2",
            "send-to-grid:9",
            "terminal",
            "terminal:htop -d 5",
            "files",
            "browser",
            "drawer",
            "drawer:terminal",
            "drawer:terminal:htop",
            "drawer:files",
            "drawer:browser",
            "drawer:spawn:nautilus --new-window",
            "drawer:left.bottom",
            "send-to-drawer",
            "none",
        ] {
            assert_eq!(Bound::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Bound::parse(" grid: 2 "), Some(Bound::Grid(2)));
        assert_eq!(
            Bound::parse("drawer: spawn: foot -e htop "),
            Some(Bound::Drawer(Opens::Spawn("foot -e htop".into())))
        );
        assert_eq!(
            Bound::parse("drawer:terminal"),
            Some(Bound::Drawer(Opens::Terminal(String::new())))
        );
        assert_eq!(
            Bound::parse("drawer:right.top"),
            Some(Bound::DrawerAt("right.top"))
        );
        assert_eq!(
            Bound::parse("terminal"),
            Some(Bound::Action(Action::Terminal)),
            "the terminal alone is the action"
        );
        assert_eq!(
            Bound::parse("terminal:htop"),
            Some(Bound::Open(Opens::Terminal("htop".into())))
        );
        for text in [
            "cell:0",
            "grid:x",
            "send-to-grid:",
            "drawer:1",
            "drawer:1:foot",
            "drawer:nautilus",
            "drawer:spawn:",
            "terminal:",
            "send-to-drawer:1",
            "fly",
            "",
        ] {
            assert_eq!(Bound::parse(text), None, "{text}");
        }
    }
}
