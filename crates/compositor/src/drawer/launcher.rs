//! An empty drawer with nothing of its own to open shows home: its search and the apps, opened
//! into the drawer. What home does there is home's (`home/at.rs`); here is which drawer it is
//! and what becomes of the drawer.

use std::time::Instant;

use smithay::{
    desktop::Window,
    utils::{Logical, Point, Rectangle},
};
use subline_config::bind::Opens;
use subline_gesture::TouchEvent;
use subline_ipc::View;

use super::{ASKED_WAIT, Part};
use crate::state::Subline;

impl Subline {
    /// Empty drawer `i` waits for the window of something opened into it.
    pub(super) fn drawer_pending(&self, i: usize, now: Instant) -> bool {
        self.drawers.slots[i].asked.is_some_and(|until| now < until)
            || self
                .drawers
                .awaited
                .iter()
                .any(|a| a.drawer == i && a.until > now)
    }

    /// Drawer `i` is out and has nothing in it nor coming.
    pub fn drawer_launches(&self, i: usize) -> bool {
        self.drawers.slots.get(i).is_some_and(|slot| {
            slot.window.is_none()
                && slot.shown.is_open()
                && slot
                    .output
                    .as_ref()
                    .is_some_and(|output| self.drawer_live(output))
                && !self.drawer_pending(i, Instant::now())
        })
    }

    /// The app of the window in zone `zone`'s drawer.
    pub fn drawer_app_at(&self, zone: subline_gesture::EdgeZone) -> Option<String> {
        let slots = &self.drawers.slots;
        let slot = slots.iter().find(|s| s.key == super::Key::Zone(zone))?;
        crate::state::window_app_id(slot.window.as_ref()?)
    }

    /// The drawer that shows home, out on the display at hand.
    pub fn drawer_launcher(&self) -> Option<usize> {
        let here = self.current_output()?;
        (0..self.drawers.slots.len()).find(|&i| {
            self.drawers.slots[i].output.as_ref() == Some(here) && self.drawer_launches(i)
        })
    }

    /// The drawer that shows home at `pos`.
    pub fn drawer_launcher_at(&self, pos: Point<f64, Logical>) -> Option<usize> {
        let i = self.drawer_launcher()?;
        (self.drawer_at(pos) == Some((i, Part::Body))).then_some(i)
    }

    /// Where home lies in drawer `i` at rest: as large as the drawer is now, for the drawer to
    /// come and go without home being drawn anew.
    pub fn drawer_home_rect(&self, i: usize) -> Option<Rectangle<i32, Logical>> {
        let output = self.drawers.slots.get(i)?.output.as_ref()?;
        let view = self.space.output_geometry(output)?;
        let bar = self.drawer_bounds(output)?.bar as i32;
        let (_, body) = self.drawer_drawn_in_space(i, self.frame)?;
        let rest = self.drawer_rest(i)?;
        let loc = view.loc + rest.loc + Point::from((0, bar));
        Some(Rectangle::new(loc, body.size))
    }

    /// Something was opened for drawer `i`, whose window it waits for.
    pub fn drawer_asked(&mut self, i: usize) {
        let until = Instant::now() + ASKED_WAIT;
        self.drawers.slots[i].asked = Some(until);
        self.wake_at(until);
    }

    /// What was opened for drawer `i` brings it no window: it waits no longer and shows home.
    pub fn drawer_unasked(&mut self, i: usize) {
        if let Some(until) = &mut self.drawers.slots[i].asked {
            *until = Instant::now().min(*until);
        }
        self.request_redraw();
    }

    /// `window`, already there, came forward for what was opened for drawer `i`: one that opens
    /// nothing of its own takes it, as it takes a new one. Whether it did.
    pub fn drawer_raised(&mut self, i: usize, window: &Window) -> bool {
        self.drawer_unasked(i);
        let takes = self.drawer_launcher() == Some(i)
            && self.drawer_opens(i) == Opens::Nothing
            && self.grid_of_window(window).is_some();
        if takes {
            self.drawer_pick_window(i, window);
        }
        takes
    }

    /// `window`, picked in empty drawer `i`, goes into it.
    pub fn drawer_pick_window(&mut self, i: usize, window: &Window) {
        self.home_to(None);
        if self.grid_of_window(window).is_some() {
            self.drawer_put_window(i, window);
        } else {
            self.go_to_window(window);
        }
    }

    /// Drawer `i`, just out: when it shows home it has the search, and home called over the
    /// windows gives way to it.
    pub(super) fn drawer_home_out(&mut self, i: usize) {
        if self.drawer_launcher() != Some(i) {
            return;
        }
        if self.desk().shell.view == View::Home && !self.layout().active_is_empty() {
            self.set_view(View::Cell);
            self.relayout();
        }
        self.home_search_in(i);
    }

    /// A finger landing on a drawer's home, or anywhere while an app's menu is open there.
    pub fn drawer_home_claims(&self, event: TouchEvent) -> bool {
        let TouchEvent::Down { x, y, .. } = event else {
            return false;
        };
        self.denormalized(x, y)
            .is_some_and(|pos| self.drawer_home_covers(pos))
    }

    pub fn drawer_home_covers(&self, pos: Point<f64, Logical>) -> bool {
        self.home_menu_is_open() && self.home.drawer().is_some()
            || self.drawer_launcher_at(pos).is_some()
    }

    /// The drawer's home at `pos` has the search's place from now on, the search open or not.
    pub fn drawer_home_enter(&mut self, pos: Point<f64, Logical>) {
        if let Some(i) = self.drawer_launcher_at(pos) {
            self.home_to(Some(i));
        }
    }
}
