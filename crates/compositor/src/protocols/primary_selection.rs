//! zwp-primary-selection-v1: what is selected is pasted with the middle button, apart from the
//! clipboard. Clipboard managers see it through data-control too.

use smithay::wayland::selection::primary_selection::{
    PrimarySelectionHandler, PrimarySelectionState,
};

use crate::state::Subline;

impl PrimarySelectionHandler for Subline {
    fn primary_selection_state(&mut self) -> &mut PrimarySelectionState {
        &mut self.protocols.primary_selection
    }
}
