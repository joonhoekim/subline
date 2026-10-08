//! On-screen keyboard layouts and hit testing (8장). Pure geometry: the compositor draws the keys
//! and turns actions into text.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Hangul,
    HangulShift,
    Latin,
    LatinShift,
    Symbols,
    /// Keys for terminals and editors: Esc, Tab, modifiers, arrows, coding symbols (8장).
    Extended,
    Function,
}

impl Layer {
    pub fn is_extended(self) -> bool {
        matches!(self, Self::Extended | Self::Function)
    }
}

/// Full width in portrait, split to the two thumbs in landscape (8장).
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
    /// 한/영.
    Language,
    Symbols,
    Hide,
    /// A key sent as is (evdev code); held while the finger is down so the app repeats it.
    Key(u32),
    Mod(Modifier),
    /// Into the extended layer, or back out of it.
    Extended,
    Function,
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

/// One tap latches a modifier, the next locks it, the next releases it (8장).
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

/// The key that types `c` on a US layout, and whether it needs Shift.
pub fn us_key(c: char) -> Option<(u32, bool)> {
    const ROWS: [(&str, &str, u32); 4] = [
        ("1234567890-=", "!@#$%^&*()_+", 2),
        ("qwertyuiop[]", "QWERTYUIOP{}", 16),
        ("asdfghjkl;'`", "ASDFGHJKL:\"~", 30),
        ("\\zxcvbnm,./", "|ZXCVBNM<>?", 43),
    ];
    if c == ' ' {
        return Some((code::SPACE, false));
    }
    ROWS.iter().find_map(|(plain, shifted, first)| {
        let at = |s: &str| s.chars().position(|k| k == c).map(|i| first + i as u32);
        at(plain).map(|k| (k, false)).or_else(|| at(shifted).map(|k| (k, true)))
    })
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

fn key(label: &str, code: u32) -> (String, Action, f64) {
    (label.to_string(), Action::Key(code), 1.0)
}

fn extended_rows(layer: Layer) -> [Row; 4] {
    use code::*;
    let r1 = if layer == Layer::Function {
        (0..10).map(|i| key(&format!("F{}", i + 1), F1 + i)).collect()
    } else {
        let mut r = vec![key("Esc", ESC), key("Tab", TAB)];
        r.extend(chars("`~|\\[]{}", "`~|\\[]{}"));
        r
    };
    let r2 = if layer == Layer::Function {
        let mut r = vec![key("F11", F11), key("F12", F12), key("Ins", INSERT)];
        r.extend(chars("<>=_-", "<>=_-"));
        r.extend([key("↑", UP), special("^", Action::Char('^'), 1.0)]);
        r
    } else {
        let mut r = vec![key("Home", HOME), key("End", END), key("PgUp", PAGEUP), key("PgDn", PAGEDOWN)];
        r.extend(chars("<>=_", "<>=_"));
        r.extend([key("↑", UP), special("^", Action::Char('^'), 1.0)]);
        r
    };
    // ↑ sits over ↓.
    let r3 = vec![
        special("Ctrl", Action::Mod(Modifier::Ctrl), 1.5),
        special("Alt", Action::Mod(Modifier::Alt), 1.5),
        special("Super", Action::Mod(Modifier::Super), 1.0),
        key("Del", DELETE),
        special("⌫", Action::Backspace, 2.0),
        key("←", LEFT),
        key("↓", DOWN),
        key("→", RIGHT),
    ];
    let back = special("abc", Action::Extended, 1.5);
    let r4 = vec![
        back,
        special("Fn", Action::Function, 1.5),
        special("", Action::Space, 4.0),
        special("/", Action::Char('/'), 1.0),
        special("⏎", Action::Enter, 2.0),
    ];
    [r1, r2, r3, r4]
}

fn rows(layer: Layer) -> [Row; 4] {
    if layer.is_extended() {
        return extended_rows(layer);
    }
    let (r1, r2, r3) = match layer {
        Layer::Hangul => (chars("ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ", "qwertyuiop"), chars("ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "asdfghjkl"), chars("ㅋㅌㅊㅍㅠㅜㅡ", "zxcvbnm")),
        Layer::HangulShift => (chars("ㅃㅉㄸㄲㅆㅛㅕㅑㅒㅖ", "QWERTyuiOP"), chars("ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "asdfghjkl"), chars("ㅋㅌㅊㅍㅠㅜㅡ", "zxcvbnm")),
        Layer::Latin => (chars("qwertyuiop", "qwertyuiop"), chars("asdfghjkl", "asdfghjkl"), chars("zxcvbnm", "zxcvbnm")),
        Layer::LatinShift => (chars("QWERTYUIOP", "QWERTYUIOP"), chars("ASDFGHJKL", "ASDFGHJKL"), chars("ZXCVBNM", "ZXCVBNM")),
        Layer::Symbols => (chars("1234567890", "1234567890"), chars("@#$%&-+()", "@#$%&-+()"), chars("*\"':;!?", "*\"':;!?")),
        Layer::Extended | Layer::Function => unreachable!(),
    };
    let mut r3 = r3;
    let shift = if layer == Layer::Symbols { special("ext", Action::Extended, 1.5) } else { special("⇧", Action::Shift, 1.5) };
    r3.insert(0, shift);
    r3.push(special("⌫", Action::Backspace, 1.5));
    let back = if layer == Layer::Symbols { "가" } else { "123" };
    let r4 = vec![
        special(back, Action::Symbols, 1.5),
        special("한/영", Action::Language, 1.5),
        special("", Action::Space, 4.0),
        special(".", Action::Char('.'), 1.0),
        special("⏎", Action::Enter, 2.0),
    ];
    [r1, r2, r3, r4]
}

/// Keys laid out in a keyboard area of `size` pixels. Every row spans ten key units.
pub fn layout(form: Form, layer: Layer, size: (f64, f64)) -> Vec<Key> {
    let rows = rows(layer);
    let row_h = size.1 / rows.len() as f64;
    let mut keys = Vec::new();
    match form {
        Form::Full => {
            for (i, row) in rows.iter().enumerate() {
                place(&mut keys, row, (0.0, i as f64 * row_h), size.0 / 10.0, row_h, true);
            }
        }
        // TODO(미결): 8장 leaves the 2-bul jamo arrangement on the split keyboard open; this is
        // the standard rows cut in half.
        Form::Split => {
            let half = size.0 * SPLIT_FRACTION;
            let unit = half / 5.5;
            for (i, row) in rows.iter().enumerate() {
                let y = i as f64 * row_h;
                let (left, right) = if i == 3 {
                    // A space bar under each thumb.
                    let mut left = row[..2].to_vec();
                    left.push(special("", Action::Space, 2.5));
                    let mut right = vec![special("", Action::Space, 2.5)];
                    right.extend_from_slice(&row[3..]);
                    (left, right)
                } else {
                    let total: f64 = row.iter().map(|k| k.2).sum();
                    let (l, r) = row.split_at(split_point(row, total / 2.0));
                    (l.to_vec(), r.to_vec())
                };
                let right_w: f64 = right.iter().map(|k| k.2).sum::<f64>() * unit;
                place(&mut keys, &left, (0.0, y), unit, row_h, false);
                place(&mut keys, &right, (size.0 - right_w, y), unit, row_h, false);
            }
        }
    }
    keys
}

/// Each half of the split keyboard takes this share of the width.
pub const SPLIT_FRACTION: f64 = 0.3;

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

fn place(keys: &mut Vec<Key>, row: &[(String, Action, f64)], origin: (f64, f64), unit: f64, h: f64, center: bool) {
    let width: f64 = row.iter().map(|k| k.2).sum::<f64>() * unit;
    // The 9-key middle row sits centered, as on a physical keyboard.
    let block = if center && row.len() == 9 { 10.0 * unit } else { width };
    let mut x = origin.0 + (block - width) / 2.0;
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
    use super::*;

    fn find(keys: &[Key], label: &str) -> Key {
        keys.iter().find(|k| k.label == label).cloned().unwrap()
    }

    #[test]
    fn full_rows_span_the_width() {
        let keys = layout(Form::Full, Layer::Hangul, (1000.0, 400.0));
        for row in 0..4 {
            let y = row as f64 * 100.0;
            let span: f64 = keys.iter().filter(|k| k.rect.1 == y).map(|k| k.rect.2).sum();
            let expect = if row == 1 { 900.0 } else { 1000.0 };
            assert!((span - expect).abs() < 1e-9, "row {row}: {span}");
        }
        assert_eq!(find(&keys, "ㅂ").action, Action::Char('q'));
        assert_eq!(find(&keys, "ㅁ").rect.0, 50.0, "the middle row is centered");
    }

    #[test]
    fn shift_gives_doubles() {
        let keys = layout(Form::Full, Layer::HangulShift, (1000.0, 400.0));
        assert_eq!(find(&keys, "ㄲ").action, Action::Char('R'));
        assert_eq!(find(&keys, "ㅖ").action, Action::Char('P'));
    }

    #[test]
    fn split_keeps_both_halves_at_the_edges() {
        let keys = layout(Form::Split, Layer::Hangul, (1600.0, 300.0));
        let left = find(&keys, "ㅂ");
        let right = find(&keys, "ㅔ");
        assert_eq!(left.rect.0, 0.0);
        assert!((right.rect.0 + right.rect.2 - 1600.0).abs() < 1e-9);
        assert!(keys.iter().all(|k| k.rect.0 + k.rect.2 <= 480.0 + 1e-9 || k.rect.0 >= 1120.0 - 1e-9), "nothing in the middle");
        for y in [0.0, 75.0, 150.0, 225.0] {
            let row_end = keys.iter().filter(|k| k.rect.1 == y).map(|k| k.rect.0 + k.rect.2).fold(0.0, f64::max);
            assert!((row_end - 1600.0).abs() < 1e-9, "row at {y} reaches the right edge");
        }
        assert_eq!(keys.iter().filter(|k| k.action == Action::Space).count(), 2, "space on both thumbs");
    }

    #[test]
    fn extended_rows_span_the_width_and_arrows_line_up() {
        for layer in [Layer::Extended, Layer::Function] {
            let keys = layout(Form::Full, layer, (1000.0, 400.0));
            for row in 0..4 {
                let y = row as f64 * 100.0;
                let span: f64 = keys.iter().filter(|k| k.rect.1 == y).map(|k| k.rect.2).sum();
                assert!((span - 1000.0).abs() < 1e-9, "{layer:?} row {row}: {span}");
            }
            assert_eq!(find(&keys, "↑").rect.0, find(&keys, "↓").rect.0);
        }
        let keys = layout(Form::Full, Layer::Extended, (1000.0, 400.0));
        assert_eq!(find(&keys, "Esc").action, Action::Key(code::ESC));
        assert_eq!(find(&keys, "Ctrl").action, Action::Mod(Modifier::Ctrl));
        assert_eq!(find(&keys, "\\").action, Action::Char('\\'));
        let split = layout(Form::Split, Layer::Extended, (1600.0, 300.0));
        assert_eq!(split.iter().filter(|k| k.action == Action::Space).count(), 2);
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
    }

    #[test]
    fn hits_keys_and_gaps() {
        let keys = layout(Form::Full, Layer::Hangul, (1000.0, 400.0));
        assert_eq!(hit(&keys, 5.0, 50.0).unwrap().label, "ㅂ");
        // Left of ㅁ, in the half-key gap of the centered middle row.
        assert_eq!(hit(&keys, 20.0, 150.0).unwrap().label, "ㅁ");
        assert!(hit(&keys, 500.0, 450.0).is_none());
    }
}
