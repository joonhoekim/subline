//! xdg-shell: a new toplevel is placed at its first commit (a tile kept for it, a drawer, the grid
//! at hand), a dialog over its parent; popups are kept on their window's display. Fullscreen is asked for here and kept in `fullscreen.rs`;
//! a title or app_id that changes, a move or a resize, may be picture in picture's (`pip/`).

use smithay::{
    desktop::{PopupKind, Window, find_popup_root_surface, get_popup_toplevel_coords},
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::{wl_output, wl_seat},
    },
    utils::Serial,
    wayland::{
        compositor::add_destruction_hook,
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
        },
    },
};

use subline_ipc::Event;

use crate::state::{Subline, window_id};

impl XdgShellHandler for Subline {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.protocols.xdg_shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = Window::new_wayland_window(surface);
        // Before the renderer's own hook, which lets go of the surface's picture.
        add_destruction_hook::<Self, _>(window.toplevel().unwrap().wl_surface(), |sub, surface| {
            sub.window_surface_gone(surface)
        });
        let pid = self.window_pid(&window);
        self.unplaced.push((window, pid));
    }

    fn parent_changed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.dialog_parent_changed(&window);
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if let Some(i) = self
            .unplaced
            .iter()
            .position(|(w, _)| w.toplevel().unwrap().wl_surface() == surface.wl_surface())
        {
            self.unplaced.remove(i);
            return;
        }
        if self.pip_gone(surface.wl_surface()) || self.drawer_gone(surface.wl_surface()) {
            return;
        }
        if let Some(i) = self
            .dialogs
            .iter()
            .position(|d| d.toplevel().unwrap().wl_surface() == surface.wl_surface())
        {
            let ghost = self.window_ghost(&self.dialogs[i].clone());
            self.dialogs.remove(i);
            self.relayout();
            if let Some(ghost) = ghost {
                self.window_ghost_placed(ghost);
            }
            return;
        }
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.emit(Event::WindowClosed {
                id: window_id(&window),
            });
            self.launch_window_gone(window_id(&window));
            self.attention_drop(&window);
            let ghost = self.window_ghost(&window);
            self.remove_window_anywhere(&window);
            self.shell_changed();
            self.relayout();
            if let Some(ghost) = ghost {
                self.window_ghost_placed(ghost);
            }
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        self.unconstrain_popup(&surface);
        let _ = self.protocols.popups.track_popup(PopupKind::Xdg(surface));
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        output: Option<wl_output::WlOutput>,
    ) {
        match self.window_for_surface(surface.wl_surface()) {
            Some(window) => self.set_fullscreen(
                &window,
                true,
                output.as_ref().and_then(Output::from_resource),
            ),
            None if surface.is_initial_configure_sent() => {
                surface.send_configure();
            }
            None => {}
        }
    }

    /// Tiles are never maximized; the app hears its size again. Not before its first commit,
    /// where GTK asks for a window it last saw maximized: that one is answered by the first
    /// configure, after the session has put the window back where it was.
    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.set_fullscreen(&window, false, None);
        }
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.pip_named(surface.wl_surface());
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.session_retitled(&window);
            self.windows_told(Some(&window));
        }
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.pip_named(surface.wl_surface());
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: wl_seat::WlSeat, serial: Serial) {
        self.pip_move_request(surface.wl_surface(), serial);
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        self.pip_resize_request(surface.wl_surface(), serial, edges);
    }
}

/// Dialogs are already laid out over their parent; a modal one is no different.
impl smithay::wayland::shell::xdg::dialog::XdgDialogHandler for Subline {}

impl Subline {
    /// Where a popup on `output` is kept: the display, down to the keyboard up on it, which is
    /// drawn over the windows.
    pub fn popup_room(
        &self,
        output: &smithay::output::Output,
    ) -> Option<smithay::utils::Rectangle<i32, smithay::utils::Logical>> {
        let mut room = self.space.output_geometry(output)?;
        let here = self
            .osk_shown()
            .is_some_and(|i| &self.displays.list[i].output == output);
        if here
            && self.osk.is_up()
            && let Some(top) = self.osk_top().filter(|top| *top > room.loc.y)
        {
            room.size.h = room.size.h.min(top - room.loc.y);
        }
        Some(room)
    }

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
        let Some(output) = self
            .output_of(&window)
            .or_else(|| self.main_output().cloned())
        else {
            return;
        };
        let Some(mut target) = self.popup_room(&output) else {
            return;
        };
        target.loc -= get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
        target.loc -= window_geo.loc;
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }
}

impl Subline {
    /// A toplevel's first commit, before it is first sized: where it goes. A dialog goes over
    /// its parent, a window a rule picks floats; else a drawer awaiting it takes it, a tile
    /// kept for a window of its app (the last session's, a preset's) takes it, the empty drawer
    /// out takes it, a tile kept for no app in particular takes it (the one whose command it
    /// comes of, else the one waiting longest), a drawer awaiting what was opened into it does,
    /// or the grid at hand does.
    pub fn window_first_commit(&mut self, window: &Window) {
        let Some(i) = self.unplaced.iter().position(|(w, _)| w == window) else {
            return;
        };
        let (window, pid) = self.unplaced.remove(i);
        if window.toplevel().unwrap().parent().is_some() {
            self.window_fades.appear(&window);
            self.dialogs.push(window);
            self.shell_changed();
            self.relayout();
            return;
        }
        if self.pip_rules_check(&window) {
            return;
        }
        let app_id = crate::state::window_app_id(&window);
        if self.drawer_back(&window, app_id.as_deref(), pid, false) {
            return;
        }
        if let Some(app_id) = &app_id {
            let title = crate::state::window_title(&window);
            if let Some(id) = self.coming_awaiting(pid, app_id, title.as_deref())
                && self.coming_fill(id, &window)
            {
                return;
            }
        }
        if let Some(drawer) = self.drawer_waiting() {
            self.drawer_fill(drawer, &window);
            return;
        }
        if let Some(id) = self.coming_for(pid)
            && self.coming_fill(id, &window)
        {
            return;
        }
        if self.drawer_back(&window, app_id.as_deref(), pid, true) {
            return;
        }
        // An empty cell is home as much as having no windows at all is.
        let first = !self.has_windows() || self.layout().active_is_empty();
        self.launch_window_added(window_id(&window), first);
        if !self.launch_has_card(window_id(&window)) {
            self.window_fades.appear(&window);
        }
        let grid = self.grid_at_hand();
        self.tiles_change(grid, |s| {
            s.layout_mut().add_window(window.clone());
            s.relayout();
        });
    }
}
