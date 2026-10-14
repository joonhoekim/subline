use smithay::backend::input::{InputBackend, InputEvent};

use crate::state::Subline;

impl Subline {
    /// A switch (a lid, tablet mode) turned. None of it is acted on yet.
    pub(super) fn switch_toggle<I: InputBackend>(&mut self, _event: InputEvent<I>) {}
}
