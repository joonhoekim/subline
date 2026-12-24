//! The on-screen keyboard of a 952x1520 portrait output (see src/osk/): 250 px tall above the
//! bottom-edge zone (3.5 mm = 28.07 px, rounded up, plus `SPACE_S`). Keys are found where
//! `subline_osk_layout` puts them, so a test names a key, not a place.

use std::sync::Arc;

use subline_desktop::theme::SPACE_S;
use subline_osk_layout::{Action, Arrangement, Form, Gives, Keymap, Letters, Style, View};

pub const TOP: f64 = 1520.0 - (29 + SPACE_S) as f64 - 250.0;
const SIZE: (f64, f64) = (952.0, 250.0);

/// The pages of the Korean board and of a US keymap's.
#[derive(Debug, Clone, Copy)]
pub enum Layer {
    Hangul,
    Latin,
    Symbols,
    Symbols2,
    Function,
}

fn centre(rect: (f64, f64, f64, f64), height: f64) -> (f64, f64) {
    (
        (rect.0 + rect.2 / 2.0) / SIZE.0,
        (1520.0 - 35.0 - height + rect.1 + rect.3 / 2.0) / 1520.0,
    )
}

/// The first key on `layer` that `pick` takes, as a point on the output (0..1).
pub fn key_where(layer: Layer, pick: impl Fn(&str, &Action) -> bool) -> (f64, f64) {
    key_on(Style::Full, layer, pick)
}

/// The first key of `style`'s `layer` that `pick` takes.
pub fn key_on(style: Style, layer: Layer, pick: impl Fn(&str, &Action) -> bool) -> (f64, f64) {
    key_sized(style, layer, SIZE.1, pick)
}

/// The same on a keyboard `height` px tall (`keyboard.height_portrait` times 250).
pub fn key_sized(
    style: Style,
    layer: Layer,
    height: f64,
    pick: impl Fn(&str, &Action) -> bool,
) -> (f64, f64) {
    use subline_osk_layout::Layer as Shown;
    let us = Arc::new(Keymap::us());
    let letters = match layer {
        Layer::Latin => Letters::of_keymap(us),
        _ => Letters::built_in("ko", us).unwrap(),
    };
    let shown = match layer {
        Layer::Hangul | Layer::Latin => Shown::Letters,
        Layer::Symbols => Shown::Symbols,
        Layer::Symbols2 => Shown::Symbols2,
        Layer::Function => Shown::Function,
    };
    let arrangement = Arrangement {
        style,
        ..Arrangement::FULL
    };
    let view = View {
        arrangement: &arrangement,
        letters: &letters,
        keys_only: false,
        form: Form::Full,
        size: (SIZE.0, height),
    };
    let keys = view.keys(shown);
    let key = keys
        .iter()
        .find(|k| pick(&k.label, &k.action))
        .unwrap_or_else(|| panic!("no such key on {layer:?}"));
    centre(key.rect, height)
}

/// Whether a key gives `c`, as text or for its place to an input method.
pub fn types(action: &Action, c: char) -> bool {
    match action {
        Action::Type(typed) => match &typed.gives {
            Gives::Text(text) | Gives::Dead(text) => text.chars().eq([c]),
            Gives::Us(there) => *there == c,
        },
        _ => false,
    }
}

/// The key showing `label` on `layer`.
pub fn key(layer: Layer, label: &str) -> (f64, f64) {
    key_where(layer, |l, _| l == label)
}

/// The key showing `label` on the mobile board's `layer`.
pub fn mobile(layer: Layer, label: &str) -> (f64, f64) {
    key_on(Style::Mobile, layer, |l, _| l == label)
}

/// The mobile board's key typing `c` on `layer`.
pub fn mobile_char(layer: Layer, c: char) -> (f64, f64) {
    key_on(Style::Mobile, layer, |_, a| types(a, c))
}

/// The Latin key typing `c`.
pub fn letter(c: char) -> (f64, f64) {
    key_where(Layer::Latin, |_, a| types(a, c))
}

/// A point on the 60% keyboard by row and position in key units.
pub fn at(row: usize, units: f64) -> (f64, f64) {
    (units / 15.0, (TOP + 50.0 * row as f64 + 25.0) / 1520.0)
}

/// The top-left corner of a key's cell (its share of the row, gaps included) in output pixels,
/// for a key starting `units` into `row` of the 60% keyboard.
pub fn cell(row: usize, units: f64) -> (f64, f64) {
    (units * 952.0 / 15.0, TOP + 50.0 * row as f64)
}
