use smithay::{
    backend::input::{AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputTime, PointerAxisEvent},
    input::pointer::{AxisFrame, ButtonEvent, MotionEvent, RelativeMotionEvent},
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{
        pointer_constraints::{PointerConstraint, with_pointer_constraint},
        virtual_pointer::VirtualPointerDevice,
    },
};

use subline_gesture::{Output, TouchEvent};
use subline_ipc::View;

use super::POINTER_SLOT;
use crate::state::Subline;

pub(super) const BTN_LEFT: u32 = 0x110;
pub(super) const BTN_RIGHT: u32 = 0x111;

impl Subline {
    pub(super) fn pointer_motion_absolute<I: InputBackend>(&mut self, event: I::PointerMotionAbsoluteEvent)
    where
        I::Device: 'static,
    {
        let Some(pos) = self.output_position(&event) else {
            return;
        };
        self.pointer_moved(pos, event.time());
    }

    /// Moves the pointer across the displays as they are arranged, never off them. While it
    /// stands in for a finger on the shell it stays on the main display. A window that locked
    /// the pointer hears only how it moved; one that confined it keeps it inside.
    pub fn pointer_by(&mut self, delta: Point<f64, Logical>, unaccel: Point<f64, Logical>, time: InputTime) {
        let Some(view) = self.viewport() else { return };
        let pointer = self.seat.get_pointer().unwrap();
        let current = pointer.current_location();
        let pos = if self.shell_pointer {
            let pos = current + delta;
            Point::from((
                pos.x.clamp(view.loc.x as f64, (view.loc.x + view.size.w) as f64 - 1.0),
                pos.y.clamp(view.loc.y as f64, (view.loc.y + view.size.h) as f64 - 1.0),
            ))
        } else {
            let global = self.global_of(current).unwrap_or(current) + delta;
            let Some(pos) = self.scene_of(global) else { return };
            pos
        };
        let focus = if self.shell_pointer { None } else { self.pointer_under(current) };
        pointer.relative_motion(self, focus.clone(), &RelativeMotionEvent { delta, delta_unaccel: unaccel, time });
        if let Some((surface, origin)) = &focus {
            let inside = self.surface_under(pos).is_some_and(|(s, _)| &s == surface);
            let held = with_pointer_constraint(surface, &pointer, |constraint| {
                let Some(constraint) = constraint.filter(|c| c.is_active()) else { return false };
                match &*constraint {
                    PointerConstraint::Locked(_) => true,
                    PointerConstraint::Confined(confine) => !inside || confine.region().is_some_and(|r| !r.contains((pos - *origin).to_i32_round())),
                }
            });
            if held {
                pointer.frame(self);
                return;
            }
        }
        self.pointer_moved(pos, time);
        self.pointer_constraint_activate();
    }

    /// A constraint the window under the pointer asked for takes hold once the pointer is in
    /// its region.
    pub fn pointer_constraint_activate(&mut self) {
        let pointer = self.seat.get_pointer().unwrap();
        let pos = pointer.current_location();
        let Some((surface, origin)) = self.surface_under(pos) else { return };
        if pointer.current_focus().as_ref() != Some(&surface) {
            return;
        }
        with_pointer_constraint(&surface, &pointer, |constraint| {
            let Some(constraint) = constraint.filter(|c| !c.is_active()) else { return };
            if constraint.region().is_none_or(|r| r.contains((pos - origin).to_i32_round())) {
                constraint.activate();
            }
        });
    }

    /// Puts the pointer at a point of the arrangement (or the nearest shown one) without the
    /// cursor showing, as when its display goes away.
    pub fn pointer_warp(&mut self, global: Point<f64, Logical>) {
        let Some(pos) = self.scene_of(global) else { return };
        let pointer = self.seat.get_pointer().unwrap();
        if pointer.current_location() == pos {
            return;
        }
        let under = self.pointer_under(pos);
        let time = InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
        pointer.motion(self, under, &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    pub(super) fn pointer_moved(&mut self, pos: Point<f64, Logical>, time: InputTime) {
        self.cursor.visible = true;
        self.pen.shows_cursor = false;
        if self.shell_pointer {
            self.pointer_as_touch(time.micros(), ButtonState::Pressed, pos);
        }
        let pointer = self.seat.get_pointer().unwrap();
        let under = match self.dnd_moved(crate::dnd::By::Pointer, pos) {
            Some(target) => target,
            None => self.pointer_under(pos),
        };
        pointer.motion(self, under, &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    /// A virtual pointer's motion lands on the display it was made for, or across the displays
    /// as arranged; any other device's on the main display.
    fn output_position<E: AbsolutePositionEvent<I>, I: InputBackend>(&self, event: &E) -> Option<Point<f64, Logical>>
    where
        I::Device: 'static,
    {
        let device = event.device();
        let made_for = (&device as &dyn std::any::Any).downcast_ref::<VirtualPointerDevice>().map(|d| d.output());
        match made_for {
            Some(None) => {
                let bounds = self.display_rects().into_iter().map(|(at, _)| at).reduce(|a, b| a.merge(b))?;
                self.scene_of(event.position_transformed(bounds.size) + bounds.loc.to_f64())
            }
            Some(Some(output)) => {
                let geo = self.space.output_geometry(&output)?;
                Some(event.position_transformed(geo.size) + geo.loc.to_f64())
            }
            None => {
                let geo = self.space.output_geometry(self.main_output()?)?;
                Some(event.position_transformed(geo.size) + geo.loc.to_f64())
            }
        }
    }

    fn pointer_as_touch(&mut self, t_us: u64, state: ButtonState, pos: Point<f64, Logical>) {
        let Some(view) = self.viewport() else { return };
        let (x, y) = ((pos.x - view.loc.x as f64) / view.size.w as f64, (pos.y - view.loc.y as f64) / view.size.h as f64);
        let event = match (state, self.shell_pointer) {
            (ButtonState::Pressed, false) => TouchEvent::Down { slot: POINTER_SLOT, x, y },
            (ButtonState::Pressed, true) => TouchEvent::Motion { slot: POINTER_SLOT, x, y },
            (ButtonState::Released, _) => TouchEvent::Up { slot: POINTER_SLOT },
        };
        self.shell_pointer = state == ButtonState::Pressed;
        self.handle_outputs(t_us, vec![Output::Forward(event)]);
    }

    /// A press goes to the display under the pointer first; on its strip it does what a tap at
    /// the top edge there does.
    pub fn pointer_button(&mut self, button: u32, state: ButtonState, time: InputTime) {
        let pointer = self.seat.get_pointer().unwrap();
        let at = pointer.current_location();
        tracing::debug!(?state, ?at, "pointer button");
        let pressed = state == ButtonState::Pressed;
        if pressed {
            self.edge_continue_end();
            self.shader_press(at);
        }
        if pressed && !self.shell_pointer && !self.touching() && let Some(output) = self.output_at(at) {
            self.focus_output(&output);
        }
        // A drag holds the pointer: its buttons are the drag's, never the shell's.
        let free = self.modal().is_none() && self.dnd.is_none();
        if pressed && button == BTN_LEFT && !self.shell_pointer && free && self.strip_click(at) {
            return;
        }
        if pressed && free && !self.shell_pointer && self.pip_tab_click(at) {
            return;
        }
        // On the keyboard only the left button does anything; none goes to the app beneath.
        if button != BTN_LEFT && !self.shell_pointer && (self.osk_under(at) || self.osk.menu.is_open()) {
            return;
        }
        let on_shell = self.press_on_shell(at);
        let greeter = self.modal() == Some(crate::surfaces::ModalKind::Greeter);
        let shell = pressed && ((on_shell && free) || greeter);
        if shell && button == BTN_RIGHT && !self.shell_pointer && (self.home_secondary(at) || self.overview_secondary(at)) {
            return;
        }
        if button == BTN_LEFT && (shell || self.shell_pointer) {
            self.pointer_as_touch(time.micros(), state, at);
            return;
        }
        if pressed && !pointer.is_grabbed() {
            self.compose_flush();
            self.focus_at(at);
            // The button goes where the click lands, whatever the pointer last entered.
            self.pointer_retarget();
        }
        pointer.button(self, &ButtonEvent { button, state, serial: SERIAL_COUNTER.next_serial(), time });
        pointer.frame(self);
    }

    /// A press here is the shell's: a view other than the ribbon, an open panel or a seam, not
    /// a layer surface or picture in picture over them; or the on-screen keyboard and its menu.
    pub(super) fn press_on_shell(&self, at: Point<f64, Logical>) -> bool {
        let here = self.viewport().is_some_and(|v| v.to_f64().contains(at));
        if here && (self.osk_under(at) || self.osk.menu.is_open()) {
            return true;
        }
        let on_layer = self.layer_surface_under(at, self.layers_over(at)).is_some() || self.pip_at(at).is_some();
        let sheet = self.output_at(at).is_some_and(|o| self.chooser.up_on(&o) || self.capture_mode.over(&o) || self.picker.over(&o)) || self.tour.at(at);
        here && (sheet || (!on_layer && (self.desk().shell.view != View::Ribbon || self.desk().shell.panel.kind.is_some() || self.seam_at(at).is_some())))
    }

    pub(super) fn pointer_axis_event<I: InputBackend>(&mut self, event: I::PointerAxisEvent) {
        let mut frame = AxisFrame::new(event.time()).source(event.source());
        let mut delta = Point::<f64, Logical>::from((0.0, 0.0));
        let mut stopped = [false; 2];
        let factor = super::devices::scroll_factor(&self.settings, event.source());
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let v120 = event.amount_v120(axis).map(|v| v * factor);
            let amount = event.amount(axis).map(|a| a * factor).unwrap_or_else(|| v120.unwrap_or(0.0) * 15.0 / 120.0);
            if amount != 0.0 {
                frame = frame.value(axis, amount);
                match axis {
                    Axis::Horizontal => delta.x = amount,
                    Axis::Vertical => delta.y = amount,
                }
                if let Some(v120) = v120 {
                    frame = frame.v120(axis, v120 as i32);
                }
            } else if event.source() == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                frame = frame.stop(axis);
                stopped[usize::from(axis == Axis::Vertical)] = true;
            }
        }
        if event.source() == AxisSource::Finger {
            self.finger_axis(frame, delta, stopped);
        } else {
            self.pointer_axis(frame, delta);
        }
    }

    /// The wheel over a panel scrolls it, on whichever display, and over home its grid; anywhere
    /// else it goes to the app under the pointer.
    pub fn pointer_axis(&mut self, frame: AxisFrame, delta: Point<f64, Logical>) {
        let pointer = self.seat.get_pointer().unwrap();
        let at = pointer.current_location();
        let over = self.output_at(at).filter(|_| self.modal().is_none());
        if over.is_some_and(|o| self.with_display(&o, |s| s.panel_scroll(at, delta) || s.home_wheel(delta)) == Some(true)) {
            return;
        }
        if pointer.current_focus() != self.pointer_under(at).map(|(s, _)| s) {
            self.pointer_retarget();
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }
}
