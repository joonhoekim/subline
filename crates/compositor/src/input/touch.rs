use smithay::{
    backend::input::{
        AbsolutePositionEvent, Event, InputBackend, InputTime, TouchEvent as _, TouchSlot,
    },
    desktop::{Space, Window},
    input::touch::{DownEvent, MotionEvent as TouchMotionEvent, UpEvent},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
};

use subline_gesture::TouchEvent;

use super::POINTER_SLOT;
use crate::state::Subline;

#[derive(Default)]
pub struct Touches {
    /// The window focused before the fingers now down landed, for a gesture taking them over.
    focus_was: Option<Option<smithay::desktop::Window>>,
    /// Smithay has events of the app's since its last frame: it sends a frame or a cancel only
    /// then, and warns otherwise.
    pending: bool,
    scaled: Option<ScaledTouch>,
}

/// Smithay keeps the first down's surface and origin for all fingers in the grab.
struct ScaledTouch {
    start: Point<f64, Logical>,
    scale: f64,
}

impl ScaledTouch {
    fn new(space: &Space<Window>, surface: &WlSurface, start: Point<f64, Logical>) -> Option<Self> {
        let window = space
            .elements()
            .rev()
            .filter(|w| crate::floating::is_floating(w))
            .find(|w| {
                let mut owns = false;
                w.with_surfaces(|s, _| owns |= s == surface);
                owns
            })?;
        let scale = crate::render::tile_view(space, window)?.scale;
        (scale < 1.0).then_some(Self { start, scale })
    }
}

impl Touches {
    fn location(&self, pos: Point<f64, Logical>) -> Point<f64, Logical> {
        match &self.scaled {
            Some(grab) => grab.start + (pos - grab.start).downscale(grab.scale),
            None => pos,
        }
    }
}

impl Subline {
    pub(super) fn touch_down<I: InputBackend>(&mut self, event: I::TouchDownEvent) {
        let (x, y) = self.normalized(&event);
        self.on_touch(
            event.time().micros(),
            TouchEvent::Down {
                slot: slot_id(event.slot()),
                x,
                y,
            },
        );
        if let Some(at) = self.denormalized(x, y) {
            self.shader_press(at);
        }
    }

    pub(super) fn touch_motion<I: InputBackend>(&mut self, event: I::TouchMotionEvent) {
        let (x, y) = self.normalized(&event);
        self.on_touch(
            event.time().micros(),
            TouchEvent::Motion {
                slot: slot_id(event.slot()),
                x,
                y,
            },
        );
    }

    pub(super) fn touch_up<I: InputBackend>(&mut self, event: I::TouchUpEvent) {
        self.on_touch(
            event.time().micros(),
            TouchEvent::Up {
                slot: slot_id(event.slot()),
            },
        );
    }

    pub(super) fn touch_cancel<I: InputBackend>(&mut self, event: I::TouchCancelEvent) {
        self.on_touch(event.time().micros(), TouchEvent::Cancel);
    }

    pub fn forward_touch(&mut self, t_us: u64, event: TouchEvent) {
        let time = InputTime::from_micros(t_us);
        let touch = self.seat.get_touch().unwrap();
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                self.compose_flush();
                if self.input.touches.focus_was.is_none()
                    || self
                        .recognizer
                        .fingers()
                        .iter()
                        .all(|&s| s == slot || s == POINTER_SLOT)
                {
                    self.input.touches.focus_was = Some(self.layout().active_window().cloned());
                }
                // Another finger during a drag is the drag's, which takes no more.
                if self.dnd.is_none() {
                    self.focus_at(pos);
                }
                let under = self.surface_under(pos);
                if !touch.is_grabbed() {
                    self.input.touches.scaled = under
                        .as_ref()
                        .and_then(|(surface, _)| ScaledTouch::new(&self.space, surface, pos));
                }
                let location = self.input.touches.location(pos);
                tracing::debug!(slot, x, y, app = under.is_some(), "touch to app");
                self.field_untold();
                touch.down(
                    self,
                    under,
                    &DownEvent {
                        slot: Some(slot).into(),
                        location,
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
                self.input.touches.pending = true;
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                // The default grab keeps each finger on the surface it landed on and never reads
                // what is under it; only another grab may.
                let (under, location) = match self.dnd_moved(crate::dnd::By::Touch(slot), pos) {
                    Some(target) => (target, pos),
                    None if touch.is_grabbed() => {
                        (self.surface_under(pos), self.input.touches.location(pos))
                    }
                    None => (None, pos),
                };
                touch.motion(
                    self,
                    under,
                    &TouchMotionEvent {
                        slot: Some(slot).into(),
                        location,
                        time,
                    },
                );
                self.input.touches.pending = true;
            }
            TouchEvent::Up { slot } => {
                touch.up(
                    self,
                    &UpEvent {
                        slot: Some(slot).into(),
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
                self.input.touches.pending = true;
                if !self.touching() {
                    self.input.touches.focus_was = None;
                    self.input.touches.scaled = None;
                }
            }
            // A shell surface's events reach no app; the windows hear a cancel once though more
            // than one surface passes it on.
            TouchEvent::Frame => {
                if std::mem::take(&mut self.input.touches.pending) {
                    touch.frame(self);
                }
            }
            TouchEvent::Cancel => {
                self.input.touches.focus_was = None;
                self.input.touches.scaled = None;
                if std::mem::take(&mut self.input.touches.pending) {
                    touch.cancel(self);
                }
            }
        }
    }

    /// The shell took the fingers over: what they pressed on was never meant, so the focus their
    /// landing moved goes back.
    pub fn touch_focus_restore(&mut self) {
        if let Some(Some(window)) = self.input.touches.focus_was.take()
            && self.layout().active_window() != Some(&window)
            && self.layout_mut().focus_window(&window)
        {
            self.relayout();
        }
    }

    fn normalized<E: AbsolutePositionEvent<I>, I: InputBackend>(&self, event: &E) -> (f64, f64) {
        (event.x_transformed(1), event.y_transformed(1))
    }

    /// A point of the display at hand, which a touch focused as it went down.
    pub fn denormalized(&self, x: f64, y: f64) -> Option<Point<f64, Logical>> {
        Some(crate::geom::across(self.viewport()?, x, y))
    }

    /// A finger is down. The display it went down on stays at hand until the last lifts: its
    /// moves are points of that display.
    pub fn touching(&self) -> bool {
        self.recognizer
            .fingers()
            .iter()
            .any(|&slot| slot != POINTER_SLOT)
    }
}

fn slot_id(slot: TouchSlot) -> u32 {
    i32::from(slot).max(0) as u32
}
