//! cursor-shape-v1: a client names its cursor (text, pointer, resize…) instead of drawing it;
//! the seat hears it as a named cursor, drawn from the cursor theme (`cursor.rs`). A tablet
//! tool's cursor, named so or set as a surface, is the pen's to keep (`input/tablet.rs`).

use smithay::{
    backend::input::TabletToolDescriptor,
    input::{pointer::CursorImageStatus, tablet::TabletSeatHandler},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

use crate::state::Subline;

impl TabletSeatHandler for Subline {
    type ToolFocus = WlSurface;

    fn tablet_tool_image(&mut self, tool: &TabletToolDescriptor, image: CursorImageStatus) {
        self.pen_tool_image(tool, image);
    }
}
