use smithay::backend::input::{InputBackend, InputEvent};

use crate::state::Subline;

impl Subline {
    /// A pen's (tablet tool's) motion, nearness, tip or button. None of it is acted on yet.
    pub(super) fn tablet_tool<I: InputBackend>(&mut self, _event: InputEvent<I>) {}
}
