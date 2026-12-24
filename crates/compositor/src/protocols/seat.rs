//! The seat, selections and drag and drop (`dnd.rs`): keyboard focus carries the data device,
//! the primary selection and text input along.

use smithay::{
    input::{
        Seat, SeatHandler, SeatState,
        dnd::{DndGrabHandler, DndTarget, GrabType, Source},
        pointer::CursorImageStatus,
    },
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::{Logical, Point, Serial},
    wayland::{
        pointer_constraints::PointerConstraintsHandler,
        selection::{
            SelectionHandler,
            data_device::{
                DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler, set_data_device_focus,
            },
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

    /// Called with the keyboard locked: nothing here may send a key (`keyboard_focus_update`).
    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let dh = &self.display_handle;
        let client = focused.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client.clone());
        set_primary_focus(dh, seat, client);
    }
}

impl PointerConstraintsHandler for Subline {
    fn new_constraint(
        &mut self,
        _surface: &WlSurface,
        _pointer: &smithay::input::pointer::PointerHandle<Self>,
    ) {
        self.pointer_constraint_activate();
    }
}

impl SelectionHandler for Subline {
    type SelectionUserData = crate::field::ShellSelection;

    fn new_selection(
        &mut self,
        ty: smithay::wayland::selection::SelectionTarget,
        source: Option<smithay::wayland::selection::SelectionSource>,
        _seat: Seat<Self>,
    ) {
        self.clipboard_new_selection(ty, source);
    }

    fn send_selection(
        &mut self,
        _ty: smithay::wayland::selection::SelectionTarget,
        _mime_type: String,
        fd: std::os::fd::OwnedFd,
        _seat: Seat<Self>,
        held: &crate::field::ShellSelection,
    ) {
        crate::field::send_selection(held.clone(), fd);
    }
}

impl DataDeviceHandler for Subline {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.protocols.data_device
    }
}

/// Called while Smithay holds the pointer or touch.
impl DndGrabHandler for Subline {
    fn dropped(
        &mut self,
        target: Option<DndTarget<'_, Self>>,
        validated: bool,
        _seat: Seat<Self>,
        _location: Point<f64, Logical>,
    ) {
        tracing::debug!(target = target.is_some(), validated, "drag dropped");
        self.dnd_ended();
    }

    fn cancelled(&mut self, _seat: Seat<Self>, _location: Point<f64, Logical>) {
        self.dnd_ended();
    }
}

impl WaylandDndGrabHandler for Subline {
    fn dnd_requested<S: Source>(
        &mut self,
        source: S,
        icon: Option<WlSurface>,
        seat: Seat<Self>,
        serial: Serial,
        by: GrabType,
    ) {
        self.dnd_start(source, icon, seat, serial, by);
    }
}
