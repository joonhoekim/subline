use std::sync::OnceLock;

use crate::{
    Action, KeyDef, Keymap, Layer, LongFrom, Page, PageDef, Shape, ShapeKey, action_label,
    keymap::us_char, shape,
};

/// Full width in portrait, split to the two thumbs in landscape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Full,
    Split,
}

/// The board the keys come from when no shape of one's own writes a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    /// The 60% board with arrows.
    #[default]
    Full,
    /// A phone's: letters in four rows, symbols and functions on pages of their own.
    Mobile,
}

impl Style {
    pub const ALL: [Self; 2] = [Self::Full, Self::Mobile];

    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Mobile => "mobile",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Full => include_str!("../layouts/full.toml"),
            Self::Mobile => include_str!("../layouts/mobile.toml"),
        }
    }

    pub fn shape(self) -> &'static Shape {
        static FULL: OnceLock<Shape> = OnceLock::new();
        static MOBILE: OnceLock<Shape> = OnceLock::new();
        let cell = match self {
            Self::Full => &FULL,
            Self::Mobile => &MOBILE,
        };
        cell.get_or_init(|| {
            shape::parse(self.text())
                .unwrap_or_else(|e| panic!("the built-in {} board: {e}", self.name()))
        })
    }
}

/// What the keyboard is made of besides its layer: the keymap the Latin keys follow, the
/// built-in board of each form, a shape of one's own over it, and how wide the split keyboard's
/// halves are.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrangement {
    pub keymap: Keymap,
    /// The board of the full-width keyboard, and of the split one.
    pub style: Style,
    pub split_style: Style,
    pub shape: Option<Shape>,
    /// Each half of the split keyboard takes this share of the width.
    pub split_width: f64,
}

impl Default for Arrangement {
    fn default() -> Self {
        Self::US
    }
}

impl Arrangement {
    pub const US: Self = Self {
        keymap: Keymap::US,
        style: Style::Full,
        split_style: Style::Full,
        shape: None,
        split_width: SPLIT_FRACTION,
    };

    pub fn style(&self, form: Form) -> Style {
        match form {
            Form::Full => self.style,
            Form::Split => self.split_style,
        }
    }

    /// A page as one's own shape writes it, or as the board does (its first page of symbols
    /// for one it does not have), with the width its rows spread over.
    fn page(&self, form: Form, page: Page) -> (&PageDef, f64) {
        let style = self.style(form);
        let board = style.shape();
        let units = |s: &Shape| s.units.or(board.units).unwrap_or(0.0);
        match self
            .shape
            .as_ref()
            .and_then(|s| Some((s.page(page)?, units(s))))
        {
            Some(found) => found,
            None => {
                let def = board.page(page).or_else(|| board.page(Page::Symbols));
                (
                    def.unwrap_or_else(|| {
                        panic!(
                            "the built-in {} board has no {} page",
                            style.name(),
                            page.name()
                        )
                    }),
                    units(board),
                )
            }
        }
    }
}

/// The page a layer shows, and whether shifted.
pub(super) fn page_of(layer: Layer) -> (Page, bool) {
    match layer {
        Layer::Hangul => (Page::Hangul, false),
        Layer::HangulShift => (Page::Hangul, true),
        Layer::Latin => (Page::Latin, false),
        Layer::LatinShift => (Page::Latin, true),
        Layer::Symbols => (Page::Symbols, false),
        Layer::Symbols2 => (Page::Symbols2, false),
        Layer::Function => (Page::Function, false),
    }
}

pub(super) fn layer_of(page: Page, shift: bool) -> Layer {
    match (page, shift) {
        (Page::Hangul, false) => Layer::Hangul,
        (Page::Hangul, true) => Layer::HangulShift,
        (Page::Latin, false) => Layer::Latin,
        (Page::Latin, true) => Layer::LatinShift,
        (Page::Symbols, _) => Layer::Symbols,
        (Page::Symbols2, _) => Layer::Symbols2,
        (Page::Function, _) => Layer::Function,
    }
}

/// The key a page's key is on its plain or shifted face; none for a key kept only for a letter
/// the keymap does not put there.
fn cell(def: &KeyDef, keymap: &Keymap, shift: bool) -> Option<Cell> {
    if let ShapeKey::Code(code) = def.key
        && def.if_letter
        && !keymap
            .char(code, false)
            .or_else(|| us_char(code, false))
            .is_some_and(char::is_alphabetic)
    {
        return None;
    }
    let label = if shift {
        def.shift_label.as_ref().or(def.label.as_ref())
    } else {
        def.label.as_ref()
    };
    let (own, action) = match def.key {
        ShapeKey::Char {
            plain,
            shift: shifted,
        } => {
            let c = if shift {
                shifted.unwrap_or_else(|| plain.to_uppercase().next().unwrap_or(plain))
            } else {
                plain
            };
            (c.to_string(), Action::Char(c))
        }
        ShapeKey::Code(code) => match keymap.char(code, shift).or_else(|| us_char(code, shift)) {
            Some(c) => (c.to_string(), Action::Char(c)),
            None => (action_label(Action::Key(code)), Action::Key(code)),
        },
        ShapeKey::Action(action) => (action_label(action), action),
    };
    Some(Cell {
        label: label.cloned().unwrap_or(own),
        action,
        width: def.width,
        long: def.long.clone(),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub label: String,
    pub action: Action,
    /// Position and size in pixels within the keyboard area.
    pub rect: (f64, f64, f64, f64),
}

/// A key of a row before it is placed.
#[derive(Debug, Clone)]
struct Cell {
    label: String,
    action: Action,
    width: f64,
    long: Vec<char>,
}

pub(super) struct Row {
    cells: Vec<Cell>,
    split: Option<usize>,
    indent: f64,
}

impl Row {
    fn width(&self) -> f64 {
        self.indent + self.cells.iter().map(|c| c.width).sum::<f64>()
    }
}

/// The rows `layer` shows, the width they spread over, and where a long press looks.
pub(super) fn rows(
    arrangement: &Arrangement,
    form: Form,
    layer: Layer,
) -> (Vec<Row>, f64, &[LongFrom]) {
    let (page, shift) = page_of(layer);
    let (def, units) = arrangement.page(form, page);
    let rows: Vec<Row> = def
        .rows
        .iter()
        .map(|r| {
            let mut row = Row {
                cells: Vec::new(),
                split: r.split,
                indent: r.indent,
            };
            for (i, key) in r.keys.iter().enumerate() {
                match cell(key, &arrangement.keymap, shift) {
                    Some(cell) => row.cells.push(cell),
                    None => row.split = row.split.map(|s| if i < s { s - 1 } else { s }),
                }
            }
            row
        })
        .collect();
    let units = rows.iter().map(Row::width).fold(units, f64::max);
    (rows, units, &def.long)
}

/// Keys laid out in a keyboard area of `size` pixels, each row spread over the shape's width
/// in key units (a wider row over its own).
pub fn layout(arrangement: &Arrangement, form: Form, layer: Layer, size: (f64, f64)) -> Vec<Key> {
    placed(arrangement, form, layer, size)
        .into_iter()
        .map(|(k, _)| k)
        .collect()
}

pub(super) fn placed(
    arrangement: &Arrangement,
    form: Form,
    layer: Layer,
    size: (f64, f64),
) -> Vec<(Key, Vec<char>)> {
    let (rows, units, _) = rows(arrangement, form, layer);
    let row_h = size.1 / rows.len() as f64;
    let mut keys = Vec::new();
    match form {
        Form::Full => {
            let unit = size.0 / units;
            for (i, row) in rows.iter().enumerate() {
                place(
                    &mut keys,
                    &row.cells,
                    (row.indent * unit, i as f64 * row_h),
                    unit,
                    row_h,
                );
            }
        }
        Form::Split => {
            let mut halves: Vec<(Vec<Cell>, Vec<Cell>)> = rows.iter().map(halves).collect();
            let width = |cells: &[Cell]| cells.iter().map(|k| k.width).sum::<f64>();
            let widest = rows
                .iter()
                .zip(&halves)
                .map(|(row, (l, r))| (row.indent + width(l)).max(width(r)))
                .fold(units / 2.0 + 0.75, f64::max);
            for (row, (left, right)) in rows.iter().zip(&mut halves) {
                if row.split.is_none() {
                    continue;
                }
                let (Some(last), Some(first)) = (left.last().cloned(), right.first().cloned())
                else {
                    continue;
                };
                let types = |c: &Cell| matches!(c.action, Action::Char(_));
                if types(&last) && width(right) + last.width <= widest {
                    right.insert(0, last);
                } else if types(&first) && row.indent + width(left) + first.width <= widest {
                    left.push(first);
                }
            }
            let unit = size.0 * arrangement.split_width / widest;
            for (i, (row, (left, right))) in rows.iter().zip(&halves).enumerate() {
                let y = i as f64 * row_h;
                place(&mut keys, left, (row.indent * unit, y), unit, row_h);
                place(
                    &mut keys,
                    right,
                    (size.0 - width(right) * unit, y),
                    unit,
                    row_h,
                );
            }
        }
    }
    keys
}

/// A row's keys under the left thumb and under the right: where the shape says, a space bar
/// under each thumb, or else about half the row each, with the key at the cut on both sides.
/// A row cut where the shape says repeats a character key at the cut only where the half has room.
fn halves(row: &Row) -> (Vec<Cell>, Vec<Cell>) {
    let cells = &row.cells;
    match (
        row.split,
        cells.iter().position(|k| k.action == Action::Space),
    ) {
        (Some(at), _) => (cells[..at].to_vec(), cells[at..].to_vec()),
        (None, Some(s)) => {
            let half_space = Cell {
                width: cells[s].width / 2.0,
                ..cells[s].clone()
            };
            let mut left = cells[..s].to_vec();
            left.push(half_space.clone());
            let mut right = vec![half_space];
            right.extend_from_slice(&cells[s + 1..]);
            (left, right)
        }
        (None, None) => {
            let at = split_point(cells, cells.iter().map(|k| k.width).sum::<f64>() / 2.0);
            let shared = if at > 0 && at < cells.len() {
                at - 1
            } else {
                at
            };
            (cells[..at].to_vec(), cells[shared..].to_vec())
        }
    }
}

/// Each half of the split keyboard takes this share of the width unless set.
pub(crate) const SPLIT_FRACTION: f64 = 0.36;

/// Index where the cumulative width first reaches `target`, so both halves get about half a row.
fn split_point(row: &[Cell], target: f64) -> usize {
    let mut acc = 0.0;
    for (i, k) in row.iter().enumerate() {
        if acc + k.width / 2.0 >= target {
            return i;
        }
        acc += k.width;
    }
    row.len()
}

fn place(keys: &mut Vec<(Key, Vec<char>)>, row: &[Cell], origin: (f64, f64), unit: f64, h: f64) {
    let mut x = origin.0;
    for c in row {
        keys.push((
            Key {
                label: c.label.clone(),
                action: c.action,
                rect: (x, origin.1, c.width * unit, h),
            },
            c.long.clone(),
        ));
        x += c.width * unit;
    }
}

/// The key under a touch, or the nearest one within its row when the touch falls in a gap.
pub fn hit(keys: &[Key], x: f64, y: f64) -> Option<&Key> {
    let inside = |k: &&Key| {
        x >= k.rect.0 && x < k.rect.0 + k.rect.2 && y >= k.rect.1 && y < k.rect.1 + k.rect.3
    };
    if let Some(k) = keys.iter().find(inside) {
        return Some(k);
    }
    let row: Vec<&Key> = keys
        .iter()
        .filter(|k| y >= k.rect.1 && y < k.rect.1 + k.rect.3)
        .collect();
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
    use crate::{Modifier, alternates, code};

    #[test]
    fn long_press_offers_the_shifted_key_and_the_symbol() {
        let size = (1500.0, 500.0);
        let labels = |layer, label| {
            let keys = layout(&Arrangement::US, Form::Full, layer, size);
            alternates(
                &Arrangement::US,
                Form::Full,
                layer,
                size,
                &find(&keys, label),
            )
            .into_iter()
            .map(|k| (k.label, k.action))
            .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(Layer::Hangul, "ㅂ"),
            [
                ("ㅃ".to_owned(), Action::Char('Q')),
                ("·".to_owned(), Action::Char('·'))
            ]
        );
        assert_eq!(
            labels(Layer::Hangul, "ㅁ"),
            [("@".to_owned(), Action::Char('@'))],
            "no ㅁ twice"
        );
        assert_eq!(
            labels(Layer::Latin, "a"),
            [
                ("A".to_owned(), Action::Char('A')),
                ("@".to_owned(), Action::Char('@'))
            ]
        );
        assert_eq!(
            labels(Layer::Latin, "1"),
            [("!".to_owned(), Action::Char('!'))]
        );
        assert!(labels(Layer::Latin, "Tab").is_empty());
        let split = layout(&Arrangement::US, Form::Split, Layer::Latin, (1600.0, 300.0));
        assert_eq!(
            alternates(
                &Arrangement::US,
                Form::Split,
                Layer::Latin,
                (1600.0, 300.0),
                &find(&split, "p")
            )[0]
            .label,
            "P"
        );
    }

    fn find(keys: &[Key], label: &str) -> Key {
        keys.iter().find(|k| k.label == label).cloned().unwrap()
    }

    #[test]
    fn every_row_spans_the_width() {
        for layer in ALL_LAYERS {
            let keys = layout(&Arrangement::US, Form::Full, layer, (1500.0, 500.0));
            for row in 0..5 {
                let y = row as f64 * 100.0;
                let span: f64 = keys
                    .iter()
                    .filter(|k| k.rect.1 == y)
                    .map(|k| k.rect.2)
                    .sum();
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
        assert_eq!(
            find(&keys, "↑").rect.0,
            find(&keys, "↓").rect.0,
            "↑ sits over ↓"
        );
        let shifted = layout(
            &Arrangement::US,
            Form::Full,
            Layer::HangulShift,
            (1500.0, 500.0),
        );
        assert_eq!(find(&shifted, "ㄲ").action, Action::Char('R'));
        assert_eq!(
            find(&shifted, "!").action,
            Action::Char('!'),
            "shift reaches the number row"
        );
    }

    #[test]
    fn hold_layers_swap_keys_in_place() {
        let sym = layout(
            &Arrangement::US,
            Form::Full,
            Layer::Symbols,
            (1500.0, 500.0),
        );
        let base = layout(&Arrangement::US, Form::Full, Layer::Latin, (1500.0, 500.0));
        assert_eq!(
            hit(&sym, 160.0, 150.0).unwrap().action,
            Action::Char('·'),
            "q becomes ·"
        );
        assert_eq!(hit(&base, 160.0, 150.0).unwrap().action, Action::Char('q'));
        let fun = layout(
            &Arrangement::US,
            Form::Full,
            Layer::Function,
            (1500.0, 500.0),
        );
        assert_eq!(find(&fun, "F12").action, Action::Key(code::F12));
        assert_eq!(find(&fun, "Home").rect, find(&base, "←").rect);
    }

    #[test]
    fn split_keeps_both_halves_at_the_edges() {
        let keys = layout(
            &Arrangement::US,
            Form::Split,
            Layer::Hangul,
            (1600.0, 300.0),
        );
        assert_eq!(find(&keys, "Esc").rect.0, 0.0);
        let half = 1600.0 * SPLIT_FRACTION;
        assert!(
            keys.iter()
                .all(|k| k.rect.0 + k.rect.2 <= half + 1e-9 || k.rect.0 >= 1600.0 - half - 1e-9),
            "nothing in the middle"
        );
        for row in 0..5 {
            let y = row as f64 * 60.0;
            let row_end = keys
                .iter()
                .filter(|k| k.rect.1 == y)
                .map(|k| k.rect.0 + k.rect.2)
                .fold(0.0, f64::max);
            assert!(
                (row_end - 1600.0).abs() < 1e-9,
                "row {row} reaches the right edge"
            );
        }
        assert_eq!(
            keys.iter().filter(|k| k.action == Action::Space).count(),
            2,
            "space on both thumbs"
        );
    }

    #[test]
    fn the_key_at_the_cut_is_under_both_thumbs() {
        let keys = layout(&Arrangement::US, Form::Split, Layer::Latin, (1600.0, 300.0));
        for label in ["6", "y", "h", "b"] {
            let at: Vec<f64> = keys
                .iter()
                .filter(|k| k.label == label)
                .map(|k| k.rect.0)
                .collect();
            assert!(
                at.len() == 2 && at[0] < 800.0 && at[1] > 800.0,
                "{label} on both sides: {at:?}"
            );
        }
        assert_eq!(keys.iter().filter(|k| k.label == "t").count(), 1);
        let mobile = Arrangement {
            split_style: Style::Mobile,
            ..Arrangement::US
        };
        let hangul = layout(&mobile, Form::Split, Layer::Hangul, (1600.0, 300.0));
        let twice: Vec<&str> = hangul
            .iter()
            .filter(|k| k.action != Action::Space)
            .filter(|k| hangul.iter().filter(|o| o.label == k.label).count() == 2)
            .map(|k| k.label.as_str())
            .collect();
        assert_eq!(
            twice,
            ["ㅎ", "ㅎ", "ㅍ", "ㅍ"],
            "where the shape cuts, a key repeats only where its half has room"
        );
        assert!(
            (find(&hangul, "ㅂ").rect.2 - 1600.0 * SPLIT_FRACTION / 5.75).abs() < 1e-9,
            "the keys stay as wide as without the repeat"
        );
    }

    #[test]
    fn the_split_halves_are_as_wide_as_set() {
        let narrow = Arrangement {
            split_width: 0.3,
            ..Arrangement::US
        };
        let keys = layout(&narrow, Form::Split, Layer::Hangul, (1600.0, 300.0));
        let half = 1600.0 * 0.3;
        assert!(
            keys.iter()
                .all(|k| k.rect.0 + k.rect.2 <= half + 1e-9 || k.rect.0 >= 1600.0 - half - 1e-9)
        );
        let left_end = |a: &Arrangement| {
            layout(a, Form::Split, Layer::Hangul, (1600.0, 300.0))
                .iter()
                .map(|k| k.rect.0 + k.rect.2)
                .filter(|&x| x < 800.0)
                .fold(0.0, f64::max)
        };
        assert!(
            left_end(&narrow) < left_end(&Arrangement::US) * 0.85,
            "narrower than the default"
        );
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
const ALL_LAYERS: [Layer; 7] = [
    Layer::Hangul,
    Layer::HangulShift,
    Layer::Latin,
    Layer::LatinShift,
    Layer::Symbols,
    Layer::Symbols2,
    Layer::Function,
];

#[cfg(test)]
mod mobile_tests {
    use super::*;
    use crate::{Modifier, alternates, code, hints};

    const MOBILE: Arrangement = Arrangement {
        keymap: Keymap::US,
        style: Style::Mobile,
        split_style: Style::Mobile,
        shape: None,
        split_width: SPLIT_FRACTION,
    };
    const SIZE: (f64, f64) = (1000.0, 400.0);

    fn find(keys: &[Key], label: &str) -> Key {
        keys.iter()
            .find(|k| k.label == label)
            .cloned()
            .unwrap_or_else(|| panic!("no {label}"))
    }

    #[test]
    fn every_ascii_character_is_on_a_letter_or_symbol_page() {
        let typed: Vec<char> = [
            Layer::Latin,
            Layer::LatinShift,
            Layer::Symbols,
            Layer::Symbols2,
        ]
        .into_iter()
        .flat_map(|l| layout(&MOBILE, Form::Full, l, SIZE))
        .filter_map(|k| match k.action {
            Action::Char(c) => Some(c),
            _ => None,
        })
        .collect();
        let missing: String = (0x21u8..=0x7e)
            .map(char::from)
            .filter(|c| !typed.contains(c))
            .collect();
        assert!(missing.is_empty(), "not on the board: {missing}");
    }

    #[test]
    fn four_rows_of_ten_units_with_the_middle_row_set_in() {
        let keys = layout(&MOBILE, Form::Full, Layer::Hangul, SIZE);
        assert_eq!(find(&keys, "ㅂ").rect, (0.0, 0.0, 100.0, 100.0));
        assert_eq!(find(&keys, "ㅁ").rect.0, 50.0, "half a key in");
        assert_eq!(
            hit(&keys, 10.0, 150.0).unwrap().label,
            "ㅁ",
            "the gap before it is its own"
        );
        assert_eq!(find(&keys, "⌫").rect, (850.0, 200.0, 150.0, 100.0));
        assert_eq!(
            keys.iter()
                .filter(|k| k.rect.1 == 300.0)
                .map(|k| k.label.as_str())
                .collect::<Vec<_>>(),
            ["123", "한/영", ",", "", ".", "⏎"]
        );
        for layer in ALL_LAYERS {
            for row in 0..4 {
                let y = row as f64 * 100.0;
                let end = layout(&MOBILE, Form::Full, layer, SIZE)
                    .iter()
                    .filter(|k| k.rect.1 == y)
                    .map(|k| k.rect.0 + k.rect.2)
                    .fold(0.0, f64::max);
                assert!(end <= 1000.0 + 1e-9, "{layer:?} row {row} ends at {end}");
            }
        }
    }

    #[test]
    fn split_puts_consonants_left_and_vowels_right() {
        let keys = layout(&MOBILE, Form::Split, Layer::Hangul, (1600.0, 400.0));
        let left = |label: &str| find(&keys, label).rect.0 < 800.0;
        for c in [
            "ㅂ", "ㅈ", "ㄷ", "ㄱ", "ㅅ", "ㅁ", "ㄴ", "ㅇ", "ㄹ", "ㅎ", "ㅋ", "ㅌ", "ㅊ", "ㅍ",
            "⇧", "123",
        ] {
            assert!(left(c), "{c} on the left");
        }
        for c in [
            "ㅛ", "ㅕ", "ㅑ", "ㅐ", "ㅔ", "ㅗ", "ㅓ", "ㅏ", "ㅣ", "ㅠ", "ㅜ", "ㅡ", "⌫", "⏎",
        ] {
            assert!(!left(c), "{c} on the right");
        }
        assert_eq!(
            keys.iter().filter(|k| k.action == Action::Space).count(),
            2,
            "space on both thumbs"
        );
        let half = 1600.0 * SPLIT_FRACTION;
        assert!(
            keys.iter()
                .all(|k| k.rect.0 + k.rect.2 <= half + 1e-9 || k.rect.0 >= 1600.0 - half - 1e-9),
            "nothing in the middle"
        );
    }

    #[test]
    fn a_long_press_offers_the_shifted_letter_then_the_symbol_in_its_place() {
        let offered = |layer, label: &str| {
            let keys = layout(&MOBILE, Form::Full, layer, SIZE);
            alternates(&MOBILE, Form::Full, layer, SIZE, &find(&keys, label))
                .into_iter()
                .map(|k| k.label)
                .collect::<Vec<_>>()
        };
        assert_eq!(offered(Layer::Hangul, "ㅂ"), ["ㅃ", "1"]);
        assert_eq!(offered(Layer::Hangul, "ㅁ"), ["@"]);
        assert_eq!(offered(Layer::Latin, "q"), ["Q", "1"]);
        assert_eq!(offered(Layer::Latin, "l"), ["L", ")"]);
        assert_eq!(offered(Layer::Latin, "m"), ["M", "?"]);
        assert_eq!(offered(Layer::Latin, "."), ["…", "!", "?"]);
        let symbols = layout(&MOBILE, Form::Full, Layer::Symbols, SIZE);
        let row = |keys: &[Key], y: f64| {
            keys.iter()
                .filter(|k| k.rect.1 == y && matches!(k.action, Action::Char(_)))
                .map(|k| k.label.clone())
                .collect::<Vec<_>>()
        };
        let letters = layout(&MOBILE, Form::Full, Layer::Latin, SIZE);
        for (y, of) in [(100.0, 100.0), (200.0, 200.0)] {
            let longs: Vec<String> = row(&letters, y)
                .iter()
                .map(|l| offered(Layer::Latin, l)[1].clone())
                .collect();
            assert_eq!(
                longs,
                row(&symbols, of)[..longs.len()],
                "row at {y} offers the 123 page's row in order"
            );
        }
        let hints = hints(&MOBILE, Form::Full, Layer::Hangul, SIZE);
        let at = |label: &str| {
            hints
                .iter()
                .find(|h| {
                    h.0 == find(&layout(&MOBILE, Form::Full, Layer::Hangul, SIZE), label).rect
                })
                .map(|h| (h.1.clone(), h.2.clone()))
        };
        assert_eq!(at("ㅂ"), Some((Some("ㅃ".into()), Some("1".into()))));
        assert_eq!(at("ㅁ"), Some((None, Some("@".into()))));
    }

    #[test]
    fn page_keys_and_the_function_page() {
        let symbols = layout(&MOBILE, Form::Full, Layer::Symbols, SIZE);
        assert_eq!(find(&symbols, "ABC").action, Action::Page(None));
        assert_eq!(
            find(&symbols, "#+=").action,
            Action::Page(Some(Layer::Symbols2))
        );
        assert_eq!(
            find(&symbols, "Fn").action,
            Action::Page(Some(Layer::Function))
        );
        assert_eq!(
            find(&symbols, "ABC").rect,
            find(&layout(&MOBILE, Form::Full, Layer::Latin, SIZE), "123").rect,
            "ABC where 123 was"
        );
        let more = layout(&MOBILE, Form::Full, Layer::Symbols2, SIZE);
        assert_eq!(
            find(&more, "123").action,
            Action::Page(Some(Layer::Symbols))
        );
        assert_eq!(find(&more, "[").action, Action::Char('['));
        let function = layout(&MOBILE, Form::Full, Layer::Function, SIZE);
        for label in [
            "F1", "F12", "Esc", "Tab", "Del", "Ctrl", "Alt", "Super", "←", "↑", "↓", "→", "PgUp",
            "Home",
        ] {
            find(&function, label);
        }
        assert_eq!(find(&function, "Ctrl").action, Action::Mod(Modifier::Ctrl));
        let full = Arrangement {
            split_style: Style::Mobile,
            ..Arrangement::US
        };
        assert_eq!(
            find(&layout(&full, Form::Full, Layer::Symbols2, SIZE), "Esc").action,
            Action::Key(code::ESC),
            "a board without the page shows its symbols"
        );
        assert_eq!(
            layout(&full, Form::Split, Layer::Hangul, SIZE).len(),
            layout(&MOBILE, Form::Split, Layer::Hangul, SIZE).len(),
            "each form its own board"
        );
    }

    #[test]
    fn a_keymaps_letters_where_the_board_has_no_key_stay() {
        let de = Keymap::new([
            (21, [Some('z'), Some('Z')]),
            (44, [Some('y'), Some('Y')]),
            (26, [Some('ü'), Some('Ü')]),
            (39, [Some('ö'), Some('Ö')]),
            (40, [Some('ä'), Some('Ä')]),
            (12, [Some('ß'), Some('?')]),
            (86, [Some('<'), Some('>')]),
        ]);
        let arrangement = Arrangement {
            keymap: de,
            ..MOBILE
        };
        let keys = layout(&arrangement, Form::Full, Layer::Latin, SIZE);
        for c in ["ü", "ö", "ä", "ß", "z", "y"] {
            find(&keys, c);
        }
        assert!(
            !keys
                .iter()
                .any(|k| k.label == "<" || k.label == ";" || k.label == "["),
            "no punctuation from the US places"
        );
        let split = layout(&arrangement, Form::Split, Layer::Latin, (1600.0, 400.0));
        assert!(
            find(&split, "c").rect.0 < 800.0 && find(&split, "b").rect.0 > 800.0,
            "the split stays after v"
        );
        let us = layout(&MOBILE, Form::Full, Layer::Latin, SIZE);
        assert_eq!(us.iter().filter(|k| k.rect.1 == 0.0).count(), 10);
    }
}

#[cfg(test)]
mod arrangement_tests {
    use super::*;
    use crate::parse;

    /// QWERTZ's letters that move: Y and Z swap places.
    fn qwertz() -> Keymap {
        Keymap::new([
            (21, [Some('z'), Some('Z')]),
            (44, [Some('y'), Some('Y')]),
            (12, [Some('ß'), Some('?')]),
            (26, [Some('ü'), Some('Ü')]),
        ])
    }

    fn label_at(keys: &[Key], code: u32) -> String {
        let us = us_char(code, false).unwrap();
        let built = layout(&Arrangement::US, Form::Full, Layer::Latin, (1500.0, 500.0));
        let rect = built
            .iter()
            .find(|k| k.action == Action::Char(us))
            .unwrap()
            .rect;
        keys.iter().find(|k| k.rect == rect).unwrap().label.clone()
    }

    #[test]
    fn latin_keys_follow_the_keymap_by_position() {
        let arrangement = Arrangement {
            keymap: qwertz(),
            ..Default::default()
        };
        let keys = layout(&arrangement, Form::Full, Layer::Latin, (1500.0, 500.0));
        assert_eq!(
            (
                label_at(&keys, 21),
                label_at(&keys, 44),
                label_at(&keys, 12),
                label_at(&keys, 26)
            ),
            ("z".into(), "y".into(), "ß".into(), "ü".into())
        );
        assert_eq!(
            label_at(&keys, 16),
            "q",
            "the rest as the keymap leaves them"
        );
        let z = keys.iter().find(|k| k.label == "z").unwrap();
        assert_eq!(z.action, Action::Char('z'));
        let shifted = layout(&arrangement, Form::Full, Layer::LatinShift, (1500.0, 500.0));
        assert!(shifted.iter().any(|k| k.label == "Z" && k.rect == z.rect));
        let hangul = layout(&arrangement, Form::Full, Layer::Hangul, (1500.0, 500.0));
        assert_eq!(
            hangul,
            layout(&Arrangement::US, Form::Full, Layer::Hangul, (1500.0, 500.0)),
            "2-bul stays where it is"
        );
        assert_eq!(
            arrangement.keymap.key('z'),
            Some((21, false)),
            "and goes out as that key"
        );
        assert_eq!(arrangement.keymap.key('Ü'), Some((26, true)));
        assert_eq!(arrangement.keymap.key('é'), None);
        assert_eq!(Keymap::US.key('z'), Some((44, false)));
    }

    #[test]
    fn a_shape_of_ones_own_takes_the_latin_layers() {
        let shape = parse(
            r#"version = 2
[latin]
[[latin.row]]
keys = ["q", { code = 21 }, { action = "backspace", width = 2 }]
[[latin.row]]
keys = [{ action = "esc" }, { action = "space", label = "space", width = 3 }]
"#,
        )
        .unwrap();
        let arrangement = Arrangement {
            keymap: qwertz(),
            shape: Some(shape),
            ..Default::default()
        };
        let keys = layout(&arrangement, Form::Full, Layer::Latin, (1500.0, 500.0));
        let labels: Vec<&str> = keys.iter().map(|k| k.label.as_str()).collect();
        assert_eq!(labels, ["q", "z", "⌫", "Esc", "space"]);
        assert_eq!(
            keys[0].rect,
            (0.0, 0.0, 100.0, 250.0),
            "spread as fifteen units"
        );
        let shifted = layout(&arrangement, Form::Full, Layer::LatinShift, (1500.0, 500.0));
        assert_eq!(
            (shifted[0].label.as_str(), shifted[1].label.as_str()),
            ("Q", "Z")
        );
        assert_eq!(
            layout(&arrangement, Form::Full, Layer::Hangul, (1500.0, 500.0)).len(),
            layout(&Arrangement::US, Form::Full, Layer::Hangul, (1500.0, 500.0)).len(),
            "Hangul is built in"
        );
        let split = layout(&arrangement, Form::Split, Layer::Latin, (1600.0, 300.0));
        assert_eq!(
            split.len(),
            7,
            "the space bar is cut in two, and the key at the cut repeats"
        );
    }
}
