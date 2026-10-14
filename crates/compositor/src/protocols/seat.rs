//! The seat, selections and drag and drop (refused): keyboard focus carries the data device, the
//! primary selection and text input along.

use smithay::{
    input::{
        Seat, SeatHandler, SeatState,
        dnd::{DndGrabHandler, GrabType, Source},
        pointer::CursorImageStatus,
    },
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::Serial,
    wayland::{
        pointer_constraints::PointerConstraintsHandler,
        selection::{
            SelectionHandler,
            data_device::{DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler, set_data_device_focus},
            primary_selection::set_primary_focus,
        },
    },
};

use crate::state::Subline;

impl SeatHandler for Subline {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.protocols.seat
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor.status = image;
        self.request_redraw();
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let dh = &self.display_handle;
        let client = focused.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client.clone());
        set_primary_focus(dh, seat, client);
        self.text_input_focus(focused.cloned());
    }
}

impl PointerConstraintsHandler for Subline {
    fn new_constraint(&mut self, _surface: &WlSurface, _pointer: &smithay::input::pointer::PointerHandle<Self>) {
        self.pointer_constraint_activate();
    }
}

impl SelectionHandler for Subline {
    type SelectionUserData = String;

    fn send_selection(&mut self, _ty: smithay::wayland::selection::SelectionTarget, _mime_type: String, fd: std::os::fd::OwnedFd, _seat: Seat<Self>, text: &String) {
        crate::field::send_selection(text.clone(), fd);
    }
}

impl DataDeviceHandler for Subline {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.protocols.data_device
    }
}

impl DndGrabHandler for Subline {}

impl WaylandDndGrabHandler for Subline {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        _icon: Option<WlSurface>,
        _seat: Seat<Self>,
        _serial: Serial,
        _type: GrabType,
    ) {
        source.cancel();
    }
}
