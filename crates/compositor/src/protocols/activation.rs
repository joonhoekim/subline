use smithay::{
    input::Seat,
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    wayland::xdg_activation::{XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData},
};

use crate::state::Subline;

impl XdgActivationHandler for Subline {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.activation
    }

    /// A token an app asks for counts only if it comes with the serial of an input event the
    /// app had since it got the keyboard, and the app has it still: a click on a link, not an
    /// app in the background wanting to come forward. Tokens subline makes itself (a
    /// notification's action) are not asked for here and always count.
    fn token_created(&mut self, _token: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        let Some(keyboard) = data.serial.as_ref().and_then(|(_, seat)| Seat::<Self>::from_resource(seat)).and_then(|seat| seat.get_keyboard()) else {
            return false;
        };
        let recent = data.serial.as_ref().zip(keyboard.last_enter()).is_some_and(|((serial, _), enter)| serial.is_no_older_than(&enter));
        let holder = keyboard.current_focus().and_then(|surface| surface.client()).map(|client| client.id());
        let valid = recent && holder.is_some() && holder == data.client_id;
        tracing::debug!(valid, app = data.app_id, "activation token");
        valid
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
        self.launch_raised();
        self.go_to_window(&target);
    }
}
