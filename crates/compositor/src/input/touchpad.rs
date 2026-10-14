use smithay::backend::input::{InputBackend, InputEvent};

use crate::state::Subline;

impl Subline {
    /// A touchpad's swipe, pinch or hold. None of it is acted on yet.
    pub(super) fn touchpad_gesture<I: InputBackend>(&mut self, _event: InputEvent<I>) {}
}
