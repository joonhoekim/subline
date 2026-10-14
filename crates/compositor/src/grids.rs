use smithay::{desktop::Window, output::Output};
pub use subline_shell::grids::MAX_GRIDS;

pub type Grids = subline_shell::grids::Grids<Window, Output>;
