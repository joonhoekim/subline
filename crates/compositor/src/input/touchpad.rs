use smithay::{
    backend::input::{
        Event, GestureBeginEvent, GestureEndEvent, GesturePinchUpdateEvent,
        GestureSwipeUpdateEvent, InputBackend, InputEvent, InputTime,
    },
    input::pointer::{
        GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent, GesturePinchEndEvent,
        GesturePinchUpdateEvent as PinchUpdate, GestureSwipeBeginEvent, GestureSwipeEndEvent,
        GestureSwipeUpdateEvent as SwipeUpdate,
    },
    utils::SERIAL_COUNTER,
};
use subline_gesture::{PadEvent, Touchpad};
use subline_ipc::PadGesture;

use crate::state::Subline;

/// Fewer fingers than this are an app's: two-finger pinches and every hold.
const SHELL_FINGERS: u32 = 3;

/// Who has the touchpad gesture going on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Route {
    #[default]
    None,
    /// The shell follows it as three or four fingers on the screen.
    Shell,
    /// The app under the pointer hears it.
    App,
}

#[derive(Debug, Default)]
pub struct PadGestures {
    pub pad: Touchpad,
    route: Route,
}

/// Who takes a gesture beginning with `fingers`: the shell, unless something else holds the
/// input (a lock, the greeter) or fingers are on the screen.
fn route(gesture: &PadGesture, free: bool) -> Option<Route> {
    match *gesture {
        PadGesture::SwipeBegin { fingers } | PadGesture::PinchBegin { fingers }
            if fingers >= SHELL_FINGERS && free =>
        {
            Some(Route::Shell)
        }
        PadGesture::SwipeBegin { .. }
        | PadGesture::PinchBegin { .. }
        | PadGesture::HoldBegin { .. } => Some(Route::App),
        _ => None,
    }
}

impl Subline {
    pub(super) fn touchpad_gesture<I: InputBackend>(&mut self, event: InputEvent<I>) {
        let (time, gesture) = match event {
            InputEvent::GestureSwipeBegin { event } => (
                event.time(),
                PadGesture::SwipeBegin {
                    fingers: event.fingers(),
                },
            ),
            InputEvent::GestureSwipeUpdate { event } => (
                event.time(),
                PadGesture::SwipeUpdate {
                    dx: event.delta_x(),
                    dy: event.delta_y(),
                },
            ),
            InputEvent::GestureSwipeEnd { event } => (
                event.time(),
                PadGesture::SwipeEnd {
                    cancelled: event.cancelled(),
                },
            ),
            InputEvent::GesturePinchBegin { event } => (
                event.time(),
                PadGesture::PinchBegin {
                    fingers: event.fingers(),
                },
            ),
            InputEvent::GesturePinchUpdate { event } => (
                event.time(),
                PadGesture::PinchUpdate {
                    dx: event.delta_x(),
                    dy: event.delta_y(),
                    scale: event.scale(),
                    rotation: event.rotation(),
                },
            ),
            InputEvent::GesturePinchEnd { event } => (
                event.time(),
                PadGesture::PinchEnd {
                    cancelled: event.cancelled(),
                },
            ),
            InputEvent::GestureHoldBegin { event } => (
                event.time(),
                PadGesture::HoldBegin {
                    fingers: event.fingers(),
                },
            ),
            InputEvent::GestureHoldEnd { event } => (
                event.time(),
                PadGesture::HoldEnd {
                    cancelled: event.cancelled(),
                },
            ),
            _ => return,
        };
        self.pad_gesture(time, gesture);
    }

    /// A touchpad gesture, live or from IPC. Three fingers or more do what they do on the screen;
    /// the rest are the app's.
    pub fn pad_gesture(&mut self, time: InputTime, gesture: PadGesture) {
        if let Some(route) = route(&gesture, self.modal().is_none() && !self.touching()) {
            self.input.touchpad.route = route;
            self.edge_continue_end();
            tracing::debug!(?gesture, ?route, "touchpad gesture");
        }
        match self.input.touchpad.route {
            Route::Shell => self.pad_shell(time.micros(), gesture),
            Route::App => self.pad_app(time, gesture),
            Route::None => {}
        }
        if matches!(
            gesture,
            PadGesture::SwipeEnd { .. } | PadGesture::PinchEnd { .. } | PadGesture::HoldEnd { .. }
        ) {
            self.input.touchpad.route = Route::None;
        }
    }

    fn pad_shell(&mut self, t_us: u64, gesture: PadGesture) {
        let event = match gesture {
            PadGesture::SwipeBegin { fingers } => PadEvent::SwipeBegin {
                fingers: fingers as usize,
            },
            PadGesture::SwipeUpdate { dx, dy } => PadEvent::SwipeUpdate { dx, dy },
            PadGesture::SwipeEnd { cancelled } => PadEvent::SwipeEnd { cancelled },
            PadGesture::PinchBegin { fingers } => PadEvent::PinchBegin {
                fingers: fingers as usize,
            },
            PadGesture::PinchUpdate { scale, .. } => PadEvent::PinchUpdate { scale },
            PadGesture::PinchEnd { cancelled } => PadEvent::PinchEnd { cancelled },
            PadGesture::HoldBegin { .. } | PadGesture::HoldEnd { .. } => return,
        };
        let outputs = self.input.touchpad.pad.handle(t_us, event);
        self.handle_outputs(t_us, outputs);
    }

    fn pad_app(&mut self, time: InputTime, gesture: PadGesture) {
        let pointer = self.seat.get_pointer().unwrap();
        let serial = SERIAL_COUNTER.next_serial();
        match gesture {
            PadGesture::SwipeBegin { fingers } => pointer.gesture_swipe_begin(
                self,
                &GestureSwipeBeginEvent {
                    serial,
                    time,
                    fingers,
                },
            ),
            PadGesture::SwipeUpdate { dx, dy } => pointer.gesture_swipe_update(
                self,
                &SwipeUpdate {
                    time,
                    delta: (dx, dy).into(),
                },
            ),
            PadGesture::SwipeEnd { cancelled } => pointer.gesture_swipe_end(
                self,
                &GestureSwipeEndEvent {
                    serial,
                    time,
                    cancelled,
                },
            ),
            PadGesture::PinchBegin { fingers } => pointer.gesture_pinch_begin(
                self,
                &GesturePinchBeginEvent {
                    serial,
                    time,
                    fingers,
                },
            ),
            PadGesture::PinchUpdate {
                dx,
                dy,
                scale,
                rotation,
            } => pointer.gesture_pinch_update(
                self,
                &PinchUpdate {
                    time,
                    delta: (dx, dy).into(),
                    scale,
                    rotation,
                },
            ),
            PadGesture::PinchEnd { cancelled } => pointer.gesture_pinch_end(
                self,
                &GesturePinchEndEvent {
                    serial,
                    time,
                    cancelled,
                },
            ),
            PadGesture::HoldBegin { fingers } => pointer.gesture_hold_begin(
                self,
                &GestureHoldBeginEvent {
                    serial,
                    time,
                    fingers,
                },
            ),
            PadGesture::HoldEnd { cancelled } => pointer.gesture_hold_end(
                self,
                &GestureHoldEndEvent {
                    serial,
                    time,
                    cancelled,
                },
            ),
        }
        pointer.frame(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_fingers_are_the_shells_and_two_the_apps() {
        assert_eq!(
            route(&PadGesture::SwipeBegin { fingers: 3 }, true),
            Some(Route::Shell)
        );
        assert_eq!(
            route(&PadGesture::PinchBegin { fingers: 4 }, true),
            Some(Route::Shell)
        );
        assert_eq!(
            route(&PadGesture::PinchBegin { fingers: 2 }, true),
            Some(Route::App)
        );
        assert_eq!(
            route(&PadGesture::HoldBegin { fingers: 3 }, true),
            Some(Route::App),
            "a hold is never the shell's"
        );
        assert_eq!(
            route(&PadGesture::SwipeBegin { fingers: 3 }, false),
            Some(Route::App),
            "under a lock"
        );
        assert_eq!(
            route(&PadGesture::SwipeUpdate { dx: 1.0, dy: 0.0 }, true),
            None,
            "an update keeps the route"
        );
    }
}
