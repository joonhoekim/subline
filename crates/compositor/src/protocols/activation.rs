use smithay::{
    input::Seat,
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    wayland::xdg_activation::{
        XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
    },
};

use crate::state::Subline;

impl XdgActivationHandler for Subline {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.activation
    }

    /// A token an app asks for counts only if it comes with the serial of an input event the
    /// app had since it got the keyboard, and the app has it still: a click on a link, not an
    /// app in the background wanting to come forward. Tokens subline makes itself (a
    /// notification's action) are not asked for here and always count. One that does not count
    /// is kept all the same, marked: a window called with it asks for attention.
    fn token_created(&mut self, _token: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        let valid = Self::token_counts(&data);
        if !valid {
            data.user_data.insert_if_missing(|| Unearned);
        }
        tracing::debug!(valid, app = data.app_id, "activation token");
        let now = std::time::Instant::now();
        self.protocols
            .activation
            .retain_tokens(|_, d| now.duration_since(d.timestamp) < KEPT);
        true
    }

    /// An app asks for one of its windows to come forward (a link opened elsewhere, a
    /// notification's action): it does, from a token that counts at most ten seconds old.
    /// Otherwise the window asks for attention, unless `attention.raise` lets it come anyway.
    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        self.protocols.activation.remove_token(&token);
        let given = token.to_string();
        let Some(window) = self.window_for_surface(&surface) else {
            return;
        };
        let target =
            match crate::state::parent_of(&window).and_then(|p| self.window_for_surface(&p)) {
                Some(parent) => parent,
                None => window,
            };
        let earned = data.user_data.get::<Unearned>().is_none()
            && data.timestamp.elapsed() <= std::time::Duration::from_secs(10);
        if !earned && !self.settings.flag("attention.raise") {
            self.attention_ask(target);
            return;
        }
        let drawer = self.launch_raised(&given);
        if !drawer.is_some_and(|i| self.drawer_raised(i, &target)) {
            self.go_to_window(&target);
        }
    }
}

/// Marks a token an app asked for without the right to come forward.
struct Unearned;

/// How long a token is kept for an app to use.
const KEPT: std::time::Duration = std::time::Duration::from_secs(60);

impl Subline {
    fn token_counts(data: &XdgActivationTokenData) -> bool {
        let Some(keyboard) = data
            .serial
            .as_ref()
            .and_then(|(_, seat)| Seat::<Self>::from_resource(seat))
            .and_then(|seat| seat.get_keyboard())
        else {
            return false;
        };
        let recent = data
            .serial
            .as_ref()
            .zip(keyboard.last_enter())
            .is_some_and(|((serial, _), enter)| serial.is_no_older_than(&enter));
        let holder = keyboard
            .current_focus()
            .and_then(|surface| surface.client())
            .map(|client| client.id());
        recent && holder.is_some() && holder == data.client_id
    }
}
