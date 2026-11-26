use smithay::{
    backend::allocator::dmabuf::Dmabuf,
    wayland::dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier},
};

use crate::state::Subline;

impl DmabufHandler for Subline {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.protocols.dmabuf
    }

    fn dmabuf_imported(
        &mut self,
        _global: &DmabufGlobal,
        dmabuf: Dmabuf,
        notifier: ImportNotifier,
    ) {
        // The renderer is the backend's: the import is tried once this dispatch is done.
        self.loop_handle.insert_idle(move |state| {
            if state.backend.import_dmabuf(&dmabuf) {
                let _ = notifier.successful::<Subline>();
            } else {
                notifier.failed();
            }
        });
    }
}
