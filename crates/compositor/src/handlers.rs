use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    desktop::{PopupKind, Window, find_popup_root_surface, get_popup_toplevel_coords},
    input::{
        Seat, SeatHandler, SeatState,
        dnd::{DndGrabHandler, GrabType, Source},
        pointer::CursorImageStatus,
    },
    reexports::wayland_server::{
        Client, Resource,
        protocol::{wl_buffer, wl_seat, wl_surface::WlSurface},
    },
    utils::Serial,
    wayland::{
        buffer::BufferHandler,
        compositor::{CompositorClientState, CompositorHandler, CompositorState, get_parent, is_sync_subsurface},
        output::OutputHandler,
        pointer_constraints::PointerConstraintsHandler,
        selection::{
            SelectionHandler,
            data_device::{DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler, set_data_device_focus},
        },
        shell::xdg::{PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState},
        shm::{ShmHandler, ShmState},
    },
};

use subline_ipc::Event;

use crate::{
    ipc::ipc_window,
    ribbon::ColumnWidth,
    state::{ClientState, Subline, window_id},
};

impl SeatHandler for Subline {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor.status = image;
        self.request_redraw();
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let dh = &self.display_handle;
        let client = focused.and_then(|s| dh.get_client(s.id()).ok());
        set_data_device_focus(dh, seat, client);
        self.text_input_focus(focused.cloned());
    }
}

impl PointerConstraintsHandler for Subline {}

impl SelectionHandler for Subline {
    type SelectionUserData = String;

    fn send_selection(&mut self, _ty: smithay::wayland::selection::SelectionTarget, _mime_type: String, fd: std::os::fd::OwnedFd, _seat: Seat<Self>, text: &String) {
        crate::field::send_selection(text.clone(), fd);
    }
}

impl DataDeviceHandler for Subline {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device_state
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

impl OutputHandler for Subline {}

impl CompositorHandler for Subline {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        let found = self.window_for_surface(&root);
        match found.as_ref().and_then(|w| self.display_showing(w)) {
            Some(output) => self.queue_redraw(&output),
            None => self.request_redraw(),
        }
        let mut window = None;
        if !is_sync_subsurface(surface)
            && let Some(w) = found
        {
            w.on_commit();
            // Focus came with the window when it was added; a later window may have taken it
            // since, which this does not undo.
            if !w.geometry().is_empty() {
                self.launch_window_drew(window_id(&w));
            }
            window = (root == *surface).then_some(w);
        }

        if let Some(window) = window {
            let toplevel = window.toplevel().unwrap();
            if !toplevel.is_initial_configure_sent() {
                if toplevel.parent().is_some() && !self.dialogs.contains(&window) {
                    self.dialog_parent_changed(&window);
                }
                self.session_window_ready(&window);
                toplevel.send_configure();
                self.emit(Event::WindowOpened { window: ipc_window(&window) });
            }
        }

        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
        {
            popup.send_configure().expect("initial popup configure");
        }
    }
}

impl BufferHandler for Subline {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl smithay::wayland::dmabuf::DmabufHandler for Subline {
    fn dmabuf_state(&mut self) -> &mut smithay::wayland::dmabuf::DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(
        &mut self,
        _global: &smithay::wayland::dmabuf::DmabufGlobal,
        dmabuf: smithay::backend::allocator::dmabuf::Dmabuf,
        notifier: smithay::wayland::dmabuf::ImportNotifier,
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

impl ShmHandler for Subline {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl XdgShellHandler for Subline {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        // An empty kept workspace is home as much as having no windows at all is.
        let first = !self.has_windows() || (self.layout().kept() && self.layout().active_is_empty());
        let window = Window::new_wayland_window(surface);
        self.launch_window_added(window_id(&window), first);
        self.layout_mut().add_window(window.clone(), ColumnWidth::Full);
        if let Some(landing) = self.tiles_take_pending() {
            self.layout_mut().drop_window(&window, &landing);
        }
        self.relayout();
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.dialog_parent_changed(&window);
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if let Some(i) = self.dialogs.iter().position(|d| d.toplevel().unwrap().wl_surface() == surface.wl_surface()) {
            self.dialogs.remove(i);
            self.relayout();
            return;
        }
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.emit(Event::WindowClosed { id: window_id(&window) });
            self.launch_window_gone(window_id(&window));
            self.remove_window_anywhere(&window);
            self.shell_changed();
            self.relayout();
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.unconstrain_popup(&surface);
        let _ = self.popups.track_popup(PopupKind::Xdg(surface));
    }

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}
}

impl Subline {
    fn unconstrain_popup(&self, popup: &PopupSurface) {
        let Ok(root) = find_popup_root_surface(&PopupKind::Xdg(popup.clone())) else {
            return;
        };
        let Some(window) = self.window_for_surface(&root) else {
            return;
        };
        let Some(window_geo) = self.space.element_geometry(&window) else {
            return;
        };
        let Some(output) = self.output_of(&window).or_else(|| self.primary_output().cloned()) else {
            return;
        };
        let Some(mut target) = self.space.output_geometry(&output) else { return };
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        target.loc -= window_geo.loc;
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}

impl smithay::wayland::xdg_activation::XdgActivationHandler for Subline {
    fn activation_state(&mut self) -> &mut smithay::wayland::xdg_activation::XdgActivationState {
        &mut self.activation_state
    }

    /// An app asks for one of its windows to come forward (a link opened elsewhere, a
    /// notification's action): it does, from a token at most ten seconds old.
    fn request_activation(
        &mut self,
        _token: smithay::wayland::xdg_activation::XdgActivationToken,
        data: smithay::wayland::xdg_activation::XdgActivationTokenData,
        surface: WlSurface,
    ) {
        if data.timestamp.elapsed() > std::time::Duration::from_secs(10) {
            return;
        }
        let Some(window) = self.window_for_surface(&surface) else { return };
        let target = match crate::state::parent_of(&window).and_then(|p| self.window_for_surface(&p)) {
            Some(parent) => parent,
            None => window,
        };
        self.go_to_window(&target);
    }
}

impl smithay::wayland::fractional_scale::FractionalScaleHandler for Subline {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let Some(scale) = self.current_output().or(self.primary_output()).map(|o| o.current_scale().fractional_scale()) else { return };
        smithay::wayland::compositor::with_states(&surface, |states| {
            smithay::wayland::fractional_scale::with_fractional_scale(states, |f| f.set_preferred_scale(scale));
        });
    }
}

smithay::delegate_dispatch2!(Subline);
