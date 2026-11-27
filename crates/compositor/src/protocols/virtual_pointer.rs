//! zwlr_virtual_pointer_v1: a pointer a client moves, as a remote desktop server does. Its
//! events go the way a mouse's do; absolute motion lands on the display the client named, or
//! across the displays as arranged. While one is there the top bar shows it.

use smithay::{
    backend::input::InputEvent,
    wayland::virtual_pointer::{VirtualPointerBackend, VirtualPointerHandler},
};

use crate::state::Subline;

impl VirtualPointerHandler for Subline {
    fn process_virtual_pointer_event(&mut self, event: InputEvent<VirtualPointerBackend>) {
        match event {
            InputEvent::DeviceAdded { device } => {
                tracing::info!("a remote pointer came");
                self.protocols.remote_pointers.push(device);
                self.request_redraw();
            }
            InputEvent::DeviceRemoved { device } => {
                tracing::info!("a remote pointer went");
                self.protocols.remote_pointers.retain(|d| *d != device);
                self.request_redraw();
            }
            event => self.process_input_event(event),
        }
    }
}
