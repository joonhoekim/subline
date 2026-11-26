//! The windows for task bars and docks: ext-foreign-toplevel-list-v1 (Smithay's, whose handles
//! also name windows for ext-image-copy-capture) and wlr-foreign-toplevel-management-unstable-v1
//! (DankMaterialShell, Waybar). A window is activated (shown and focused), closed, or made
//! fullscreen and back; minimizing and maximizing are not asked of a tiling shell and are let go.
//! Activated is the window with the keyboard. Shaped after niri's.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::{
        wayland_protocols_wlr::foreign_toplevel::v1::server::{
            zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
            zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
        },
        wayland_server::{
            Client, DataInit, DisplayHandle, New, Resource,
            backend::ClientId,
            protocol::{wl_output::WlOutput, wl_surface::WlSurface},
        },
    },
    wayland::{
        Dispatch2, GlobalDispatch2,
        compositor::with_states,
        foreign_toplevel_list::{
            ForeignToplevelHandle, ForeignToplevelListHandler, ForeignToplevelListState,
        },
        shell::xdg::XdgToplevelSurfaceData,
    },
};

use crate::state::Subline;

pub const WLR_VERSION: u32 = 3;

pub struct ForeignToplevels {
    pub list: ForeignToplevelListState,
    managers: Vec<ZwlrForeignToplevelManagerV1>,
    toplevels: Vec<Toplevel>,
    /// When task bars were last brought up to date.
    refreshed: Option<std::time::Instant>,
    /// A round skipped: a timer brings them up to date after all.
    behind: bool,
}

/// A window as task bars were last told of it.
struct Toplevel {
    window: Window,
    title: String,
    app_id: String,
    activated: bool,
    fullscreen: bool,
    output: Option<Output>,
    ext: ForeignToplevelHandle,
    /// Each wlr manager's handle and the outputs it was told the window is on.
    wlr: Vec<(ZwlrForeignToplevelHandleV1, Vec<WlOutput>)>,
}

pub struct WlrGlobal;
pub struct WlrManagerData;
/// The window a wlr handle stands for.
pub struct WlrHandleData(WlSurface);

impl ForeignToplevels {
    pub fn new(dh: &DisplayHandle) -> Self {
        dh.create_global::<Subline, ZwlrForeignToplevelManagerV1, _>(WLR_VERSION, WlrGlobal);
        Self {
            list: ForeignToplevelListState::new_with_filter::<Subline>(dh, super::unrestricted),
            managers: Vec::new(),
            toplevels: Vec::new(),
            refreshed: None,
            behind: false,
        }
    }
}

impl ForeignToplevelListHandler for Subline {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.protocols.foreign_toplevels.list
    }
}

fn title_and_app_id(window: &Window) -> (String, String) {
    let Some(toplevel) = window.toplevel() else {
        return Default::default();
    };
    with_states(toplevel.wl_surface(), |states| {
        let data = states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .map(|d| d.lock().unwrap());
        data.map(|d| {
            (
                d.title.clone().unwrap_or_default(),
                d.app_id.clone().unwrap_or_default(),
            )
        })
        .unwrap_or_default()
    })
}

fn wlr_states(activated: bool, fullscreen: bool) -> Vec<u8> {
    use zwlr_foreign_toplevel_handle_v1::State;
    let states = [
        (activated, State::Activated),
        (fullscreen, State::Fullscreen),
    ];
    states
        .iter()
        .filter(|(on, _)| *on)
        .flat_map(|(_, s)| (*s as u32).to_ne_bytes())
        .collect()
}

/// Tells `handle` which of its client's outputs the window is on, if that changed.
fn send_outputs(
    handle: &ZwlrForeignToplevelHandleV1,
    told: &mut Vec<WlOutput>,
    output: Option<&Output>,
) -> bool {
    let Some(client) = handle.client() else {
        return false;
    };
    let now: Vec<WlOutput> = output
        .map(|o| o.client_outputs(&client).collect())
        .unwrap_or_default();
    told.retain(|o| o.is_alive());
    if *told == now {
        return false;
    }
    for o in told.iter().filter(|o| !now.contains(o)) {
        handle.output_leave(o);
    }
    for o in now.iter().filter(|o| !told.contains(o)) {
        handle.output_enter(o);
    }
    *told = now;
    true
}

impl Toplevel {
    fn add_wlr(&mut self, dh: &DisplayHandle, manager: &ZwlrForeignToplevelManagerV1) {
        let Some(client) = manager.client() else {
            return;
        };
        let surface = self.window.toplevel().unwrap().wl_surface().clone();
        let Ok(handle) = client.create_resource::<ZwlrForeignToplevelHandleV1, _, Subline>(
            dh,
            manager.version(),
            WlrHandleData(surface),
        ) else {
            return;
        };
        manager.toplevel(&handle);
        handle.title(self.title.clone());
        handle.app_id(self.app_id.clone());
        handle.state(wlr_states(self.activated, self.fullscreen));
        let mut told = Vec::new();
        send_outputs(&handle, &mut told, self.output.as_ref());
        handle.done();
        self.wlr.push((handle, told));
    }
}

/// Between frames, task bars are brought up to date no more often than this.
const REFRESH: std::time::Duration = std::time::Duration::from_millis(250);

impl Subline {
    /// The event loop calls it each time round: up to date with a frame drawn this round (what a
    /// task bar shows changing asks for one), else now and then. Each round would walk every
    /// window at input rate.
    pub fn foreign_toplevels_tick(&mut self) {
        let now = std::time::Instant::now();
        let ft = &mut self.protocols.foreign_toplevels;
        if self.frames.ticked()
            || ft
                .refreshed
                .is_none_or(|at| now.duration_since(at) >= REFRESH)
        {
            ft.refreshed = Some(now);
            self.foreign_toplevels_refresh();
        } else if !std::mem::replace(&mut ft.behind, true) {
            // What changed this round may be the last thing to happen for a while.
            let timer = smithay::reexports::calloop::timer::Timer::from_duration(REFRESH);
            let _ = self.loop_handle.insert_source(timer, |_, _, state| {
                let ft = &mut state.protocols.foreign_toplevels;
                ft.behind = false;
                ft.refreshed = Some(std::time::Instant::now());
                state.foreign_toplevels_refresh();
                smithay::reexports::calloop::timer::TimeoutAction::Drop
            });
        }
    }

    /// Brings task bars up to date with the windows.
    pub fn foreign_toplevels_refresh(&mut self) {
        let focus = self.seat.get_keyboard().and_then(|k| k.current_focus());
        let windows: Vec<Window> = self
            .all_windows()
            .chain(self.dialogs.iter())
            .chain(self.pip.windows())
            .chain(self.drawers.windows())
            .filter(|w| w.toplevel().is_some())
            .cloned()
            .collect();
        let dh = self.display_handle.clone();

        let ft = &mut self.protocols.foreign_toplevels;
        let mut gone = Vec::new();
        ft.toplevels.retain(|t| {
            let keep = windows.contains(&t.window);
            if !keep {
                gone.push(t.ext.clone());
                for (handle, _) in &t.wlr {
                    handle.closed();
                }
            }
            keep
        });
        let closed = !gone.is_empty();
        for handle in gone {
            ft.list.remove_toplevel(&handle);
        }
        if closed {
            self.captures_drop_gone();
        }
        let mut sent = closed;

        // The window losing the keyboard is told before the one gaining it.
        let mut order: Vec<&Window> = windows.iter().collect();
        order.sort_by_key(|w| focus.as_ref() == w.toplevel().map(|t| t.wl_surface()));
        for window in order {
            let (title, app_id) = title_and_app_id(window);
            let activated = focus.as_ref() == window.toplevel().map(|t| t.wl_surface());
            let fullscreen = self.is_fullscreen(window);
            let output = self.output_of(window);
            let ft = &mut self.protocols.foreign_toplevels;
            let Some(t) = ft.toplevels.iter_mut().find(|t| &t.window == window) else {
                let ext = ft
                    .list
                    .new_toplevel::<Subline>(title.clone(), app_id.clone());
                ext.user_data().insert_if_missing(|| window.clone());
                let mut t = Toplevel {
                    window: window.clone(),
                    title,
                    app_id,
                    activated,
                    fullscreen,
                    output,
                    ext,
                    wlr: Vec::new(),
                };
                for manager in &ft.managers {
                    t.add_wlr(&dh, manager);
                }
                ft.toplevels.push(t);
                sent = true;
                continue;
            };
            let title_changed = t.title != title;
            let app_id_changed = t.app_id != app_id;
            let activated_changed = t.activated != activated || t.fullscreen != fullscreen;
            if title_changed {
                t.ext.send_title(&title);
            }
            if app_id_changed {
                t.ext.send_app_id(&app_id);
            }
            if title_changed || app_id_changed {
                t.ext.send_done();
            }
            for (handle, told) in &mut t.wlr {
                let mut changed = send_outputs(handle, told, output.as_ref());
                if title_changed {
                    handle.title(title.clone());
                }
                if app_id_changed {
                    handle.app_id(app_id.clone());
                }
                if activated_changed {
                    handle.state(wlr_states(activated, fullscreen));
                }
                changed |= title_changed || app_id_changed || activated_changed;
                if changed {
                    handle.done();
                    sent = true;
                }
            }
            sent |= title_changed || app_id_changed;
            (t.title, t.app_id, t.activated, t.fullscreen, t.output) =
                (title, app_id, activated, fullscreen, output);
        }
        // The loop runs this after dispatching; what changed goes out without waiting for a frame.
        if sent {
            self.flush_clients();
        }
    }

    /// Each window task bars know of, with its ext-foreign-toplevel-list identifier.
    pub fn foreign_toplevel_ids(&self) -> Vec<(Window, String)> {
        self.protocols
            .foreign_toplevels
            .toplevels
            .iter()
            .map(|t| (t.window.clone(), t.ext.identifier()))
            .collect()
    }

    /// The window a foreign-toplevel-list handle stands for.
    pub fn foreign_toplevel_window(handle: &ForeignToplevelHandle) -> Option<Window> {
        handle.user_data().get::<Window>().cloned()
    }
}

impl GlobalDispatch2<ZwlrForeignToplevelManagerV1, Subline> for WlrGlobal {
    fn bind(
        &self,
        state: &mut Subline,
        dh: &DisplayHandle,
        _: &Client,
        manager: New<ZwlrForeignToplevelManagerV1>,
        data_init: &mut DataInit<'_, Subline>,
    ) {
        let manager = data_init.init(manager, WlrManagerData);
        let ft = &mut state.protocols.foreign_toplevels;
        for t in &mut ft.toplevels {
            t.add_wlr(dh, &manager);
        }
        ft.managers.push(manager);
    }

    fn can_view(&self, client: &Client) -> bool {
        super::unrestricted(client)
    }
}

impl Dispatch2<ZwlrForeignToplevelManagerV1, Subline> for WlrManagerData {
    fn request(
        &self,
        state: &mut Subline,
        _: &Client,
        manager: &ZwlrForeignToplevelManagerV1,
        request: zwlr_foreign_toplevel_manager_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Subline>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Request::Stop = request {
            manager.finished();
            state
                .protocols
                .foreign_toplevels
                .managers
                .retain(|m| m != manager);
        }
    }

    fn destroyed(&self, state: &mut Subline, _: ClientId, manager: &ZwlrForeignToplevelManagerV1) {
        state
            .protocols
            .foreign_toplevels
            .managers
            .retain(|m| m != manager);
    }
}

impl Dispatch2<ZwlrForeignToplevelHandleV1, Subline> for WlrHandleData {
    fn request(
        &self,
        state: &mut Subline,
        _: &Client,
        _: &ZwlrForeignToplevelHandleV1,
        request: zwlr_foreign_toplevel_handle_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Subline>,
    ) {
        let Some(window) = state.window_for_surface(&self.0) else {
            return;
        };
        match request {
            zwlr_foreign_toplevel_handle_v1::Request::Activate { .. } => {
                let target = crate::state::parent_of(&window)
                    .and_then(|p| state.window_for_surface(&p))
                    .unwrap_or(window);
                state.go_to_window(&target);
            }
            zwlr_foreign_toplevel_handle_v1::Request::Close => {
                window.toplevel().unwrap().send_close()
            }
            zwlr_foreign_toplevel_handle_v1::Request::SetFullscreen { output } => state
                .set_fullscreen(
                    &window,
                    true,
                    output.as_ref().and_then(Output::from_resource),
                ),
            zwlr_foreign_toplevel_handle_v1::Request::UnsetFullscreen => {
                state.set_fullscreen(&window, false, None)
            }
            _ => {}
        }
    }

    fn destroyed(&self, state: &mut Subline, _: ClientId, handle: &ZwlrForeignToplevelHandleV1) {
        for t in &mut state.protocols.foreign_toplevels.toplevels {
            t.wlr.retain(|(h, _)| h != handle);
        }
    }
}
