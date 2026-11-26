use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::{
        compositor::with_states,
        fractional_scale::{FractionalScaleHandler, with_fractional_scale},
    },
};

use crate::state::Subline;

impl FractionalScaleHandler for Subline {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let Some(scale) = self
            .current_output()
            .or(self.main_output())
            .map(|o| o.current_scale().fractional_scale())
        else {
            return;
        };
        with_states(&surface, |states| {
            with_fractional_scale(states, |f| f.set_preferred_scale(scale));
        });
    }
}
