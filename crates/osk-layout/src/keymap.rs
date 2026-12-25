use std::collections::{BTreeMap, BTreeSet, HashMap};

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
pub fn us_key(c: char) -> Option<(u32, bool)> {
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

/// A key press: the key's evdev code, and what is held with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stroke {
    pub code: u32,
    pub shift: bool,
    /// AltGr, or whatever key the keymap has for its third level (`Keymap::level3`).
    pub level3: bool,
}

impl Stroke {
    pub const fn plain(code: u32) -> Self {
        Self {
            code,
            shift: false,
            level3: false,
        }
    }
}

/// How many levels of a key are looked at: plain, Shift, AltGr, and both.
pub const LEVELS: usize = 4;

/// What each key position (evdev code) types in the active keymap, by level.
#[derive(Debug, Clone, PartialEq)]
pub struct Keymap {
    name: String,
    keys: BTreeMap<u32, [Option<String>; LEVELS]>,
    level3: Option<u32>,
    /// The press that types each text, the fewest modifiers first.
    strokes: HashMap<String, Stroke>,
    /// The dead keys, by code and level.
    dead: BTreeSet<(u32, usize)>,
}

/// Characters some keymaps give for what is written with several; apps take them apart with the
/// Compose table, in which each stands alone.
const LIGATURES: [(char, &str); 9] = [
    ('\u{fef5}', "\u{644}\u{622}"),
    ('\u{fef7}', "\u{644}\u{623}"),
    ('\u{fef9}', "\u{644}\u{625}"),
    ('\u{fefb}', "\u{644}\u{627}"),
    ('\u{17fb}', "\u{17bb}\u{17c7}"),
    ('\u{17fc}', "\u{17bb}\u{17c6}"),
    ('\u{17fd}', "\u{17c1}\u{17c7}"),
    ('\u{17fe}', "\u{17c4}\u{17c7}"),
    ('\u{17ff}', "\u{17b6}\u{17c6}"),
];

impl Keymap {
    /// `name` is the layout's, in words. `level3` is the key held for the third and fourth
    /// levels; without one they cannot be typed.
    pub fn new(
        name: &str,
        keys: impl IntoIterator<Item = (u32, [Option<char>; LEVELS])>,
        level3: Option<u32>,
    ) -> Self {
        let written = |c: char| {
            LIGATURES
                .iter()
                .find(|(one, _)| *one == c)
                .map_or_else(|| c.to_string(), |(_, several)| (*several).to_owned())
        };
        let mut keymap = Self {
            name: name.to_owned(),
            keys: keys
                .into_iter()
                .map(|(code, levels)| (code, levels.map(|c| c.map(written))))
                .collect(),
            level3,
            strokes: HashMap::from([(" ".to_owned(), Stroke::plain(code::SPACE))]),
            dead: BTreeSet::new(),
        };
        let reached = if level3.is_some() { LEVELS } else { 2 };
        for level in 0..reached {
            for (&code, levels) in &keymap.keys {
                if let Some(text) = &levels[level] {
                    keymap.strokes.entry(text.clone()).or_insert(Stroke {
                        code,
                        shift: level % 2 == 1,
                        level3: level > 1,
                    });
                }
            }
        }
        keymap
    }

    pub fn us() -> Self {
        let keys = US_ROWS.iter().flat_map(|(plain, shifted, first)| {
            plain
                .chars()
                .zip(shifted.chars())
                .enumerate()
                .map(move |(i, (p, s))| (first + i as u32, [Some(p), Some(s), None, None]))
        });
        Self::new("English", keys, None)
    }

    /// With these keys, by code and level, dead: what they show goes on the next letter.
    pub fn with_dead(mut self, dead: BTreeSet<(u32, usize)>) -> Self {
        self.dead = dead;
        self
    }

    pub fn is_dead(&self, code: u32, level: usize) -> bool {
        self.dead.contains(&(code, level))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn level3(&self) -> Option<u32> {
        self.level3
    }

    /// What key `code` types at `level`; at the third and fourth only where a key reaches them.
    pub fn text(&self, code: u32, level: usize) -> Option<&str> {
        if level > 1 && self.level3.is_none() {
            return None;
        }
        self.keys.get(&code)?[level].as_deref()
    }

    /// The press that types `text`, the fewest modifiers first.
    pub fn stroke(&self, text: &str) -> Option<Stroke> {
        self.strokes.get(text).copied()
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
        assert_eq!(
            Keymap::us().stroke("C"),
            Some(Stroke {
                code: 46,
                shift: true,
                level3: false
            })
        );
        assert_eq!(Keymap::us().stroke(" "), Some(Stroke::plain(code::SPACE)));
        assert_eq!(us_char(46, false), Some('c'));
        assert_eq!(us_char(16, true), Some('Q'));
        assert_eq!(us_char(1, false), None);
    }

    #[test]
    fn a_level_no_key_reaches_is_not_typed() {
        let keys = [(38, [Some('l'), Some('L'), Some('ł'), Some('Ł')])];
        let pl = Keymap::new("Polish", keys, Some(100));
        assert_eq!(
            pl.stroke("Ł"),
            Some(Stroke {
                code: 38,
                shift: true,
                level3: true
            })
        );
        assert_eq!(Keymap::new("Polish", keys, None).stroke("ł"), None);
    }

    #[test]
    fn a_ligature_is_written_out() {
        let ar = Keymap::new("Arabic", [(48, [Some('\u{fefb}'), None, None, None])], None);
        assert_eq!(ar.text(48, 0), Some("لا"));
        assert_eq!(ar.stroke("لا"), Some(Stroke::plain(48)));
    }
}
