//! Settings: every knob with its description, unit, range and default in one table,
//! read from TOML (`~/.config/subline/config.toml`). A value that is missing, of the wrong
//! type or out of range falls back to its default with a warning; nothing in a settings file
//! can stop the shell.

mod actions;
pub mod bind;
pub mod categories;
pub mod commands;
pub mod displays;
pub mod file;
mod edit;
mod i18n;
mod knobs;
pub mod lock_style;
pub mod look_file;
pub mod osk_shape;
pub mod osk_skin;
pub mod pip;
mod schema;
mod settings;
pub mod shaders;
pub mod sound_pack;

pub use actions::*;
pub use bind::{Combo, same_combo};
pub use edit::*;
pub use knobs::*;
pub use schema::*;
pub use settings::*;

/// How many drawers there are (`drawer:<n>`, from 1).
pub const DRAWERS: usize = 9;

#[cfg(test)]
mod tests;
