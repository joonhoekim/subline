//! A middle press stays a click until this mouse has moved far enough to scroll.

use std::time::Instant;

use smithay::{
    backend::input::{Axis, AxisSource, ButtonState, Device, InputTime},
    input::pointer::AxisFrame,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
    wayland::pointer_constraints::with_pointer_constraint,
};
use subline_config::mice::MouseButton;

use crate::{protocols::compositor::root_surface, state::Subline, surfaces::SurfaceId};

const PAN_DISTANCE: f64 = 5.0;

pub(super) enum Motion {
    By(Point<f64, Logical>),
    To(Point<f64, Logical>),
}

pub(super) struct Pan {
    device: String,
    surface: WlSurface,
    last_lock: Instant,
    origin: Point<f64, Logical>,
    offset: Point<f64, Logical>,
    phase: Phase,
}

enum Phase {
    Pending(InputTime),
    Scrolling { horizontal: bool, vertical: bool },
}

impl Pan {
    fn motion(&mut self, motion: Motion, time: InputTime) -> Option<AxisFrame> {
        let mut delta = match motion {
            Motion::By(delta) => delta,
            Motion::To(pos) => pos - self.origin - self.offset,
        };
        self.offset += delta;
        let (horizontal, vertical) = match self.phase {
            Phase::Pending(_) => {
                if self.offset.x.hypot(self.offset.y) < PAN_DISTANCE {
                    return None;
                }
                delta = self.offset;
                (false, false)
            }
            Phase::Scrolling {
                horizontal,
                vertical,
            } => (horizontal, vertical),
        };
        if delta.x == 0.0 && delta.y == 0.0 {
            return None;
        }
        self.phase = Phase::Scrolling {
            horizontal: horizontal || delta.x != 0.0,
            vertical: vertical || delta.y != 0.0,
        };
        Some(
            AxisFrame::new(time)
                .source(AxisSource::Finger)
                .value(Axis::Horizontal, -delta.x)
                .value(Axis::Vertical, -delta.y),
        )
    }
}

impl Subline {
    fn pan_target(&mut self, at: Point<f64, Logical>) -> Option<WlSurface> {
        let pointer = self.seat.get_pointer()?;
        if self.modal().is_some()
            || self.dnd.is_some()
            || self.input.shell_pointer
            || self.touching()
            || pointer.is_grabbed()
            || pointer.current_location() != at
            || !matches!(
                self.pointer_surface(at)?.1,
                SurfaceId::Windows | SurfaceId::Pip | SurfaceId::Drawer
            )
        {
            return None;
        }
        let (surface, _) = self.pointer_under(at)?;
        let root = root_surface(&surface);
        if pointer.current_focus().as_ref() != Some(&surface)
            || self.shortcuts_inhibited(&root)
            || (root != surface && self.shortcuts_inhibited(&surface))
            || with_pointer_constraint(&surface, &pointer, |c| c.is_some_and(|c| c.is_active()))
        {
            return None;
        }
        Some(surface)
    }

    pub(super) fn start_pan(&mut self, device: &str, time: InputTime) -> bool {
        let origin = self.seat.get_pointer().unwrap().current_location();
        let Some(surface) = self.pan_target(origin) else {
            return false;
        };
        if self.layer_of(&surface).is_some() {
            return false;
        }
        self.input.pan = Some(Pan {
            device: device.to_owned(),
            surface,
            last_lock: self.lock.since,
            origin,
            offset: Point::default(),
            phase: Phase::Pending(time),
        });
        true
    }

    fn pan_current(&mut self, pan: &Pan) -> bool {
        self.lock.since == pan.last_lock
            && self.pan_target(pan.origin).as_ref() == Some(&pan.surface)
    }

    pub(super) fn pan_motion(
        &mut self,
        device: &impl Device,
        motion: Motion,
        time: InputTime,
    ) -> bool {
        let Some(mut pan) = self.input.pan.take() else {
            return false;
        };
        if !self.pan_current(&pan) {
            return false;
        }
        if pan.device != device.id() {
            self.stop_pan(pan, time);
            return false;
        }
        self.cursor.used(self.monotonic());
        if let Some(frame) = pan.motion(motion, time) {
            let pointer = self.seat.get_pointer().unwrap();
            pointer.axis(self, frame);
            pointer.frame(self);
        }
        self.input.pan = Some(pan);
        true
    }

    pub(super) fn end_pan(&mut self, released_by: Option<&str>, time: InputTime) {
        let Some(pan) = self
            .input
            .pan
            .take_if(|pan| released_by.is_none_or(|id| id == pan.device))
        else {
            return;
        };
        if !self.pan_current(&pan) {
            return;
        }
        if let Phase::Pending(pressed) = pan.phase
            && released_by.is_some()
        {
            let middle = MouseButton::Middle.code();
            self.send_pointer_button(middle, ButtonState::Pressed, pressed);
            self.send_pointer_button(middle, ButtonState::Released, time);
        } else {
            self.stop_pan(pan, time);
        }
    }

    fn stop_pan(&mut self, pan: Pan, time: InputTime) {
        let Phase::Scrolling {
            horizontal,
            vertical,
        } = pan.phase
        else {
            return;
        };
        let mut frame = AxisFrame::new(time).source(AxisSource::Finger);
        if horizontal {
            frame = frame.stop(Axis::Horizontal);
        }
        if vertical {
            frame = frame.stop(Axis::Vertical);
        }
        let pointer = self.seat.get_pointer().unwrap();
        pointer.axis(self, frame);
        pointer.frame(self);
    }
}
