//! On-screen keyboard layouts and hit testing (8장). Pure geometry: the compositor draws the keys
//! and turns actions into text.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Hangul,
    HangulShift,
    Latin,
    LatinShift,
    Symbols,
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

fn rows(layer: Layer) -> [Row; 4] {
    let (r1, r2, r3) = match layer {
        Layer::Hangul => (chars("ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔ", "qwertyuiop"), chars("ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "asdfghjkl"), chars("ㅋㅌㅊㅍㅠㅜㅡ", "zxcvbnm")),
        Layer::HangulShift => (chars("ㅃㅉㄸㄲㅆㅛㅕㅑㅒㅖ", "QWERTyuiOP"), chars("ㅁㄴㅇㄹㅎㅗㅓㅏㅣ", "asdfghjkl"), chars("ㅋㅌㅊㅍㅠㅜㅡ", "zxcvbnm")),
        Layer::Latin => (chars("qwertyuiop", "qwertyuiop"), chars("asdfghjkl", "asdfghjkl"), chars("zxcvbnm", "zxcvbnm")),
        Layer::LatinShift => (chars("QWERTYUIOP", "QWERTYUIOP"), chars("ASDFGHJKL", "ASDFGHJKL"), chars("ZXCVBNM", "ZXCVBNM")),
        Layer::Symbols => (chars("1234567890", "1234567890"), chars("@#$%&-+()", "@#$%&-+()"), chars("*\"':;!?", "*\"':;!?")),
    };
    let mut r3 = r3;
    let shift = if layer == Layer::Symbols { special("", Action::Shift, 1.5) } else { special("⇧", Action::Shift, 1.5) };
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
    fn hits_keys_and_gaps() {
        let keys = layout(Form::Full, Layer::Hangul, (1000.0, 400.0));
        assert_eq!(hit(&keys, 5.0, 50.0).unwrap().label, "ㅂ");
        // Left of ㅁ, in the half-key gap of the centered middle row.
        assert_eq!(hit(&keys, 20.0, 150.0).unwrap().label, "ㅁ");
        assert!(hit(&keys, 500.0, 450.0).is_none());
    }
}
