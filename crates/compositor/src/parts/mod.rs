//! The parts surfaces share, drawn the way the look in use says. A surface calls a part and
//! never reads the look's parts itself; each part is its own file.

mod card;
pub mod figures;
mod glass;
mod meter;
mod numeral;
mod qr;
mod toggle;

pub use card::{card, edge, edged, inside, outlined, radius, see_through};
pub use glass::glassed;
pub use meter::{count, dots, lit, meter_dots};
pub use numeral::{figured, numeral, numeral_size};
pub use qr::qr;
pub use toggle::toggle_dot;
