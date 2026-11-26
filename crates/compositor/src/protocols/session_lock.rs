//! ext-session-lock: a client (swaylock, a shell's lock screen) locks the session; see `lock/`.

use smithay::{
    output::Output,
    reexports::wayland_server::protocol::wl_output::WlOutput,
    wayland::session_lock::{
        LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker,
    },
};

use crate::state::Subline;

impl SessionLockHandler for Subline {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.protocols.session_lock
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        self.lock_request(confirmation);
    }

    fn unlock(&mut self) {
        self.lock_client_unlock();
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        if let Some(output) = Output::from_resource(&output) {
            self.lock_surface_added(surface, output);
        }
    }
}
