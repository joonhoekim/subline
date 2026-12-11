use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::idle_inhibit::IdleInhibitHandler,
};

use crate::state::Subline;

impl IdleInhibitHandler for Subline {
    fn inhibit(&mut self, surface: WlSurface) {
        self.power.inhibitors.insert(surface);
        self.power_look_again();
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.power.inhibitors.remove(&surface);
        self.power_look_again();
    }
}
