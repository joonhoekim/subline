//! keyboard-shortcuts-inhibit-v1: a remote desktop or a virtual machine's window takes the shell's
//! shortcuts too while it has the keyboard. Every inhibitor asked for is granted; the system's
//! keys (VT switch, Ctrl+Alt+Backspace, the device's buttons and function keys) still go first.

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::keyboard_shortcuts_inhibit::{
        KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState, KeyboardShortcutsInhibitor,
        KeyboardShortcutsInhibitorSeat,
    },
};

use crate::state::Subline;

impl KeyboardShortcutsInhibitHandler for Subline {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.protocols.shortcuts_inhibit
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        inhibitor.activate();
    }
}

impl Subline {
    /// Whether `surface`, which has the keyboard, has the shortcuts to itself.
    pub fn shortcuts_inhibited(&self, surface: &WlSurface) -> bool {
        self.seat
            .keyboard_shortcuts_inhibitor_for_surface(surface)
            .is_some_and(|i| i.is_active())
    }
}
