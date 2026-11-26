use std::collections::BTreeMap;

/// Linux evdev key codes (xkb adds 8).
pub mod code {
    pub const ESC: u32 = 1;
    pub const BACKSPACE: u32 = 14;
    pub const TAB: u32 = 15;
    pub const ENTER: u32 = 28;
    pub(crate) const LEFTCTRL: u32 = 29;
    pub const LEFTSHIFT: u32 = 42;
    pub(crate) const LEFTALT: u32 = 56;
    pub const SPACE: u32 = 57;
    pub const F1: u32 = 59;
    pub const F11: u32 = 87;
    pub(crate) const F12: u32 = 88;
    pub const HOME: u32 = 102;
    pub const UP: u32 = 103;
    pub(crate) const PAGEUP: u32 = 104;
    pub const LEFT: u32 = 105;
    pub const RIGHT: u32 = 106;
    pub const END: u32 = 107;
    pub const DOWN: u32 = 108;
    pub(crate) const PAGEDOWN: u32 = 109;
    pub(crate) const INSERT: u32 = 110;
    pub(crate) const DELETE: u32 = 111;
    pub(crate) const LEFTMETA: u32 = 125;
}

/// US layout rows: plain, shifted, evdev code of the first key.
const US_ROWS: [(&str, &str, u32); 4] = [
    ("1234567890-=", "!@#$%^&*()_+", 2),
    ("qwertyuiop[]", "QWERTYUIOP{}", 16),
    ("asdfghjkl;'`", "ASDFGHJKL:\"~", 30),
    ("\\zxcvbnm,./", "|ZXCVBNM<>?", 43),
];

/// The key that types `c` on a US layout, and whether it needs Shift.
pub(crate) fn us_key(c: char) -> Option<(u32, bool)> {
    if c == ' ' {
        return Some((code::SPACE, false));
    }
    US_ROWS.iter().find_map(|(plain, shifted, first)| {
        let at = |s: &str| s.chars().position(|k| k == c).map(|i| first + i as u32);
        at(plain)
            .map(|k| (k, false))
            .or_else(|| at(shifted).map(|k| (k, true)))
    })
}

/// What key `code` types on a US layout, by position, whatever the active keymap says.
pub fn us_char(code: u32, shift: bool) -> Option<char> {
    US_ROWS.iter().find_map(|(plain, shifted, first)| {
        let i = code.checked_sub(*first)? as usize;
        (if shift { shifted } else { plain }).chars().nth(i)
    })
}

/// What each key position (evdev code) types in the active keymap, plain and with Shift. The
/// Latin layers' character keys show and type what it says; empty, they are the US layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Keymap(BTreeMap<u32, [Option<char>; 2]>);

impl Keymap {
    pub const US: Self = Self(BTreeMap::new());

    pub fn new(keys: impl IntoIterator<Item = (u32, [Option<char>; 2])>) -> Self {
        Self(keys.into_iter().collect())
    }

    /// What key `code` types, with Shift or not.
    pub fn char(&self, code: u32, shift: bool) -> Option<char> {
        match self.0.get(&code) {
            Some(k) => k[shift as usize],
            None => us_char(code, shift),
        }
    }

    /// The key that types `c`, and whether it needs Shift: plain first.
    pub fn key(&self, c: char) -> Option<(u32, bool)> {
        if self.0.is_empty() || c == ' ' {
            return us_key(c);
        }
        let find = |shift: bool| {
            self.0
                .iter()
                .find(|(_, k)| k[shift as usize] == Some(c))
                .map(|(code, _)| (*code, shift))
        };
        find(false).or_else(|| find(true))
    }
}

/// Keys a shape names: its name, evdev code and label.
pub(crate) fn named_keys() -> &'static [(&'static str, u32, &'static str)] {
    use code::*;
    &[
        ("esc", ESC, "Esc"),
        ("tab", TAB, "Tab"),
        ("up", UP, "↑"),
        ("down", DOWN, "↓"),
        ("left", LEFT, "←"),
        ("right", RIGHT, "→"),
        ("home", HOME, "Home"),
        ("end", END, "End"),
        ("pageup", PAGEUP, "PgUp"),
        ("pagedown", PAGEDOWN, "PgDn"),
        ("insert", INSERT, "Ins"),
        ("delete", DELETE, "Del"),
        ("f1", F1, "F1"),
        ("f2", F1 + 1, "F2"),
        ("f3", F1 + 2, "F3"),
        ("f4", F1 + 3, "F4"),
        ("f5", F1 + 4, "F5"),
        ("f6", F1 + 5, "F6"),
        ("f7", F1 + 6, "F7"),
        ("f8", F1 + 7, "F8"),
        ("f9", F1 + 8, "F9"),
        ("f10", F1 + 9, "F10"),
        ("f11", F11, "F11"),
        ("f12", F12, "F12"),
        ("menu", 127, "Menu"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn us_keys() {
        assert_eq!(us_key('c'), Some((46, false)));
        assert_eq!(us_key('C'), Some((46, true)));
        assert_eq!(us_key('~'), Some((41, true)));
        assert_eq!(us_key('\\'), Some((43, false)));
        assert_eq!(us_key('ㅊ'), None);
        assert_eq!(us_char(46, false), Some('c'));
        assert_eq!(us_char(16, true), Some('Q'));
        assert_eq!(us_char(1, false), None);
    }
}
