//! Fingers on home: on an app (held, it opens the app's menu; held and moved, it goes to the
//! dock), on the open menu, panning the apps or raising home off an empty cell. Home takes them
//! while it is the view; what a tap opens is in `mod.rs`.

use std::time::Instant;

use smithay::utils::{Logical, Point, Rectangle};
use subline_gesture::{Axis, TouchEvent};
use subline_ipc::View;

use super::HomeChoice;
use crate::{
    state::Subline,
    theme::LONG_PRESS,
    touch::{LongPress, TouchTrack},
};

#[derive(Debug, Clone)]
pub struct HomeTouch {
    track: TouchTrack,
    target: Target,
    pan: Option<HomePan>,
    /// Held on an app, it opens the app's menu.
    press: Option<LongPress>,
}

#[derive(Debug, Clone, Copy)]
enum Target {
    Empty,
    /// An app by its icon; `held` once its menu opened.
    App {
        app: usize,
        icon: Rectangle<i32, Logical>,
        held: bool,
    },
    /// On the open menu, the choice under the finger if any; `None` outside it, which only
    /// closes it.
    Menu(Option<Option<HomeChoice>>),
}

/// A finger panning home: up or down over an empty cell it raises or lowers home over the
/// cell's content, from where the raise stood; otherwise up and down scroll the apps from where
/// they stood, and sideways holds them.
#[derive(Debug, Clone, Copy)]
enum HomePan {
    Raise(f64),
    Scroll { from: f64, vertical: bool },
}

impl Subline {
    /// Home's while it is the view, and the finger it has after.
    pub fn home_claims(&self, event: TouchEvent) -> bool {
        let mine = |slot: u32| {
            self.home
                .touch
                .as_ref()
                .is_some_and(|t| t.track.slot == slot)
        };
        match event {
            TouchEvent::Down { .. } | TouchEvent::Frame => self.desk().shell.view == View::Home,
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                self.desk().shell.view == View::Home || mine(slot)
            }
            TouchEvent::Cancel => self.desk().shell.view == View::Home || self.home.touch.is_some(),
        }
    }

    /// A finger is on home.
    pub fn home_touched(&self) -> bool {
        self.home.touch.is_some()
    }

    pub fn home_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, x, y } if self.home.touch.is_none() => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                self.home_touch_down(slot, pos);
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                let Some(mut touch) = self.home.touch.take().filter(|t| t.track.slot == slot)
                else {
                    return;
                };
                if self.home_touch_moved(&mut touch, pos, t_us) {
                    self.home.touch = Some(touch);
                }
            }
            TouchEvent::Up { slot } => {
                let Some(touch) = self.home.touch.take().filter(|t| t.track.slot == slot) else {
                    return;
                };
                self.home_touch_up(touch);
            }
            TouchEvent::Cancel => {
                if let Some(HomeTouch { pan: Some(pan), .. }) = self.home.touch.take() {
                    self.home_pan_end(pan, 0.0);
                }
            }
            _ => {}
        }
    }

    fn home_touch_down(&mut self, slot: u32, pos: Point<f64, Logical>) {
        let target = self.home_target(pos);
        let press = matches!(target, Target::App { .. }).then(|| {
            LongPress::arm(&self.loop_handle, LONG_PRESS, (), |state, press, ()| {
                state.home_app_held(press)
            })
        });
        let track = TouchTrack::new(slot, pos, self.recognizer.config.velocity_window_us);
        self.home.touch = Some(HomeTouch {
            track,
            target,
            pan: None,
            press,
        });
    }

    /// Whether home keeps the finger: an app's icon lifted to the dock is the dock's.
    fn home_touch_moved(
        &mut self,
        touch: &mut HomeTouch,
        pos: Point<f64, Logical>,
        t_us: u64,
    ) -> bool {
        touch.track.last = pos;
        let threshold = self.mm(self.recognizer.config.move_threshold_mm);
        // Moved on, the finger that opened an app's menu takes the app to the dock.
        if let Target::App {
            app, held: true, ..
        } = touch.target
            && self.home_drawer().is_none()
            && touch.track.past(threshold)
            && let Some(icon) = self.home_lifted(app)
            && self.dock_adopt(touch.track.clone(), app, icon)
        {
            return false;
        }
        // A menu holds the finger that opened it, and one on it, still.
        if let Target::App { held: true, .. } | Target::Menu(_) = touch.target {
            touch.track.lock_axis(threshold, Axis::Horizontal);
            self.request_redraw();
            return true;
        }
        if let Some(axis) = touch.track.lock_axis(threshold, Axis::Horizontal) {
            touch.target = Target::Empty;
            touch.pan = Some(self.home_pan_begin(axis, touch.track.moved().y > 0.0));
        }
        if let Some(pan) = touch.pan {
            self.home_pan_move(pan, &mut touch.track, t_us);
        }
        true
    }

    fn home_touch_up(&mut self, touch: HomeTouch) {
        if let Some(pan) = touch.pan {
            self.home_pan_end(pan, touch.track.velocity.velocity());
            return;
        }
        if touch.track.axis.is_some() {
            return;
        }
        match touch.target {
            Target::App { held: true, .. } | Target::Menu(None | Some(None)) => {}
            Target::Menu(Some(Some(choice))) => self.home_menu_choose(choice),
            Target::App { .. } | Target::Empty => {
                if !self.home_tap(touch.track.last) {
                    self.set_view(View::Cell);
                    self.relayout();
                }
            }
        }
    }

    /// What a finger lands on on home: the open menu (or away from it), else an app.
    fn home_target(&mut self, pos: Point<f64, Logical>) -> Target {
        if self.home_menu_is_open() {
            let hit = self.home_menu_hit(pos);
            if hit.is_none() {
                self.home_menu_close();
            }
            return Target::Menu(hit);
        }
        match self.home_app_at(pos).filter(|_| !self.home_covered()) {
            Some((app, icon)) => Target::App {
                app,
                icon,
                held: false,
            },
            None => Target::Empty,
        }
    }

    fn home_app_held(&mut self, press: LongPress) {
        if !self.home_here() {
            return;
        }
        let Some(HomeTouch {
            target: Target::App { app, icon, held },
            track: TouchTrack { axis: None, .. },
            press: since,
            ..
        }) = &mut self.home.touch
        else {
            return;
        };
        if *since != Some(press) || *held {
            return;
        }
        *held = true;
        let (app, icon) = (*app, *icon);
        self.home_menu_open(app, icon);
    }

    /// The choice a finger is on on home's menu, not moved.
    pub fn home_menu_pressed(&self) -> Option<HomeChoice> {
        match &self.home.touch {
            Some(HomeTouch {
                target: Target::Menu(Some(choice)),
                track: TouchTrack { axis: None, .. },
                ..
            }) => *choice,
            _ => None,
        }
    }

    /// `down`: the finger's first move is downward.
    fn home_pan_begin(&mut self, axis: Axis, down: bool) -> HomePan {
        if axis == Axis::Vertical
            && self.home_drawer().is_none()
            && let Some(base) = self.empty_drag_begin(down)
        {
            return HomePan::Raise(base);
        }
        let from = self.home.scroll.value(Instant::now());
        self.home.scroll.slide.hold(from);
        HomePan::Scroll {
            from,
            vertical: axis == Axis::Vertical,
        }
    }

    fn home_pan_move(&mut self, pan: HomePan, track: &mut TouchTrack, t_us: u64) {
        let dy = track.moved().y;
        match pan {
            HomePan::Raise(base) => {
                track.velocity.push(t_us, dy);
                self.empty_drag(base, dy);
            }
            HomePan::Scroll {
                from,
                vertical: true,
            } => {
                track.velocity.push(t_us, dy);
                let Some((sheet, _)) = self.home_sheet(0.0) else {
                    return;
                };
                self.home
                    .scroll
                    .fit(
                        sheet.min,
                        0.0,
                        sheet.area.size.h as f64 * crate::theme::GIVE,
                    )
                    .drag(from + dy);
                self.request_redraw();
            }
            HomePan::Scroll {
                vertical: false, ..
            } => {}
        }
    }

    /// `velocity`: the finger's, down positive, logical px/s; 0 when the touch was cancelled.
    fn home_pan_end(&mut self, pan: HomePan, velocity: f64) {
        match pan {
            HomePan::Raise(_) => self.empty_drag_end(velocity),
            HomePan::Scroll { vertical, .. } => {
                let Some((sheet, _)) = self.home_sheet(0.0) else {
                    return;
                };
                let velocity = if vertical { velocity } else { 0.0 };
                self.home.scroll.within(sheet.min, 0.0).release(
                    velocity,
                    Instant::now(),
                    &self.recognizer.config,
                );
                self.request_redraw();
            }
        }
    }
}
