//! ext-data-control-v1 and wlr-data-control-unstable-v1: clipboard managers (cliphist,
//! wl-paste --watch, shells' clipboard history) read and set the clipboard without a window.
//! There is no primary selection.

use smithay::wayland::selection::{ext_data_control, wlr_data_control};

use crate::state::Subline;

impl ext_data_control::DataControlHandler for Subline {
    fn data_control_state(&mut self) -> &mut ext_data_control::DataControlState {
        &mut self.protocols.ext_data_control
    }
}

impl wlr_data_control::DataControlHandler for Subline {
    fn data_control_state(&mut self) -> &mut wlr_data_control::DataControlState {
        &mut self.protocols.wlr_data_control
    }
}
