//! On-screen keyboard layouts and hit testing. Pure geometry: the compositor draws the keys
//! and turns actions into text.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Hangul,
    HangulShift,
    Latin,
    LatinShift,
    /// While 123 is held: digits and symbols on the letter keys.
    Symbols,
    /// While Fn is held: F1–F12, Home/End/PgUp/PgDn, Del.
    Function,
}

/// Full width in portrait, split to the two thumbs in landscape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Full,
    Split,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// A QWERTY key; in the Hangul layers it goes through the 2-bul automaton.
    Char(char),
    Shift,
    Backspace,
    Space,
    Enter,
    Language,
    /// Hold layers: they act when the finger lands and last while it stays.
    Symbols,
    Function,
    /// A key sent as is (evdev code); held while the finger is down so the app repeats it.
    Key(u32),
    Mod(Modifier),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Ctrl,
    Alt,
    Super,
}

impl Modifier {
    pub const ALL: [Self; 3] = [Self::Ctrl, Self::Alt, Self::Super];

    pub fn evdev(self) -> u32 {
        match self {
            Self::Ctrl => code::LEFTCTRL,
            Self::Alt => code::LEFTALT,
            Self::Super => code::LEFTMETA,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Latch {
    #[default]
    Off,
    /// For the next key only.
    Latched,
    Locked,
}

/// One tap latches a modifier, the next locks it, the next releases it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers([Latch; 3]);

impl Modifiers {
    pub fn get(&self, m: Modifier) -> Latch {
        self.0[m as usize]
    }

    pub fn tap(&mut self, m: Modifier) {
        let l = &mut self.0[m as usize];
        *l = match l {
            Latch::Off => Latch::Latched,
            Latch::Latched => Latch::Locked,
            Latch::Locked => Latch::Off,
        };
    }

    pub fn active(&self) -> impl Iterator<Item = Modifier> + '_ {
        Modifier::ALL.into_iter().filter(|&m| self.get(m) != Latch::Off)
    }

    pub fn any(&self) -> bool {
        self.active().next().is_some()
    }

    /// A key went out: latched modifiers are used up.
    pub fn used(&mut self) {
        for l in &mut self.0 {
            if *l == Latch::Latched {
                *l = Latch::Off;
            }
        }
    }
}

/// Which keys the keyboard shows and what is latched on it: the language, Shift tapped or
/// held, the symbol and function layers held or locked, and the modifiers.
#[derive(Debug, Clone)]
pub struct Board {
    pub layer: Layer,
    pub hangul: bool,
    pub mods: Modifiers,
    /// A hold layer key under a finger: the layer and the finger's slot.
    pub hold: Option<(Layer, u32)>,
    /// A key went out while the hold layer key was down.
    pub hold_used: bool,
    /// 123 tapped on its own keeps the symbols up.
    pub symbols_locked: bool,
    /// The finger on Shift, if any; while it stays, shift lasts for every key, as on a physical
    /// board. Tapped and let go, it lasts one key.
    pub shift_hold: Option<u32>,
    pub shift_used: bool,
    /// Shift tapped twice: it stays for every key until tapped again.
    pub shift_locked: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self { layer: Layer::Hangul, hangul: true, mods: Modifiers::default(), hold: None, hold_used: false, symbols_locked: false, shift_hold: None, shift_used: false, shift_locked: false }
    }
}

impl Board {
    pub fn shifted(&self) -> bool {
        matches!(self.layer, Layer::HangulShift | Layer::LatinShift)
    }

    pub fn set_shift(&mut self, on: bool) {
        if !on {
            self.shift_locked = false;
        }
        self.layer = match (self.layer, on) {
            (Layer::Hangul, true) => Layer::HangulShift,
            (Layer::Latin, true) => Layer::LatinShift,
            (Layer::HangulShift, false) => Layer::Hangul,
            (Layer::LatinShift, false) => Layer::Latin,
            (other, _) => other,
        };
    }

    /// Shift lands: off, it latches (held, it lasts while the finger stays); latched, it locks;
    /// locked, it lets go.
    pub fn shift_tap(&mut self, slot: u32) {
        if self.shift_locked {
            self.set_shift(false);
        } else if self.shifted() && self.shift_hold.is_none() {
            self.shift_locked = true;
        } else {
            self.set_shift(true);
            self.shift_hold = Some(slot);
            self.shift_used = false;
        }
    }

    /// The finger on Shift lifted: if keys went out under it, it is done; if not, it stays
    /// latched as a tap.
    pub fn shift_lift(&mut self, slot: u32) {
        if self.shift_hold == Some(slot) {
            self.shift_hold = None;
            if self.shift_used {
                self.set_shift(false);
            }
        }
    }

    pub fn shift_latch(&self) -> Latch {
        match (self.shifted(), self.shift_locked) {
            (_, true) => Latch::Locked,
            (true, _) => Latch::Latched,
            _ => Latch::Off,
        }
    }

    /// 한/영: the letters change and anything shifted or locked lets go.
    pub fn set_hangul(&mut self, hangul: bool) {
        self.hangul = hangul;
        self.layer = self.base_layer();
        self.symbols_locked = false;
        self.shift_locked = false;
    }

    /// A key went out: a held or locked Shift stays, a tapped one is used up.
    pub fn shift_spent(&mut self) {
        if self.shift_locked {
            return;
        }
        if self.shift_hold.is_some() {
            self.shift_used = true;
        } else {
            self.set_shift(false);
        }
    }

    pub fn base_layer(&self) -> Layer {
        if self.hangul { Layer::Hangul } else { Layer::Latin }
    }

    /// The layer the keys show now: a held layer key wins, then the symbols lock.
    pub fn shown_layer(&self) -> Layer {
        match self.hold {
            Some((layer, _)) => layer,
            None if self.symbols_locked => Layer::Symbols,
            None => self.layer,
        }
    }
}

/// Linux evdev key codes (xkb adds 8).
pub mod code {
    pub const ESC: u32 = 1;
    pub const BACKSPACE: u32 = 14;
    pub const TAB: u32 = 15;
    pub const ENTER: u32 = 28;
    pub const LEFTCTRL: u32 = 29;
    pub const LEFTSHIFT: u32 = 42;
    pub const LEFTALT: u32 = 56;
    pub const SPACE: u32 = 57;
    pub const F1: u32 = 59;
    pub const F11: u32 = 87;
    pub const F12: u32 = 88;
    pub const HOME: u32 = 102;
    pub const UP: u32 = 103;
    pub const PAGEUP: u32 = 104;
    pub const LEFT: u32 = 105;
    pub const RIGHT: u32 = 106;
    pub const END: u32 = 107;
    pub const DOWN: u32 = 108;
    pub const PAGEDOWN: u32 = 109;
    pub const INSERT: u32 = 110;
    pub const DELETE: u32 = 111;
    pub const LEFTMETA: u32 = 125;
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
    if c == ' ' {
        return Some((code::SPACE, false));
    }
    US_ROWS.iter().find_map(|(plain, shifted, first)| {
        let at = |s: &str| s.chars().position(|k| k == c).map(|i| first + i as u32);
        at(plain).map(|k| (k, false)).or_else(|| at(shifted).map(|k| (k, true)))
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
        let find = |shift: bool| self.0.iter().find(|(_, k)| k[shift as usize] == Some(c)).map(|(code, _)| (*code, shift));
        find(false).or_else(|| find(true))
    }
}

/// A key of a keyboard shape of one's own: what it is, and the label it shows if not its own.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKey {
    /// Types `plain`, or `shift` (the capital when not given) with Shift.
    Char { plain: char, shift: Option<char> },
    /// A key position: shows and types what the keymap says, or is sent as it is.
    Code(u32),
    Action(Action),
}

/// A keyboard shape of one's own: rows of keys with their widths in key units. It takes the
/// Latin layers' place; the Hangul, symbol and function layers stay.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    pub rows: Vec<Vec<(ShapeKey, Option<String>, f64)>>,
}

/// What the keyboard is made of besides its layer: the keymap the Latin keys follow, and a
/// shape of one's own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arrangement {
    pub keymap: Keymap,
    pub shape: Option<Shape>,
}

impl Arrangement {
    pub const US: Self = Self { keymap: Keymap::US, shape: None };
}

/// What an action's key shows when a shape does not say.
pub fn action_label(action: Action) -> String {
    match action {
        Action::Shift => "⇧".into(),
        Action::Backspace => "⌫".into(),
        Action::Space => String::new(),
        Action::Enter => "⏎".into(),
        Action::Language => "한/영".into(),
        Action::Symbols => "123".into(),
        Action::Function => "Fn".into(),
        Action::Mod(Modifier::Ctrl) => "Ctrl".into(),
        Action::Mod(Modifier::Alt) => "Alt".into(),
        Action::Mod(Modifier::Super) => "Super".into(),
        Action::Key(code) => named_keys().into_iter().find(|(_, c, _)| *c == code).map_or_else(|| code.to_string(), |(_, _, label)| label.into()),
        Action::Char(c) => c.to_string(),
    }
}

/// Keys a shape names: its name, evdev code and label.
pub fn named_keys() -> [(&'static str, u32, &'static str); 15] {
    use code::*;
    [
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
        ("f11", F11, "F11"),
        ("f12", F12, "F12"),
        ("menu", 127, "Menu"),
    ]
}

/// The rows of a shape in the Latin layer, shifted or not.
fn shape_rows(shape: &Shape, keymap: &Keymap, shift: bool) -> Vec<Row> {
    shape
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|(key, label, width)| {
                    let (own, action) = match *key {
                        ShapeKey::Char { plain, shift: shifted } => {
                            let c = if shift { shifted.unwrap_or_else(|| plain.to_uppercase().next().unwrap_or(plain)) } else { plain };
                            (c.to_string(), Action::Char(c))
                        }
                        ShapeKey::Code(code) => match keymap.char(code, shift) {
                            Some(c) => (c.to_string(), Action::Char(c)),
                            None => (action_label(Action::Key(code)), Action::Key(code)),
                        },
                        ShapeKey::Action(action) => (action_label(action), action),
                    };
                    (label.clone().unwrap_or(own), action, *width)
                })
                .collect()
        })
        .collect()
}

/// The built-in Latin rows with each character key showing and typing what the keymap says.
fn follow(rows: Vec<Row>, keymap: &Keymap, shift: bool) -> Vec<Row> {
    if *keymap == Keymap::US {
        return rows;
    }
    rows.into_iter()
        .map(|row| {
            row.into_iter()
                .map(|(label, action, w)| match action {
                    Action::Char(c) => match us_key(c).and_then(|(code, _)| keymap.char(code, shift)) {
                        Some(k) => (k.to_string(), Action::Char(k), w),
                        None => (label, action, w),
                    },
                    _ => (label, action, w),
                })
                .collect()
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub label: String,
    pub action: Action,
    /// Position and size in pixels within the keyboard area.
    pub rect: (f64, f64, f64, f64),
}

/// One row: (label, action, width in key units).
type Row = Vec<(String, Action, f64)>;

fn chars(labels: &str, keys: &str) -> Row {
    labels.chars().zip(keys.chars()).map(|(l, k)| (l.to_string(), Action::Char(k), 1.0)).collect()
}

fn special(label: &str, action: Action, width: f64) -> (String, Action, f64) {
    (label.to_string(), action, width)
}

fn key(label: &str, code: u32, width: f64) -> (String, Action, f64) {
    (label.to_string(), Action::Key(code), width)
}

/// The rows `layer` shows: a shape of one's own in the Latin layers, or the built-in ones.
fn rows(arrangement: &Arrangement, layer: Layer) -> Vec<Row> {
    let latin = matches!(layer, Layer::Latin | Layer::LatinShift);
    let shift = layer == Layer::LatinShift;
    match &arrangement.shape {
        Some(shape) if latin => shape_rows(shape, &arrangement.keymap, shift),
        _ if latin => follow(built_in(layer), &arrangement.keymap, shift),
        _ => built_in(layer),
    }
}

/// The 60% layout with arrows: five rows of fifteen key units.
fn built_in(layer: Layer) -> Vec<Row> {
    use code::*;
    let (hangul, shift) = match layer {
        Layer::Hangul => (true, false),
        Layer::HangulShift => (true, true),
        Layer::LatinShift => (false, true),
        _ => (false, false),
    };
    let sym = layer == Layer::Symbols;
    let fun = layer == Layer::Function;
    let pick = |plain: &'static str, shifted: &'static str| if shift { shifted } else { plain };

    let mut r0 = vec![key("Esc", ESC, 1.0)];
    if fun {
        r0.extend((0..12).map(|i| key(&format!("F{}", i + 1), if i < 10 { F1 + i } else { F11 + i - 10 }, 1.0)));
        r0.push(key("Del", DELETE, 2.0));
    } else {
        let digits = pick("1234567890-=", "!@#$%^&*()_+");
        r0.extend(chars(digits, digits));
        r0.push(special("⌫", Action::Backspace, 2.0));
    }

    let (l1, k1, l2, k2, l3, k3) = if sym {
        ("·…※₩€°×÷→←", "·…※₩€°×÷→←", "@#$%&-+()", "@#$%&-+()", "*\"':;!?", "*\"':;!?")
    } else if hangul && shift {
        ("ㅃㅉㄸㄲㅆㅛㅕㅑㅒㅖ", "QWERTyuiOP", "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "asdfghjkl", "ㅋㅌㅊㅍㅠㅜㅡ", "zxcvbnm")
    } else if hangul {
        ("ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ", "qwertyuiop", "ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "asdfghjkl", "ㅋㅌㅊㅍㅠㅜㅡ", "zxcvbnm")
    } else if shift {
        ("QWERTYUIOP", "QWERTYUIOP", "ASDFGHJKL", "ASDFGHJKL", "ZXCVBNM", "ZXCVBNM")
    } else {
        ("qwertyuiop", "qwertyuiop", "asdfghjkl", "asdfghjkl", "zxcvbnm", "zxcvbnm")
    };

    let mut r1 = vec![key("Tab", TAB, 1.5)];
    r1.extend(chars(l1, k1));
    let brackets = pick("[]", "{}");
    r1.extend(chars(brackets, brackets));
    let backslash = pick("\\", "|");
    r1.push(special(backslash, Action::Char(backslash.chars().next().unwrap()), 1.5));

    let mut r2 = vec![special("123", Action::Symbols, 1.75)];
    r2.extend(chars(l2, k2));
    let semi = pick(";'", ":\"");
    r2.extend(chars(semi, semi));
    r2.push(special("⏎", Action::Enter, 2.25));

    let mut r3 = vec![special("⇧", Action::Shift, 2.0)];
    r3.extend(chars(l3, k3));
    let punct = pick(",./", "<>?");
    r3.extend(chars(punct, punct));
    // ↑ sits over ↓; the 60% board's backtick takes the corner.
    r3.push(special("⇧", Action::Shift, 1.0));
    r3.push(if fun { key("PgUp", PAGEUP, 1.0) } else { key("↑", UP, 1.0) });
    let tick = pick("`", "~");
    r3.extend(chars(tick, tick));

    let mut r4 = vec![
        special("Ctrl", Action::Mod(Modifier::Ctrl), 1.25),
        special("Super", Action::Mod(Modifier::Super), 1.0),
        special("Alt", Action::Mod(Modifier::Alt), 1.0),
        special("한/영", Action::Language, 1.25),
        special("", Action::Space, 6.5),
        special("Fn", Action::Function, 1.0),
    ];
    r4.extend(if fun {
        [key("Home", HOME, 1.0), key("PgDn", PAGEDOWN, 1.0), key("End", END, 1.0)]
    } else {
        [key("←", LEFT, 1.0), key("↓", DOWN, 1.0), key("→", RIGHT, 1.0)]
    });
    vec![r0, r1, r2, r3, r4]
}

const ROW_UNITS: f64 = 15.0;

/// Keys laid out in a keyboard area of `size` pixels. Each row is spread over the width as the
/// built-in rows are (fifteen key units), wider rows over their own width.
pub fn layout(arrangement: &Arrangement, form: Form, layer: Layer, size: (f64, f64)) -> Vec<Key> {
    let rows = rows(arrangement, layer);
    let units = rows.iter().map(|r| r.iter().map(|k| k.2).sum::<f64>()).fold(ROW_UNITS, f64::max);
    let row_h = size.1 / rows.len() as f64;
    let mut keys = Vec::new();
    match form {
        Form::Full => {
            for (i, row) in rows.iter().enumerate() {
                place(&mut keys, row, (0.0, i as f64 * row_h), size.0 / units, row_h);
            }
        }
        // The standard rows cut in half, 2-bul included.
        Form::Split => {
            let half = size.0 * SPLIT_FRACTION;
            let unit = half / (units / 2.0 + 0.75);
            for (i, row) in rows.iter().enumerate() {
                let y = i as f64 * row_h;
                let (left, right) = match row.iter().position(|k| k.1 == Action::Space) {
                    // A space bar under each thumb.
                    Some(s) => {
                        let half_space = special("", Action::Space, row[s].2 / 2.0);
                        let mut left = row[..s].to_vec();
                        left.push(half_space.clone());
                        let mut right = vec![half_space];
                        right.extend_from_slice(&row[s + 1..]);
                        (left, right)
                    }
                    None => {
                        let (l, r) = row.split_at(split_point(row, row.iter().map(|k| k.2).sum::<f64>() / 2.0));
                        (l.to_vec(), r.to_vec())
                    }
                };
                let right_w: f64 = right.iter().map(|k| k.2).sum::<f64>() * unit;
                place(&mut keys, &left, (0.0, y), unit, row_h);
                place(&mut keys, &right, (size.0 - right_w, y), unit, row_h);
            }
        }
    }
    keys
}

/// What a long press on `key` offers: the same place in the shifted layer and in the symbols,
/// where they type something else.
pub fn alternates(arrangement: &Arrangement, form: Form, layer: Layer, size: (f64, f64), key: &Key) -> Vec<Key> {
    if !matches!(key.action, Action::Char(_)) {
        return Vec::new();
    }
    let shifted = match layer {
        Layer::Hangul => Some(Layer::HangulShift),
        Layer::HangulShift => Some(Layer::Hangul),
        Layer::Latin => Some(Layer::LatinShift),
        Layer::LatinShift => Some(Layer::Latin),
        Layer::Symbols | Layer::Function => None,
    };
    let symbols = (layer != Layer::Symbols).then_some(Layer::Symbols);
    let mut out: Vec<Key> = Vec::new();
    for other in [shifted, symbols].into_iter().flatten() {
        let found = layout(arrangement, form, other, size).into_iter().find(|k| k.rect == key.rect);
        if let Some(k) = found
            && matches!(k.action, Action::Char(_))
            && k.label != key.label
            && !out.iter().any(|o| o.label == k.label)
        {
            out.push(k);
        }
    }
    out
}

/// What a long press on each character key of `layer` offers, to show on the key: its shifted
/// character (unless that is only the capital) and its symbol.
pub fn hints(arrangement: &Arrangement, form: Form, layer: Layer, size: (f64, f64)) -> Vec<((f64, f64, f64, f64), Option<String>, Option<String>)> {
    let shifted = match layer {
        Layer::Hangul => Some(Layer::HangulShift),
        Layer::Latin => Some(Layer::LatinShift),
        _ => None,
    };
    let symbols = (layer != Layer::Symbols).then(|| layout(arrangement, form, Layer::Symbols, size));
    let shifted = shifted.map(|l| layout(arrangement, form, l, size));
    let char_at = |keys: &Option<Vec<Key>>, key: &Key| {
        keys.as_ref()?.iter().find(|k| k.rect == key.rect && matches!(k.action, Action::Char(_)) && k.label != key.label).map(|k| k.label.clone())
    };
    layout(arrangement, form, layer, size)
        .iter()
        .filter(|k| matches!(k.action, Action::Char(_)))
        .filter_map(|k| {
            let shift = char_at(&shifted, k).filter(|s| *s != k.label.to_uppercase());
            let symbol = char_at(&symbols, k).filter(|s| shift.as_ref() != Some(s));
            (shift.is_some() || symbol.is_some()).then(|| (k.rect, shift, symbol))
        })
        .collect()
}

/// Each half of the split keyboard takes this share of the width.
pub const SPLIT_FRACTION: f64 = 0.36;

/// Index where the cumulative width first reaches `target`, so both halves get about half a row.
fn split_point(row: &[(String, Action, f64)], target: f64) -> usize {
    let mut acc = 0.0;
    for (i, k) in row.iter().enumerate() {
        if acc + k.2 / 2.0 >= target {
            return i;
        }
        acc += k.2;
    }
    row.len()
}

fn place(keys: &mut Vec<Key>, row: &[(String, Action, f64)], origin: (f64, f64), unit: f64, h: f64) {
    let mut x = origin.0;
    for (label, action, w) in row {
        keys.push(Key { label: label.clone(), action: *action, rect: (x, origin.1, w * unit, h) });
        x += w * unit;
    }
}

/// The key under a touch, or the nearest one within its row when the touch falls in a gap.
pub fn hit(keys: &[Key], x: f64, y: f64) -> Option<&Key> {
    let inside = |k: &&Key| x >= k.rect.0 && x < k.rect.0 + k.rect.2 && y >= k.rect.1 && y < k.rect.1 + k.rect.3;
    if let Some(k) = keys.iter().find(inside) {
        return Some(k);
    }
    let row: Vec<&Key> = keys.iter().filter(|k| y >= k.rect.1 && y < k.rect.1 + k.rect.3).collect();
    let gap = row.iter().map(|k| k.rect.2).fold(f64::INFINITY, f64::min) / 2.0;
    row.into_iter()
        .map(|k| (k, (x - (k.rect.0 + k.rect.2 / 2.0)).abs() - k.rect.2 / 2.0))
        .filter(|(_, d)| *d <= gap)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

#[cfg(test)]
mod tests {
    #[test]
    fn hints_show_what_a_long_press_offers() {
        let size = (952.0, 250.0);
        let hangul = hints(&Arrangement::US, Form::Full, Layer::Hangul, size);
        let keys = layout(&Arrangement::US, Form::Full, Layer::Hangul, size);
        let at = |label: &str| {
            let rect = keys.iter().find(|k| k.label == label).unwrap().rect;
            hangul.iter().find(|h| h.0 == rect).map(|h| (h.1.clone(), h.2.clone()))
        };
        assert_eq!(at("ㅂ"), Some((Some("ㅃ".into()), Some("·".into()))));
        assert_eq!(at("ㅁ"), Some((None, Some("@".into()))), "ㅁ has no shifted letter of its own");
        let latin = hints(&Arrangement::US, Form::Full, Layer::Latin, size);
        let a = layout(&Arrangement::US, Form::Full, Layer::Latin, size).into_iter().find(|k| k.label == "a").unwrap().rect;
        assert_eq!(latin.iter().find(|h| h.0 == a).map(|h| h.1.clone()), Some(None), "A is only the capital");
    }

    #[test]
    fn shift_tapped_lasts_one_key_held_lasts_all() {
        let mut b = Board::default();
        b.set_shift(true);
        assert!(b.shifted());
        b.shift_spent();
        assert!(!b.shifted(), "tapped: one key");
        b.set_shift(true);
        b.shift_hold = Some(0);
        b.shift_spent();
        b.shift_spent();
        assert!(b.shifted() && b.shift_used, "held: every key");
    }

    #[test]
    fn a_held_layer_wins_over_the_symbols_lock() {
        let mut b = Board::default();
        assert_eq!(b.shown_layer(), Layer::Hangul);
        b.symbols_locked = true;
        assert_eq!(b.shown_layer(), Layer::Symbols);
        b.hold = Some((Layer::Function, 1));
        assert_eq!(b.shown_layer(), Layer::Function);
        b.hangul = false;
        assert_eq!(b.base_layer(), Layer::Latin);
    }

    use super::*;

    #[test]
    fn shift_latches_locks_and_lets_go() {
        let mut b = Board::default();
        b.shift_tap(0);
        b.shift_lift(0);
        assert_eq!(b.shift_latch(), Latch::Latched, "a tap latches");
        b.shift_tap(0);
        b.shift_lift(0);
        assert_eq!(b.shift_latch(), Latch::Locked, "a second tap locks");
        b.shift_spent();
        b.shift_spent();
        assert!(b.shifted(), "locked: every key");
        b.shift_tap(0);
        assert_eq!(b.shift_latch(), Latch::Off);
        b.shift_tap(1);
        b.shift_spent();
        b.shift_lift(1);
        assert_eq!(b.shift_latch(), Latch::Off, "held and used, it lets go with the finger");
        b.shift_tap(0);
        b.shift_tap(0);
        b.set_hangul(false);
        assert_eq!((b.layer, b.shift_latch()), (Layer::Latin, Latch::Off));
    }

    #[test]
    fn long_press_offers_the_shifted_key_and_the_symbol() {
        let size = (1500.0, 500.0);
        let labels = |layer, label| {
            let keys = layout(&Arrangement::US, Form::Full, layer, size);
            alternates(&Arrangement::US, Form::Full, layer, size, &find(&keys, label)).into_iter().map(|k| (k.label, k.action)).collect::<Vec<_>>()
        };
        assert_eq!(labels(Layer::Hangul, "ㅂ"), [("ㅃ".to_owned(), Action::Char('Q')), ("·".to_owned(), Action::Char('·'))]);
        assert_eq!(labels(Layer::Hangul, "ㅁ"), [("@".to_owned(), Action::Char('@'))], "no ㅁ twice");
        assert_eq!(labels(Layer::Latin, "a"), [("A".to_owned(), Action::Char('A')), ("@".to_owned(), Action::Char('@'))]);
        assert_eq!(labels(Layer::Latin, "1"), [("!".to_owned(), Action::Char('!'))]);
        assert!(labels(Layer::Latin, "Tab").is_empty());
        let split = layout(&Arrangement::US, Form::Split, Layer::Latin, (1600.0, 300.0));
        assert_eq!(alternates(&Arrangement::US, Form::Split, Layer::Latin, (1600.0, 300.0), &find(&split, "p"))[0].label, "P");
    }

    fn find(keys: &[Key], label: &str) -> Key {
        keys.iter().find(|k| k.label == label).cloned().unwrap()
    }

    #[test]
    fn every_row_spans_the_width() {
        for layer in [Layer::Hangul, Layer::HangulShift, Layer::Latin, Layer::LatinShift, Layer::Symbols, Layer::Function] {
            let keys = layout(&Arrangement::US, Form::Full, layer, (1500.0, 500.0));
            for row in 0..5 {
                let y = row as f64 * 100.0;
                let span: f64 = keys.iter().filter(|k| k.rect.1 == y).map(|k| k.rect.2).sum();
                assert!((span - 1500.0).abs() < 1e-9, "{layer:?} row {row}: {span}");
            }
        }
    }

    #[test]
    fn letters_numbers_modifiers_and_arrows_on_one_layout() {
        let keys = layout(&Arrangement::US, Form::Full, Layer::Hangul, (1500.0, 500.0));
        assert_eq!(find(&keys, "ㅂ").action, Action::Char('q'));
        assert_eq!(find(&keys, "ㅂ").rect.0, 150.0, "after a 1.5-unit Tab");
        assert_eq!(find(&keys, "1").action, Action::Char('1'));
        assert_eq!(find(&keys, "Ctrl").action, Action::Mod(Modifier::Ctrl));
        assert_eq!(find(&keys, "↑").rect.0, find(&keys, "↓").rect.0, "↑ sits over ↓");
        let shifted = layout(&Arrangement::US, Form::Full, Layer::HangulShift, (1500.0, 500.0));
        assert_eq!(find(&shifted, "ㄲ").action, Action::Char('R'));
        assert_eq!(find(&shifted, "!").action, Action::Char('!'), "shift reaches the number row");
    }

    #[test]
    fn hold_layers_swap_keys_in_place() {
        let sym = layout(&Arrangement::US, Form::Full, Layer::Symbols, (1500.0, 500.0));
        let base = layout(&Arrangement::US, Form::Full, Layer::Latin, (1500.0, 500.0));
        assert_eq!(hit(&sym, 160.0, 150.0).unwrap().action, Action::Char('·'), "q becomes ·");
        assert_eq!(hit(&base, 160.0, 150.0).unwrap().action, Action::Char('q'));
        let fun = layout(&Arrangement::US, Form::Full, Layer::Function, (1500.0, 500.0));
        assert_eq!(find(&fun, "F12").action, Action::Key(code::F12));
        assert_eq!(find(&fun, "Home").rect, find(&base, "←").rect);
    }

    #[test]
    fn split_keeps_both_halves_at_the_edges() {
        let keys = layout(&Arrangement::US, Form::Split, Layer::Hangul, (1600.0, 300.0));
        assert_eq!(find(&keys, "Esc").rect.0, 0.0);
        let half = 1600.0 * SPLIT_FRACTION;
        assert!(keys.iter().all(|k| k.rect.0 + k.rect.2 <= half + 1e-9 || k.rect.0 >= 1600.0 - half - 1e-9), "nothing in the middle");
        for row in 0..5 {
            let y = row as f64 * 60.0;
            let row_end = keys.iter().filter(|k| k.rect.1 == y).map(|k| k.rect.0 + k.rect.2).fold(0.0, f64::max);
            assert!((row_end - 1600.0).abs() < 1e-9, "row {row} reaches the right edge");
        }
        assert_eq!(keys.iter().filter(|k| k.action == Action::Space).count(), 2, "space on both thumbs");
    }

    #[test]
    fn modifiers_latch_lock_and_release() {
        let mut m = Modifiers::default();
        m.tap(Modifier::Ctrl);
        assert_eq!(m.get(Modifier::Ctrl), Latch::Latched);
        m.used();
        assert!(!m.any(), "a latch lasts one key");
        m.tap(Modifier::Ctrl);
        m.tap(Modifier::Ctrl);
        m.used();
        assert_eq!(m.get(Modifier::Ctrl), Latch::Locked);
        m.tap(Modifier::Alt);
        assert_eq!(m.active().collect::<Vec<_>>(), [Modifier::Ctrl, Modifier::Alt]);
        m.used();
        m.tap(Modifier::Ctrl);
        assert!(!m.any());
    }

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

    #[test]
    fn hits_keys() {
        let keys = layout(&Arrangement::US, Form::Full, Layer::Hangul, (1500.0, 500.0));
        assert_eq!(hit(&keys, 5.0, 50.0).unwrap().label, "Esc");
        assert_eq!(hit(&keys, 180.0, 250.0).unwrap().label, "ㅁ");
        assert!(hit(&keys, 500.0, 550.0).is_none());
    }
}

#[cfg(test)]
mod arrangement_tests {
    use super::*;

    /// QWERTZ's letters that move: Y and Z swap places.
    fn qwertz() -> Keymap {
        Keymap::new([(21, [Some('z'), Some('Z')]), (44, [Some('y'), Some('Y')]), (12, [Some('ß'), Some('?')]), (26, [Some('ü'), Some('Ü')])])
    }

    fn label_at(keys: &[Key], code: u32) -> String {
        let us = us_char(code, false).unwrap();
        let built = layout(&Arrangement::US, Form::Full, Layer::Latin, (1500.0, 500.0));
        let rect = built.iter().find(|k| k.action == Action::Char(us)).unwrap().rect;
        keys.iter().find(|k| k.rect == rect).unwrap().label.clone()
    }

    #[test]
    fn latin_keys_follow_the_keymap_by_position() {
        let arrangement = Arrangement { keymap: qwertz(), shape: None };
        let keys = layout(&arrangement, Form::Full, Layer::Latin, (1500.0, 500.0));
        assert_eq!((label_at(&keys, 21), label_at(&keys, 44), label_at(&keys, 12), label_at(&keys, 26)), ("z".into(), "y".into(), "ß".into(), "ü".into()));
        assert_eq!(label_at(&keys, 16), "q", "the rest as the keymap leaves them");
        let z = keys.iter().find(|k| k.label == "z").unwrap();
        assert_eq!(z.action, Action::Char('z'));
        let shifted = layout(&arrangement, Form::Full, Layer::LatinShift, (1500.0, 500.0));
        assert!(shifted.iter().any(|k| k.label == "Z" && k.rect == z.rect));
        let hangul = layout(&arrangement, Form::Full, Layer::Hangul, (1500.0, 500.0));
        assert_eq!(hangul, layout(&Arrangement::US, Form::Full, Layer::Hangul, (1500.0, 500.0)), "2-bul stays where it is");
        assert_eq!(arrangement.keymap.key('z'), Some((21, false)), "and goes out as that key");
        assert_eq!(arrangement.keymap.key('Ü'), Some((26, true)));
        assert_eq!(arrangement.keymap.key('é'), None);
        assert_eq!(Keymap::US.key('z'), Some((44, false)));
    }

    #[test]
    fn a_shape_of_ones_own_takes_the_latin_layers() {
        let shape = Shape {
            rows: vec![
                vec![(ShapeKey::Char { plain: 'q', shift: None }, None, 1.0), (ShapeKey::Code(21), None, 1.0), (ShapeKey::Action(Action::Backspace), None, 2.0)],
                vec![(ShapeKey::Action(Action::Key(code::ESC)), None, 1.0), (ShapeKey::Action(Action::Space), Some("space".into()), 3.0)],
            ],
        };
        let arrangement = Arrangement { keymap: qwertz(), shape: Some(shape) };
        let keys = layout(&arrangement, Form::Full, Layer::Latin, (1500.0, 500.0));
        let labels: Vec<&str> = keys.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["q", "z", "⌫", "Esc", "space"]);
        assert_eq!(keys[0].rect, (0.0, 0.0, 100.0, 250.0), "spread as fifteen units");
        let shifted = layout(&arrangement, Form::Full, Layer::LatinShift, (1500.0, 500.0));
        assert_eq!((shifted[0].label.as_str(), shifted[1].label.as_str()), ("Q", "Z"));
        assert_eq!(layout(&arrangement, Form::Full, Layer::Hangul, (1500.0, 500.0)).len(), layout(&Arrangement::US, Form::Full, Layer::Hangul, (1500.0, 500.0)).len(), "Hangul is built in");
        let split = layout(&arrangement, Form::Split, Layer::Latin, (1600.0, 300.0));
        assert_eq!(split.len(), 6, "the space bar is cut in two");
    }
}
