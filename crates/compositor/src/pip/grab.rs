//! The app's move and resize requests: by a finger (`touch.rs`) or by the pointer, which a
//! grab holds until the buttons are let go, across displays too.

use smithay::{
    desktop::Window,
    input::pointer::{
        AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
        GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent,
        GestureSwipeEndEvent, GestureSwipeUpdateEvent, GrabStartData, MotionEvent, PointerGrab,
        PointerInnerHandle, RelativeMotionEvent,
    },
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Rectangle, Serial},
};
use subline_gesture::VelocityTracker;

use crate::state::Subline;

#[derive(Debug, Clone, Copy)]
enum Kind {
    Move {
        grab: (f64, f64),
    },
    /// The edges dragged; the window as it was, from its display's corner.
    Resize {
        edges: ResizeEdge,
        from: Rectangle<f64, Logical>,
    },
}

pub struct PipGrab {
    start: GrabStartData<Subline>,
    window: Window,
    kind: Kind,
    vx: VelocityTracker,
    vy: VelocityTracker,
    /// The size it was last held at, asked of the app when let go.
    size: Option<(f64, f64)>,
}

impl Subline {
    /// `xdg_toplevel.move` from a picture in picture window, by the press of `serial`.
    pub fn pip_move_request(&mut self, surface: &WlSurface, serial: Serial) {
        let Some(window) = self
            .pip
            .windows()
            .find(|w| w.toplevel().unwrap().wl_surface() == surface)
            .cloned()
        else {
            return;
        };
        tracing::debug!(?serial, "picture in picture asks to move");
        if self.pip.get(&window).is_none_or(|e| e.stashed.is_some())
            || self.pip_touch_move(&window, serial)
        {
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        if !pointer.has_grab(serial) {
            return;
        }
        let Some(start) = pointer.grab_start_data() else {
            return;
        };
        let Some(drawn) = self
            .pip
            .get(&window)
            .and_then(|e| self.pip_drawn_in_space(e, self.frame))
        else {
            return;
        };
        let grab = (
            start.location.x - drawn.loc.x,
            start.location.y - drawn.loc.y,
        );
        self.pip_grab(window, start, Kind::Move { grab }, serial);
    }

    /// `xdg_toplevel.resize` from a picture in picture window: by the pointer only.
    pub fn pip_resize_request(&mut self, surface: &WlSurface, serial: Serial, edges: ResizeEdge) {
        let Some(window) = self
            .pip
            .windows()
            .find(|w| w.toplevel().unwrap().wl_surface() == surface)
            .cloned()
        else {
            return;
        };
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        if !pointer.has_grab(serial) || self.pip.get(&window).is_none_or(|e| e.stashed.is_some()) {
            return;
        }
        let Some(start) = pointer.grab_start_data() else {
            return;
        };
        let Some(from) = self
            .pip
            .get(&window)
            .and_then(|e| self.pip_drawn(e, self.frame))
        else {
            return;
        };
        self.pip_grab(window, start, Kind::Resize { edges, from }, serial);
    }

    fn pip_grab(
        &mut self,
        window: Window,
        start: GrabStartData<Subline>,
        kind: Kind,
        serial: Serial,
    ) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let span = self.recognizer.config.velocity_window_us;
        let grab = PipGrab {
            start,
            window: window.clone(),
            kind,
            vx: VelocityTracker::new(span),
            vy: VelocityTracker::new(span),
            size: None,
        };
        self.pip_hold_drawn_now(&window);
        pointer.set_grab(self, grab, serial, smithay::input::pointer::Focus::Clear);
    }

    fn pip_hold_drawn_now(&mut self, window: &Window) {
        if let Some(drawn) = self
            .pip
            .get(window)
            .and_then(|e| self.pip_drawn(e, self.frame))
        {
            self.pip_hold(window, (drawn.loc.x, drawn.loc.y), None);
        }
    }

    /// The pointer held `window` and moved to `pos` of the space; onto another display, the
    /// window goes with it.
    fn pip_pointer_moved(
        &mut self,
        window: &Window,
        kind: Kind,
        pos: Point<f64, Logical>,
        start: Point<f64, Logical>,
    ) -> Option<(f64, f64)> {
        match kind {
            Kind::Move { grab } => {
                if let Some(output) = self.output_at(pos)
                    && let Some(e) = self.pip.get_mut(window)
                    && e.output != output
                {
                    e.output = output.clone();
                    self.pip_scale(window, &output);
                }
                self.pip_follow(window, pos, grab);
                None
            }
            Kind::Resize { edges, from } => {
                let e = self.pip.get(window)?;
                let bounds = self.pip_bounds(&e.output)?;
                let (min, max) = super::limits(window);
                let aspect = from.size.w / from.size.h.max(1.0);
                let (low, high) = bounds.widths(aspect, min, max);
                let d = pos - start;
                let (left, right, top, bottom) = match edges {
                    ResizeEdge::Left => (true, false, false, false),
                    ResizeEdge::Right => (false, true, false, false),
                    ResizeEdge::Top => (false, false, true, false),
                    ResizeEdge::Bottom => (false, false, false, true),
                    ResizeEdge::TopLeft => (true, false, true, false),
                    ResizeEdge::TopRight => (false, true, true, false),
                    ResizeEdge::BottomLeft => (true, false, false, true),
                    ResizeEdge::BottomRight => (false, true, false, true),
                    _ => (false, false, false, false),
                };
                let across = if right {
                    from.size.w + d.x
                } else if left {
                    from.size.w - d.x
                } else {
                    0.0
                };
                let down = if bottom {
                    (from.size.h + d.y) * aspect
                } else if top {
                    (from.size.h - d.y) * aspect
                } else {
                    0.0
                };
                let w = across.max(down).clamp(low, high);
                let h = w / aspect;
                let x = if left {
                    from.loc.x + from.size.w - w
                } else {
                    from.loc.x
                };
                let y = if top {
                    from.loc.y + from.size.h - h
                } else {
                    from.loc.y
                };
                self.pip_hold(window, (x, y), Some((w, h)));
                Some((w, h))
            }
        }
    }
}

impl PointerGrab<Subline> for PipGrab {
    fn motion(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        handle.motion(data, None, event);
        let t_us = event.time.micros();
        self.vx.push(t_us, event.location.x);
        self.vy.push(t_us, event.location.y);
        if let Some(size) =
            data.pip_pointer_moved(&self.window, self.kind, event.location, self.start.location)
        {
            self.size = Some(size);
        }
    }

    fn relative_motion(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &RelativeMotionEvent,
    ) {
        handle.relative_motion(data, None, event);
    }

    fn button(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);
        if handle.current_pressed().is_empty() {
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    fn axis(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        details: AxisFrame,
    ) {
        handle.axis(data, details)
    }

    fn frame(&mut self, data: &mut Subline, handle: &mut PointerInnerHandle<'_, Subline>) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &GestureSwipeBeginEvent,
    ) {
        handle.gesture_swipe_begin(data, event);
    }

    fn gesture_swipe_update(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &GestureSwipeUpdateEvent,
    ) {
        handle.gesture_swipe_update(data, event);
    }

    fn gesture_swipe_end(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &GestureSwipeEndEvent,
    ) {
        handle.gesture_swipe_end(data, event);
    }

    fn gesture_pinch_begin(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &GesturePinchBeginEvent,
    ) {
        handle.gesture_pinch_begin(data, event);
    }

    fn gesture_pinch_update(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &GesturePinchUpdateEvent,
    ) {
        handle.gesture_pinch_update(data, event);
    }

    fn gesture_pinch_end(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &GesturePinchEndEvent,
    ) {
        handle.gesture_pinch_end(data, event);
    }

    fn gesture_hold_begin(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &GestureHoldBeginEvent,
    ) {
        handle.gesture_hold_begin(data, event);
    }

    fn gesture_hold_end(
        &mut self,
        data: &mut Subline,
        handle: &mut PointerInnerHandle<'_, Subline>,
        event: &GestureHoldEndEvent,
    ) {
        handle.gesture_hold_end(data, event);
    }

    fn start_data(&self) -> &GrabStartData<Subline> {
        &self.start
    }

    /// Let go, or taken away: the window goes to rest from where it is.
    fn unset(&mut self, data: &mut Subline) {
        let velocity = match self.kind {
            Kind::Move { .. } => (self.vx.velocity(), self.vy.velocity()),
            Kind::Resize { .. } => (0.0, 0.0),
        };
        data.pip_release(&self.window, velocity, self.size);
    }
}
