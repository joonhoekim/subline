use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::xdg_activation::{XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData},
};

use crate::state::Subline;

impl XdgActivationHandler for Subline {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.activation
    }

    /// An app asks for one of its windows to come forward (a link opened elsewhere, a
    /// notification's action): it does, from a token at most ten seconds old.
    fn request_activation(&mut self, _token: XdgActivationToken, data: XdgActivationTokenData, surface: WlSurface) {
        if data.timestamp.elapsed() > std::time::Duration::from_secs(10) {
            return;
        }
        let Some(window) = self.window_for_surface(&surface) else { return };
        let target = match crate::state::parent_of(&window).and_then(|p| self.window_for_surface(&p)) {
            Some(parent) => parent,
            None => window,
        };
        self.go_to_window(&target);
    }
}
