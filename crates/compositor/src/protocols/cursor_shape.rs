//! cursor-shape-v1: a client names its cursor (text, pointer, resize…) instead of drawing it;
//! the seat hears it as a named cursor, drawn from the cursor theme (`cursor.rs`). A tablet
//! tool's own cursor requests are ignored.

use smithay::{input::tablet::TabletSeatHandler, reexports::wayland_server::protocol::wl_surface::WlSurface};

use crate::state::Subline;

impl TabletSeatHandler for Subline {
    type ToolFocus = WlSurface;
}
