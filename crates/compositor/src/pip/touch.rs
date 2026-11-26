//! Fingers on a picture in picture window: one goes to the app until the app asks to move the
//! window, two are the shell's and size it, one on a window put away pulls it out.

use smithay::{
    backend::input::TouchSlot,
    desktop::Window,
    utils::{Logical, Point, Rectangle, Serial},
};
use subline_gesture::{TouchEvent, VelocityTracker};

use crate::state::Subline;

pub(super) struct Finger {
    pub slot: u32,
    pub window: Window,
    mode: Mode,
    start: Point<f64, Logical>,
    last: Point<f64, Logical>,
    vx: VelocityTracker,
    vy: VelocityTracker,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// The app has it.
    App,
    /// The window follows it, held at `grab` from its corner.
    Move {
        grab: (f64, f64),
    },
    /// On the tab of a window put away: a tap brings it out, a drag pulls it.
    Tab {
        grab: (f64, f64),
        moved: bool,
    },
    Pinch,
    /// Left over from a pinch, until it lifts.
    Idle,
}

pub(super) struct Pinch {
    pub window: Window,
    a: u32,
    b: u32,
    spread: f64,
    middle: Point<f64, Logical>,
    /// Where it was drawn when the second finger landed, from its display's corner.
    rect: Rectangle<f64, Logical>,
    aspect: f64,
    clamped: bool,
}

impl Subline {
    /// A finger landing on a picture in picture shown whole is its; the rest of that finger
    /// follows.
    pub fn pip_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return false;
                };
                let Some(window) = self.pip_at(pos) else {
                    return false;
                };
                let window_ms = self.recognizer.config.velocity_window_us;
                self.pip.fingers.push(Finger {
                    slot,
                    window,
                    mode: Mode::Idle,
                    start: pos,
                    last: pos,
                    vx: VelocityTracker::new(window_ms),
                    vy: VelocityTracker::new(window_ms),
                });
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                self.pip.fingers.iter().any(|f| f.slot == slot)
            }
            TouchEvent::Frame => false,
            TouchEvent::Cancel => !self.pip.fingers.is_empty(),
        }
    }

    pub fn pip_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, x, y } => self.pip_finger_down(t_us, slot, x, y),
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                let Some(f) = self.pip.fingers.iter_mut().find(|f| f.slot == slot) else {
                    return;
                };
                f.last = pos;
                f.vx.push(t_us, pos.x);
                f.vy.push(t_us, pos.y);
                let (mode, window, start) = (f.mode, f.window.clone(), f.start);
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                match mode {
                    Mode::App => self.forward_touch(t_us, event),
                    Mode::Move { grab } => self.pip_follow(&window, pos, grab),
                    Mode::Tab { grab, moved } => {
                        let moved = moved || (pos - start).x.hypot((pos - start).y) > threshold;
                        if let Some(f) = self.pip.fingers.iter_mut().find(|f| f.slot == slot) {
                            f.mode = Mode::Tab { grab, moved };
                        }
                        if moved {
                            self.pip_follow(&window, pos, grab);
                        }
                    }
                    Mode::Pinch => self.pip_pinch_moved(),
                    Mode::Idle => {}
                }
            }
            TouchEvent::Up { slot } => {
                let Some(i) = self.pip.fingers.iter().position(|f| f.slot == slot) else {
                    return;
                };
                let f = self.pip.fingers.remove(i);
                let velocity = (f.vx.velocity(), f.vy.velocity());
                match f.mode {
                    Mode::App => self.forward_touch(t_us, event),
                    Mode::Move { .. } | Mode::Tab { moved: true, .. } => {
                        self.pip_release(&f.window, velocity, None)
                    }
                    Mode::Tab { moved: false, .. } => self.pip_unstash(&f.window),
                    Mode::Pinch => self.pip_pinch_end(velocity),
                    Mode::Idle => {}
                }
            }
            TouchEvent::Cancel => {
                let fingers = std::mem::take(&mut self.pip.fingers);
                if self.pip.pinch.is_some() {
                    self.pip_pinch_end((0.0, 0.0));
                }
                for f in fingers
                    .iter()
                    .filter(|f| matches!(f.mode, Mode::Move { .. } | Mode::Tab { .. }))
                {
                    self.pip_release(&f.window, (0.0, 0.0), None);
                }
            }
            TouchEvent::Frame => {}
        }
    }

    fn pip_finger_down(&mut self, t_us: u64, slot: u32, x: f64, y: f64) {
        let Some(f) = self.pip.fingers.iter().find(|f| f.slot == slot) else {
            return;
        };
        let (window, pos) = (f.window.clone(), f.start);
        let Some(e) = self.pip.get(&window) else {
            return;
        };
        let Some(drawn) = self.pip_drawn_in_space(e, self.frame) else {
            return;
        };
        let grab = (pos.x - drawn.loc.x, pos.y - drawn.loc.y);
        let (stashed, output) = (e.stashed.is_some(), e.output.clone());
        let other = self
            .pip
            .fingers
            .iter()
            .find(|f| {
                f.slot != slot
                    && f.window == window
                    && matches!(f.mode, Mode::App | Mode::Move { .. })
            })
            .map(|f| (f.slot, f.mode, f.last));
        let mode = if stashed {
            self.pip_hold_drawn(&window);
            Mode::Tab { grab, moved: false }
        } else if let (Some((a, was, at)), None) = (other, &self.pip.pinch) {
            if was == Mode::App {
                // The app had the first finger; both are the shell's now.
                self.pip_cancel_app(a, at);
            }
            let Some(view) = self.space.output_geometry(&output) else {
                return;
            };
            let mut rect = drawn;
            rect.loc -= view.loc.to_f64();
            let aspect = rect.size.w / rect.size.h.max(1.0);
            self.pip.pinch = Some(Pinch {
                window: window.clone(),
                a,
                b: slot,
                spread: (at - pos).x.hypot((at - pos).y).max(1.0),
                middle: (at + pos).downscale(2.0),
                rect,
                aspect,
                clamped: false,
            });
            if let Some(f) = self.pip.fingers.iter_mut().find(|f| f.slot == a) {
                f.mode = Mode::Pinch;
            }
            self.pip_hold_drawn(&window);
            Mode::Pinch
        } else if self.pip.pinch.as_ref().is_some_and(|p| p.window == window) || other.is_some() {
            Mode::Idle
        } else {
            self.forward_touch(t_us, TouchEvent::Down { slot, x, y });
            Mode::App
        };
        if let Some(f) = self.pip.fingers.iter_mut().find(|f| f.slot == slot) {
            f.mode = mode;
        }
    }

    /// Held still where it is drawn.
    fn pip_hold_drawn(&mut self, window: &Window) {
        let Some(drawn) = self
            .pip
            .get(window)
            .and_then(|e| self.pip_drawn(e, self.frame))
        else {
            return;
        };
        self.pip_hold(window, (drawn.loc.x, drawn.loc.y), None);
    }

    /// `window` held at `grab` from its corner by a finger or the pointer at `pos` of the space.
    pub(super) fn pip_follow(
        &mut self,
        window: &Window,
        pos: Point<f64, Logical>,
        grab: (f64, f64),
    ) {
        let Some(view) = self
            .pip
            .get(window)
            .and_then(|e| self.space.output_geometry(&e.output))
        else {
            return;
        };
        self.pip_hold(
            window,
            (
                pos.x - view.loc.x as f64 - grab.0,
                pos.y - view.loc.y as f64 - grab.1,
            ),
            None,
        );
    }

    fn pip_pinch_moved(&mut self) {
        let Some(p) = &self.pip.pinch else { return };
        let at = |slot: u32| {
            self.pip
                .fingers
                .iter()
                .find(|f| f.slot == slot)
                .map(|f| f.last)
        };
        let (Some(a), Some(b)) = (at(p.a), at(p.b)) else {
            return;
        };
        let Some(e) = self.pip.get(&p.window) else {
            return;
        };
        let Some(bounds) = self.pip_bounds(&e.output) else {
            return;
        };
        let (min, max) = super::limits(&p.window);
        let (low, high) = bounds.widths(p.aspect, min, max);
        let want = p.rect.size.w * (a - b).x.hypot((a - b).y) / p.spread;
        let w = want.clamp(low, high);
        let clamped = (w - want).abs() > 0.5;
        let middle = (a + b).downscale(2.0) - p.middle;
        let center = (
            p.rect.loc.x + p.rect.size.w / 2.0 + middle.x,
            p.rect.loc.y + p.rect.size.h / 2.0 + middle.y,
        );
        let h = w / p.aspect;
        let window = p.window.clone();
        let tick = clamped != p.clamped;
        if let Some(p) = &mut self.pip.pinch {
            p.clamped = clamped;
        }
        if tick && clamped {
            self.cue(crate::feedback::Cue::Tick);
        }
        self.pip_hold(
            &window,
            (center.0 - w / 2.0, center.1 - h / 2.0),
            Some((w, h)),
        );
    }

    /// One of the two fingers lifted: the size is asked of the app and the window goes to a
    /// corner; the other finger does nothing more.
    fn pip_pinch_end(&mut self, velocity: (f64, f64)) {
        let Some(p) = self.pip.pinch.take() else {
            return;
        };
        for f in self
            .pip
            .fingers
            .iter_mut()
            .filter(|f| f.mode == Mode::Pinch)
        {
            f.mode = Mode::Idle;
        }
        let Some(drawn) = self
            .pip
            .get(&p.window)
            .and_then(|e| self.pip_drawn(e, self.frame))
        else {
            return;
        };
        self.pip_release(
            &p.window,
            velocity,
            Some((drawn.size.w.round(), drawn.size.h.round())),
        );
    }

    /// The app hears its fingers cancelled. A cancel goes out only with a touch frame under
    /// way, so `slot` moves (where it is) first.
    fn pip_cancel_app(&mut self, slot: u32, pos: Point<f64, Logical>) {
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        let time = smithay::backend::input::InputTime::from_micros(
            self.start_time.elapsed().as_micros() as u64,
        );
        touch.motion(
            self,
            None,
            &smithay::input::touch::MotionEvent {
                slot: Some(slot).into(),
                location: pos,
                time,
            },
        );
        touch.cancel(self);
    }

    /// The app asked to move `window` with the finger of `serial`: the window follows that
    /// finger, and the app hears it cancelled.
    pub(super) fn pip_touch_move(&mut self, window: &Window, serial: Serial) -> bool {
        let Some(touch) = self.seat.get_touch() else {
            return false;
        };
        if !touch.has_grab(serial) {
            return false;
        }
        let Some(start) = touch.grab_start_data() else {
            return false;
        };
        let Some(f) = self.pip.fingers.iter().find(|f| {
            &f.window == window
                && f.mode == Mode::App
                && TouchSlot::from(Some(f.slot)) == start.slot
        }) else {
            return false;
        };
        let (slot, pos) = (f.slot, f.last);
        let Some(drawn) = self
            .pip
            .get(window)
            .and_then(|e| self.pip_drawn_in_space(e, self.frame))
        else {
            return false;
        };
        let grab = (pos.x - drawn.loc.x, pos.y - drawn.loc.y);
        if let Some(f) = self.pip.fingers.iter_mut().find(|f| f.slot == slot) {
            f.mode = Mode::Move { grab };
        }
        self.pip_cancel_app(slot, pos);
        self.pip_follow(window, pos, grab);
        tracing::debug!(slot, "picture in picture moved by a finger");
        true
    }
}
