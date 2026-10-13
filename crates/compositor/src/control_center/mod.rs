//! Control center: GNOME-style quick settings dropping from the top right; the power button
//! turns it into the power menu.

mod model;
mod touch;
mod view;

use self::model::*;

pub use model::{CcFacts, CcView, ControlCenter};
pub use view::MARGIN;
