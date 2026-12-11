//! wl_compositor, wl_shm and buffers: a commit redraws the display its window is on and brings
//! a new window or popup its first configure.

use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    desktop::PopupKind,
    reexports::wayland_server::{
        Client, Resource,
        backend::{ClientData, ClientId, DisconnectReason},
        protocol::{wl_buffer, wl_surface::WlSurface},
    },
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, get_parent,
            is_sync_subsurface,
        },
        shm::{ShmHandler, ShmState},
    },
};

use subline_ipc::Event;

use crate::{
    ipc::ipc_window,
    state::{Subline, window_id},
};

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
    /// Came in through a sandbox's security context: the privileged globals are hidden from it.
    pub restricted: bool,
}

/// Whether `client` may see the privileged globals (capture, clipboard, input injection, other
/// shells' surfaces, display settings).
pub fn unrestricted(client: &Client) -> bool {
    client
        .get_data::<ClientState>()
        .is_none_or(|c| !c.restricted)
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {
        crate::clipboard::CLIENT_GONE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl CompositorHandler for Subline {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.protocols.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn destroyed(&mut self, surface: &WlSurface) {
        if self.power.inhibitors.remove(surface) {
            self.power_look_again();
        }
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        if self.layer_commit(surface) {
            return;
        }
        let root = root_surface(surface);
        if self.dnd_commit(&root) {
            return;
        }
        let found = self.window_for_surface(&root);
        let shown_on = found.as_ref().and_then(|w| self.display_showing(w));
        if self.perf.on
            && let Some(client) = surface.client()
        {
            let (on, now) = (shown_on.as_ref().map(|o| o.name()), self.monotonic());
            self.perf.input.committed(&client.id(), on.clone(), now);
            if found.is_some() {
                self.perf.content.committed(root.id(), on, now);
            }
        }
        match shown_on {
            Some(output) => {
                if found.is_some() {
                    self.frame_answered(&output);
                }
                self.queue_redraw(&output)
            }
            None => self.request_redraw(),
        }
        let mut window = None;
        if !is_sync_subsurface(surface)
            && let Some(w) = found
        {
            w.on_commit();
            crate::protocols::fractional_scale::mark_if_draws_small(&w);
            self.pip_commit(&w);
            if self.dialogs.contains(&w) && crate::state::dialog_resized(&w) {
                self.relayout();
            } else if crate::state::min_size_changed(&w)
                && !self.pip.has(&w)
                && w.toplevel().is_some_and(|t| t.is_initial_configure_sent())
            {
                self.relayout_soon();
            }
            // Focus came with the window when it was added; a later window may have taken it
            // since, which this does not undo.
            if !w.geometry().is_empty() {
                self.launch_window_drew(window_id(&w));
                if self.window_fades.waits(&w) {
                    let shows = self.drawn_grid(&w).is_some();
                    self.window_fades.drew(
                        &w,
                        shows,
                        std::time::Instant::now(),
                        self.recognizer.config.spring_omega,
                    );
                }
            }
            window = (root == *surface).then_some(w);
        }

        if let Some(window) = window {
            let toplevel = window.toplevel().unwrap();
            if !toplevel.is_initial_configure_sent() {
                self.window_first_commit(&window);
                toplevel.send_configure();
                self.emit(Event::WindowOpened {
                    window: ipc_window(&window),
                    place: self.window_place(&window),
                });
            }
        }

        self.protocols.popups.commit(surface);
        self.input_popup_commit(&root);
        if let Some(PopupKind::Xdg(popup)) = self.protocols.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
        {
            self.popup_scale(popup.wl_surface());
            popup.send_configure().expect("initial popup configure");
        }
    }
}

/// The surface at the top of `surface`'s subsurface tree.
pub fn root_surface(surface: &WlSurface) -> WlSurface {
    let mut root = surface.clone();
    while let Some(parent) = get_parent(&root) {
        root = parent;
    }
    root
}

impl BufferHandler for Subline {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl ShmHandler for Subline {
    fn shm_state(&self) -> &ShmState {
        &self.protocols.shm
    }
}
