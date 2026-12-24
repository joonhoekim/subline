//! Fingers on a drawer: one on its window is the app's; one on its bar is the shell's, and a
//! tap on a button there does what the button says.

use smithay::utils::{Logical, Point};
use subline_gesture::TouchEvent;

use super::{DrawerButton, Part};
use crate::state::Subline;

pub(super) struct Finger {
    pub slot: u32,
    pub drawer: usize,
    /// On the bar or an empty drawer rather than a window.
    shell: bool,
    /// The button it landed on, while it has not left it.
    pub button: Option<DrawerButton>,
}

impl Subline {
    /// A finger landing on a drawer is the drawer's: on its bar (`bar`) or its window. The rest
    /// of that finger follows.
    pub fn drawer_claims(&mut self, event: TouchEvent, bar: bool) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return false;
                };
                let Some((drawer, part)) = self.drawer_at(pos) else {
                    return false;
                };
                let shell =
                    !matches!(part, Part::Body) || self.drawers.slots[drawer].window.is_none();
                if shell != bar {
                    return false;
                }
                let button = match part {
                    Part::Bar(button) => button,
                    Part::Body => None,
                };
                self.drawers.fingers.push(Finger {
                    slot,
                    drawer,
                    shell,
                    button,
                });
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self
                .drawers
                .fingers
                .iter()
                .any(|f| f.slot == slot && f.shell == bar),
            TouchEvent::Frame => false,
            TouchEvent::Cancel => self.drawers.fingers.iter().any(|f| f.shell == bar),
        }
    }

    /// The fingers on a drawer's bar.
    pub fn drawer_bar_touch(&mut self, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, .. } => {
                let Some(f) = self.drawers.fingers.iter().find(|f| f.slot == slot) else {
                    return;
                };
                let (i, on_button) = (f.drawer, f.button.is_some());
                let window = self.drawers.slots[i].window.clone();
                self.drawer_give_keys(window);
                if !on_button && self.drawer_launcher() == Some(i) {
                    self.home_search_in(i);
                }
                self.request_redraw();
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                let on = self.drawer_button_at(pos);
                if let Some(f) = self.drawers.fingers.iter_mut().find(|f| f.slot == slot)
                    && f.button.is_some()
                    && on != Some((f.drawer, f.button.unwrap()))
                {
                    f.button = None;
                    self.request_redraw();
                }
            }
            TouchEvent::Up { slot } => {
                let Some(i) = self.drawers.fingers.iter().position(|f| f.slot == slot) else {
                    return;
                };
                let f = self.drawers.fingers.remove(i);
                if let Some(button) = f.button {
                    self.cue(crate::feedback::Cue::Tap);
                    self.drawer_button(f.drawer, button);
                }
                self.request_redraw();
            }
            TouchEvent::Cancel => {
                self.drawers.fingers.retain(|f| !f.shell);
                self.request_redraw();
            }
            TouchEvent::Frame => {}
        }
    }

    /// The fingers on a drawer's window: the app's.
    pub fn drawer_body_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Up { slot } => self.drawers.fingers.retain(|f| f.slot != slot),
            TouchEvent::Cancel => {
                self.drawers.fingers.retain(|f| f.shell);
                return;
            }
            _ => {}
        }
        self.forward_touch(t_us, event);
    }

    fn drawer_button_at(&self, pos: Point<f64, Logical>) -> Option<(usize, DrawerButton)> {
        match self.drawer_at(pos)? {
            (i, Part::Bar(Some(button))) => Some((i, button)),
            _ => None,
        }
    }

    /// The button of drawer `i` a finger is on.
    pub(super) fn drawer_pressed(&self, i: usize) -> Option<DrawerButton> {
        self.drawers
            .fingers
            .iter()
            .filter(|f| f.drawer == i)
            .find_map(|f| f.button)
    }
}
