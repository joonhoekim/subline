//! Control center: GNOME-style quick settings dropping from the top right; the power button
//! turns it into the power menu.

mod model;
mod tiles;
mod touch;
mod view;

use self::model::*;
use self::tiles::*;

pub use model::{CcFacts, CcView, ControlCenter};
pub use tiles::Tile;
pub use view::MARGIN;
