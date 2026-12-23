//! Cursor themes without the compositor: what a theme is (`theme.rs`, `art.rs`), which frame is
//! shown when (`play.rs`), those there are to choose from (`pick.rs`), writing one out for
//! other programs and systems (`export.rs`), and `subline cursor` (`command.rs`).

mod art;
mod builtin;
pub mod command;
pub mod export;
mod installed;
mod pick;
mod play;
mod shape;
mod theme;

pub use art::{Colours, Image};
pub use builtin::BUILT_IN;
pub use pick::{
    Cursors, FOLDER, Listed, Origin, exported_name, listed, load, name_for_apps, read, system_theme,
};
pub use play::{Part, Play, REST_AFTER, Shown, Timing};
pub use shape::{Icon, SHAPES, Shape, WINDOWS, stand_ins};
pub use theme::Theme;
