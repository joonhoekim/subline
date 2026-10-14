//! Control center: GNOME-style quick settings dropping from the top right. Its tiles, header
//! buttons, sliders, power menu items, tile menus and details are tables; the power button turns
//! it into the power menu, a tile's long press opens its detail inside it.

mod detail;
mod ipc;
mod items;
mod join;
mod model;
mod tiles;
mod touch;
mod view;

pub use detail::Detail;
pub use model::{CcFacts, CcView, ControlCenter};
pub use tiles::Tile;
pub use view::MARGIN;

use self::items::Menu;
