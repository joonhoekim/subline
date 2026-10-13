//! xdg-foreign-unstable-v2: a portal's dialog (file chooser, screen share picker) names the
//! window it belongs to across processes and is laid out over it as a dialog.

use smithay::wayland::xdg_foreign::{XdgForeignHandler, XdgForeignState};

use crate::state::Subline;

impl XdgForeignHandler for Subline {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.protocols.xdg_foreign
    }
}
