//! Control center: GNOME-style quick settings dropping from the top right. Its tiles, header
//! buttons, sliders, power menu items and details are tables; the power button turns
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
pub use join::{HotspotAsk, Join};
pub use model::{CcFacts, CcView};
pub use tiles::{Seen, Tile};
pub use view::MARGIN;
