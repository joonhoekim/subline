//! The tour (docs/design/tutorial.md): chapters of steps done on the shell itself. The steps are
//! data (`steps.toml`); a step is done when the shell's facts come to what it names, or change
//! from what they were when it began. What has been done is kept in a progress file.

mod figures;
mod i18n;
mod model;
mod progress;
mod walk;
mod ways;
mod words;

pub use figures::{Cap, Dir, GridBox, Labels, Shape, ShapeKind, Shelf, Space, grids, keys, space};
pub use model::{
    Chapter, Cond, Fact, Facts, Figure, SHOWN, Step, chapter, chapters, place, skipped,
};
pub use progress::Progress;
pub use walk::{Stage, Walk};
pub use ways::{how, ways};
pub use words::{Words, words};
