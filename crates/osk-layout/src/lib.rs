//! On-screen keyboard layouts and hit testing. Pure geometry: the compositor draws the keys
//! and turns actions into text.

mod alternates;
mod board;
mod keymap;
mod language;
mod layout;
mod shape;
mod text;

pub use alternates::Hint;
pub use board::{Action, Board, Latch, Layer, Modifier, Modifiers, Typed, action_label};
pub use keymap::{Keymap, LEVELS, Stroke, code, us_char, us_key};
pub use language::{BUILT_IN, BoardId, Gives, Language, Letters, Names};
pub use layout::{Arrangement, Form, Key, Style, View, hit};
pub use shape::{
    KeyDef, LongFrom, Page, PageDef, Part, RowDef, Rows, Shape, ShapeKey, action_word,
    action_words, parse,
};
pub use text::{is_letter, is_mark};
