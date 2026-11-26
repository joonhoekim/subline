//! On-screen keyboard layouts and hit testing. Pure geometry: the compositor draws the keys
//! and turns actions into text.

mod alternates;
mod board;
mod keymap;
mod layout;
mod shape;

pub use alternates::{Hint, alternates, hints};
pub use board::{Action, Board, Latch, Layer, Modifier, Modifiers, action_label};
pub use keymap::{Keymap, code, us_char};
pub use layout::{Arrangement, Form, Key, Style, hit, layout};
pub use shape::{
    KeyDef, LongFrom, Page, PageDef, RowDef, Shape, ShapeKey, action_word, action_words, parse,
};
