//! Which windows are told `suspended` (xdg_toplevel, from version 6 of xdg_wm_base): those
//! nothing shows, so that an app may stop drawing and knows it is not looked at. Asked before
//! each frame and once a turn of the event loop, from what is known by then: a window coming into
//! sight hears of it before the first frame it is in, and one whose state did not change hears
//! nothing.

use smithay::{
    backend::renderer::utils::RendererSurfaceStateUserData,
    desktop::Window,
    output::Output,
    reexports::{wayland_protocols::xdg::shell::server::xdg_toplevel, wayland_server::Resource},
    utils::{Logical, Point, Rectangle, Size},
    wayland::{
        compositor::{TraversalAction, with_surface_tree_downward},
        shell::xdg::ToplevelState,
    },
};

use crate::state::{Subline, parent_of};

/// The version of xdg_toplevel the state came with.
const SINCE: u32 = 6;

/// Sets or takes back the state in what `window` is told next.
pub fn set_suspended(window: &Window, state: &mut ToplevelState, on: bool) {
    // A configure would go out for a state its version does not know.
    let known = window.toplevel().unwrap().xdg_toplevel().version() >= SINCE;
    if on && known {
        state.states.set(xdg_toplevel::State::Suspended);
    } else {
        state.states.unset(xdg_toplevel::State::Suspended);
    }
}

impl Subline {
    /// Every window whose sight changed since it last heard is told so.
    pub fn suspended_follow(&mut self) {
        let windows = self
            .all_windows()
            .chain(&self.dialogs)
            .chain(self.pip.windows())
            .chain(self.drawers.windows());
        let mut told = false;
        for window in windows {
            let toplevel = window.toplevel().unwrap();
            if !toplevel.is_initial_configure_sent() {
                continue;
            }
            let on = self.suspended(window);
            let changed = toplevel.with_pending_state(|state| {
                let was = state.states.contains(xdg_toplevel::State::Suspended);
                set_suspended(window, state, on);
                was != state.states.contains(xdg_toplevel::State::Suspended)
            });
            if changed {
                tracing::debug!(
                    window = crate::state::window_id(window),
                    on,
                    "window suspended"
                );
                toplevel.send_pending_configure();
                told = true;
            }
        }
        if told {
            self.flush_clients();
        }
    }

    /// Whether nothing shows `window`.
    pub fn suspended(&self, window: &Window) -> bool {
        self.suspended_placed(window) || (self.may_suspend(window) && self.out_of_sight(window))
    }

    /// Whether nothing shows `window`, laid out on a display's grid.
    pub fn suspended_placed(&self, window: &Window) -> bool {
        self.may_suspend(window) && (self.screens_hidden() || self.behind_fullscreen(window))
    }

    /// One that has drawn nothing yet has to, to be laid out; one that is captured is looked at.
    fn may_suspend(&self, window: &Window) -> bool {
        !window.geometry().is_empty() && !self.window_captured(window)
    }

    /// No display shows any window: the lock is on every one of them, or they are off or gone.
    fn screens_hidden(&self) -> bool {
        self.power.display_off
            || self.displays.list.is_empty()
            || (self.lock.locked() && !self.lock_pending())
    }

    /// Put away, or on a grid no display shows.
    fn out_of_sight(&self, window: &Window) -> bool {
        let in_hand = self.displays.list.iter().any(|d| {
            let tiles = &d.desk.tiles;
            tiles.lifted().and_then(crate::tile::Tile::window) == Some(window)
                || tiles.carried() == Some(window)
                || tiles.stows(window)
        });
        if in_hand {
            return false;
        }
        if self.drawers.has(window) {
            return self.drawer_paused(window);
        }
        if self.pip.has(window) {
            return self.pip_paused(window);
        }
        // The grid a display left is drawn until it has faded out.
        let fading = self.displays.list.iter().any(|d| {
            let fade = d.desk.moves.fade.as_ref();
            fade.is_some_and(|f| f.left.iter().any(|(w, _)| w == window))
        });
        !fading && self.space.element_location(window).is_none()
    }

    /// In the cell of a fullscreen window that covers it whole. Wherever the cells and the camera
    /// go, the two go together; not while home comes over the cells, where the one in front
    /// fades, nor for a dialog, which lies over the fullscreen window when it is not in front.
    fn behind_fullscreen(&self, window: &Window) -> bool {
        if self.fullscreen.is_empty() || parent_of(window).is_some() {
            return false;
        }
        let Some(i) = self
            .grid_of_window(window)
            .and_then(|grid| self.display_of_grid(grid))
        else {
            return false;
        };
        let front = self
            .grids
            .get(self.grid_of_display(i))
            .cells()
            .iter()
            .filter(|cell| cell.windows().iter().any(|t| t.window() == Some(window)))
            .find_map(|cell| cell.active_window().and_then(crate::tile::Tile::window));
        front.is_some_and(|f| f != window && self.fullscreen.contains(f) && self.covers(f, i))
    }

    /// Fullscreen window `window` covers its cell on display `i`, at rest and with nothing of
    /// what is behind it seen through.
    fn covers(&self, window: &Window, i: usize) -> bool {
        let display = &self.displays.list[i];
        let (desk, now) = (&display.desk, self.frame);
        let camera = &desk.scene.camera;
        let still = desk.fullscreen_laid
            && camera.presence(now) > 0.999
            && desk.moves.fade.is_none()
            && self.window_fades.rests(window)
            && desk.tiles.shift(crate::state::window_id(window), now) == Point::default();
        still
            && self
                .space
                .output_geometry(&display.output)
                .is_some_and(|view| opaque_over(window, view.size))
    }

    /// The windows a client copies through a session of its own (a shared window).
    fn windows_captured(&self) -> impl Iterator<Item = Window> {
        self.protocols.image_copy_capture.windows()
    }

    fn window_captured(&self, window: &Window) -> bool {
        self.windows_captured().any(|w| &w == window)
    }

    /// The captured windows laid out nowhere, or put away: they hear of the frames of the main
    /// display, or the copies would show one picture for good.
    pub fn captured_frames(&self, output: &Output) -> Vec<Window> {
        if self.main_output() != Some(output) {
            return Vec::new();
        }
        self.windows_captured()
            .filter(|w| self.pip_paused(w) || self.space.element_location(w).is_none())
            .collect()
    }
}

/// Whether `window` draws all of `size` from its corner with nothing to be seen through.
fn opaque_over(window: &Window, size: Size<i32, Logical>) -> bool {
    let mut opaque: Vec<Rectangle<i32, Logical>> = Vec::new();
    with_surface_tree_downward(
        window.toplevel().unwrap().wl_surface(),
        Point::<i32, Logical>::default() - window.geometry().loc,
        |_, states, at| {
            let Some(drawn) = states.data_map.get::<RendererSurfaceStateUserData>() else {
                return TraversalAction::SkipChildren;
            };
            let drawn = drawn.lock().unwrap();
            let Some(view) = drawn.view() else {
                return TraversalAction::SkipChildren;
            };
            let at = *at + view.offset;
            opaque.extend(
                drawn
                    .opaque_regions()
                    .into_iter()
                    .flatten()
                    .map(|r| Rectangle::new(r.loc + at, r.size)),
            );
            TraversalAction::DoChildren(at)
        },
        |_, _, _| {},
        |_, _, _| true,
    );
    Rectangle::from_size(size).subtract_rects(opaque).is_empty()
}
