use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Device, Event, InputBackend,
        InputTime, PointerAxisEvent,
    },
    desktop::Window,
    input::pointer::{AxisFrame, ButtonEvent, MotionEvent, RelativeMotionEvent},
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{
        pointer_constraints::{PointerConstraint, with_pointer_constraint},
        virtual_pointer::VirtualPointerDevice,
    },
};

use subline_config::ModKey;
use subline_gesture::{Output, TouchEvent};

use super::POINTER_SLOT;
use crate::{
    floating::{Drag, is_floating},
    state::Subline,
    surfaces::SurfaceId,
};

pub(super) const BTN_LEFT: u32 = 0x110;
pub(super) const BTN_RIGHT: u32 = 0x111;

pub(super) struct FloatingGrab {
    window: Window,
    button: u32,
}

impl Subline {
    pub(super) fn pointer_motion_absolute<I: InputBackend>(
        &mut self,
        event: I::PointerMotionAbsoluteEvent,
    ) where
        I::Device: 'static,
    {
        let device = event.device();
        self.cursor_of_mouse(&super::devices::mouse_name(&device));
        let Some(pos) = self.output_position(&event) else {
            return;
        };
        if self.pan_motion(&device, super::pan::Motion::To(pos), event.time()) {
            return;
        }
        self.pointer_moved(pos, event.time());
    }

    /// Moves the pointer across the displays as they are arranged, never off them. While it
    /// stands in for a finger on the shell it stays on the main display. A window that locked
    /// the pointer hears only how it moved; one that confined it keeps it inside.
    pub fn pointer_by(
        &mut self,
        delta: Point<f64, Logical>,
        unaccel: Point<f64, Logical>,
        time: InputTime,
    ) {
        let Some(view) = self.viewport() else { return };
        let pointer = self.seat.get_pointer().unwrap();
        let current = pointer.current_location();
        let pos = if self.input.shell_pointer {
            let pos = current + delta;
            Point::from((
                pos.x
                    .clamp(view.loc.x as f64, (view.loc.x + view.size.w) as f64 - 1.0),
                pos.y
                    .clamp(view.loc.y as f64, (view.loc.y + view.size.h) as f64 - 1.0),
            ))
        } else {
            let global = self.global_of(current).unwrap_or(current) + delta;
            let Some(pos) = self.scene_of(global) else {
                return;
            };
            pos
        };
        let focus = if self.input.shell_pointer {
            None
        } else {
            self.pointer_under(current)
        };
        pointer.relative_motion(
            self,
            focus.clone(),
            &RelativeMotionEvent {
                delta,
                delta_unaccel: unaccel,
                time,
            },
        );
        if let Some((surface, origin)) = &focus {
            let inside = self.surface_under(pos).is_some_and(|(s, _)| &s == surface);
            let held = with_pointer_constraint(surface, &pointer, |constraint| {
                let Some(constraint) = constraint.filter(|c| c.is_active()) else {
                    return false;
                };
                match &*constraint {
                    PointerConstraint::Locked(_) => true,
                    PointerConstraint::Confined(confine) => {
                        !inside
                            || confine
                                .region()
                                .is_some_and(|r| !r.contains((pos - *origin).to_i32_round()))
                    }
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
        let Some((surface, origin)) = self.surface_under(pos) else {
            return;
        };
        if pointer.current_focus().as_ref() != Some(&surface) {
            return;
        }
        with_pointer_constraint(&surface, &pointer, |constraint| {
            let Some(constraint) = constraint.filter(|c| !c.is_active()) else {
                return;
            };
            if constraint
                .region()
                .is_none_or(|r| r.contains((pos - origin).to_i32_round()))
            {
                constraint.activate();
            }
        });
    }

    /// Puts the pointer at a point of the arrangement (or the nearest shown one) without the
    /// cursor showing, as when its display goes away.
    pub fn pointer_warp(&mut self, global: Point<f64, Logical>) {
        let Some(pos) = self.scene_of(global) else {
            return;
        };
        let pointer = self.seat.get_pointer().unwrap();
        if pointer.current_location() == pos {
            return;
        }
        if self.input.shell_pointer && self.input.floating_grab.is_some() {
            pointer.set_location(pos);
            return;
        }
        let under = self.pointer_under(pos);
        let time = InputTime::from_micros(self.input_now());
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location: pos,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
    }

    pub(super) fn pointer_moved(&mut self, pos: Point<f64, Logical>, time: InputTime) {
        self.end_pan(None, time);
        self.cursor.moved(self.monotonic());
        self.input.pen.shows_cursor = false;
        let pointer = self.seat.get_pointer().unwrap();
        if self.input.shell_pointer {
            if let Some(grab) = &self.input.floating_grab {
                // Round the endpoints, so subpixel steps add up to the same move as one event.
                let delta = pos.to_i32_round() - pointer.current_location().to_i32_round();
                pointer.set_location(pos);
                let layout = self.layout();
                if self.modal().is_some()
                    || self.dnd.is_some()
                    || self.desk().shell.view != subline_ipc::View::Cell
                    || layout.active_window() != Some(&grab.window)
                    || layout.cells()[layout.current_cell()].maximized()
                    || !is_floating(&grab.window)
                    || self.fullscreen.contains(&grab.window)
                {
                    self.end_floating_grab();
                } else if delta.x != 0 || delta.y != 0 {
                    let kind = if grab.button == BTN_LEFT {
                        Drag::Move
                    } else {
                        Drag::Resize
                    };
                    self.floating_drag(&grab.window.clone(), delta, kind);
                }
                return;
            }
            self.pointer_as_touch(time.micros(), ButtonState::Pressed, pos);
        }
        let under = match self.dnd_moved(crate::dnd::By::Pointer, pos) {
            Some(target) => target,
            None => self.pointer_under(pos),
        };
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location: pos,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
    }

    /// A virtual pointer's motion lands on the display it was made for, or across the displays
    /// as arranged; any other device's on the main display.
    fn output_position<E: AbsolutePositionEvent<I>, I: InputBackend>(
        &self,
        event: &E,
    ) -> Option<Point<f64, Logical>>
    where
        I::Device: 'static,
    {
        let device = event.device();
        let made_for = (&device as &dyn std::any::Any)
            .downcast_ref::<VirtualPointerDevice>()
            .map(|d| d.output());
        match made_for {
            Some(None) => {
                let bounds = self
                    .display_rects()
                    .into_iter()
                    .map(|(at, _)| at)
                    .reduce(|a, b| a.merge(b))?;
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
        let (x, y) = (
            (pos.x - view.loc.x as f64) / view.size.w as f64,
            (pos.y - view.loc.y as f64) / view.size.h as f64,
        );
        let event = match (state, self.input.shell_pointer) {
            (ButtonState::Pressed, false) => TouchEvent::Down {
                slot: POINTER_SLOT,
                x,
                y,
            },
            (ButtonState::Pressed, true) => TouchEvent::Motion {
                slot: POINTER_SLOT,
                x,
                y,
            },
            (ButtonState::Released, _) => TouchEvent::Up { slot: POINTER_SLOT },
        };
        self.input.shell_pointer = state == ButtonState::Pressed;
        self.handle_outputs(t_us, vec![Output::Forward(event)]);
    }

    fn floating_press(&self, at: Point<f64, Logical>, button: u32) -> Option<FloatingGrab> {
        if !matches!(button, BTN_LEFT | BTN_RIGHT) || self.touching() {
            return None;
        }
        let mods = self.keyboard().modifier_state();
        let held = match self.input.keys.mod_key {
            ModKey::Super => mods.logo,
            ModKey::Alt => mods.alt,
        };
        if !held {
            return None;
        }
        let window = self.floating_window_at(at)?;
        if self.shortcuts_inhibited(window.toplevel()?.wl_surface()) {
            return None;
        }
        // A popup from another window can cover part of this tile.
        if let Some((surface, _)) = self.pointer_under(at) {
            let mut owns = false;
            window.with_surfaces(|s, _| owns |= *s == surface);
            let pointer = self.seat.get_pointer()?;
            if !owns
                || with_pointer_constraint(&surface, &pointer, |c| c.is_some_and(|c| c.is_active()))
            {
                return None;
            }
        }
        Some(FloatingGrab { window, button })
    }

    pub(super) fn end_floating_grab(&mut self) -> bool {
        if self.input.floating_grab.take().is_none() || !self.input.shell_pointer {
            return false;
        }
        self.input.shell_pointer = false;
        self.pointer_retarget();
        true
    }

    fn floating_button(&mut self, button: u32, pressed: bool) -> bool {
        // A lock releases the shell pointer. The matching button releases are still ours.
        if !self.input.shell_pointer {
            self.input.floating_grab = None;
        }
        if let Some(i) = self.input.drag_buttons.iter().position(|&b| b == button) {
            self.input.drag_buttons.swap_remove(i);
            if self
                .input
                .floating_grab
                .as_ref()
                .is_some_and(|g| g.button == button)
            {
                self.end_floating_grab();
            }
            if !pressed {
                return true;
            }
        }
        if self.input.floating_grab.is_none() {
            return false;
        }
        if pressed {
            self.input.drag_buttons.push(button);
        }
        true
    }

    /// A press goes to the display under the pointer first; on its top bar it does what a tap at
    /// the top edge there does.
    pub fn pointer_button(&mut self, button: u32, state: ButtonState, time: InputTime) {
        self.pointer_button_from(button, state, time, None);
    }

    pub(super) fn pointer_button_from(
        &mut self,
        button: u32,
        state: ButtonState,
        time: InputTime,
        pan_device: Option<&str>,
    ) {
        self.cursor.used(self.monotonic());
        let pointer = self.seat.get_pointer().unwrap();
        let at = pointer.current_location();
        tracing::debug!(?state, ?at, "pointer button");
        let pressed = state == ButtonState::Pressed;
        if pressed {
            self.end_pan(None, time);
        }
        if self.floating_button(button, pressed) {
            return;
        }
        if pressed {
            self.edge_continue_end();
            self.shader_press(at);
        }
        if pressed
            && !self.input.shell_pointer
            && !self.touching()
            && let Some(output) = self.output_at(at)
        {
            self.focus_output(&output);
        }
        // A drag holds the pointer: its buttons are the drag's, never the shell's.
        let free = self.modal().is_none() && self.dnd.is_none();
        if pressed
            && button == BTN_LEFT
            && !self.input.shell_pointer
            && free
            && self.top_bar_click(at)
        {
            return;
        }
        if pressed && free && !self.input.shell_pointer && self.pip_tab_click(at) {
            return;
        }
        // On the keyboard only the left button does anything; none goes to the app beneath.
        if button != BTN_LEFT
            && !self.input.shell_pointer
            && (self.osk_under(at) || self.osk.menu.is_open())
        {
            return;
        }
        let under = self.pointer_surface_at_hand(at);
        let on_shell = under
            .as_ref()
            .is_some_and(|(_, id)| !self.surface_is_clients(*id));
        let greeter = self.modal() == Some(crate::surfaces::ModalKind::Greeter);
        let shell = pressed && ((on_shell && self.dnd.is_none()) || greeter);
        // A dock up over the cell view goes down at a press anywhere else, as at a finger's; the press
        // goes on to what is under it.
        if pressed
            && !self.input.shell_pointer
            && under
                .as_ref()
                .is_some_and(|(_, id)| *id != crate::surfaces::SurfaceId::Dock)
        {
            self.dock_away_over_cell_view(at);
        }
        // The other buttons over the shell are its own or nothing's: never the window under it.
        if button != BTN_LEFT && !self.input.shell_pointer && on_shell && self.dnd.is_none() {
            if pressed
                && button == BTN_RIGHT
                && let Some((here, id)) = under
            {
                self.surface_secondary(&here, id, at);
            }
            return;
        }
        if button == BTN_LEFT && (shell || self.input.shell_pointer) {
            self.pointer_as_touch(time.micros(), state, at);
            return;
        }
        if pressed && !pointer.is_grabbed() {
            let grab = if free
                && !self.input.shell_pointer
                && matches!(under, Some((_, SurfaceId::Windows)))
            {
                self.floating_press(at, button)
            } else {
                None
            };
            self.compose_flush();
            self.focus_at(at);
            if let Some(grab) = grab {
                self.input.shell_pointer = true;
                self.input.floating_grab = Some(grab);
                self.input.drag_buttons.push(button);
                pointer.motion(
                    self,
                    None,
                    &MotionEvent {
                        location: at,
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
                pointer.frame(self);
                return;
            }
            // The button goes where the click lands, whatever the pointer last entered.
            self.pointer_retarget();
            self.field_untold();
            if let Some(device) = pan_device
                && self.start_pan(device, time)
            {
                return;
            }
        }
        self.send_pointer_button(button, state, time);
    }

    pub(super) fn send_pointer_button(&mut self, button: u32, state: ButtonState, time: InputTime) {
        let pointer = self.seat.get_pointer().unwrap();
        pointer.button(
            self,
            &ButtonEvent {
                button,
                state,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
    }

    /// The display under `at` and the surface there a finger landing at `at` would go to.
    pub(super) fn pointer_surface(
        &mut self,
        at: Point<f64, Logical>,
    ) -> Option<(crate::surfaces::Here, crate::surfaces::SurfaceId)> {
        let output = self.output_at(at)?;
        self.with_display(&output, |s| {
            let here = s.here_at_hand()?;
            let id = s.shell_surface_at(&here, at);
            Some((here, id))
        })
        .flatten()
    }

    /// As `pointer_surface`, on the display at hand only: a press is made a finger there
    /// (`pointer_as_touch`), and a finger held on one display keeps it at hand while the mouse
    /// presses on another.
    fn pointer_surface_at_hand(
        &mut self,
        at: Point<f64, Logical>,
    ) -> Option<(crate::surfaces::Here, crate::surfaces::SurfaceId)> {
        if !self.viewport().is_some_and(|v| v.to_f64().contains(at)) {
            return None;
        }
        self.pointer_surface(at)
    }

    /// A press here is the shell's, not a client's: the surface a finger would go to is.
    pub(super) fn press_on_shell(&mut self, at: Point<f64, Logical>) -> bool {
        self.pointer_surface_at_hand(at)
            .is_some_and(|(_, id)| !self.surface_is_clients(id))
    }

    pub(super) fn pointer_axis_event<I: InputBackend>(&mut self, event: I::PointerAxisEvent) {
        let mut frame = AxisFrame::new(event.time()).source(event.source());
        let mut delta = Point::<f64, Logical>::from((0.0, 0.0));
        let mut stopped = [false; 2];
        let factor = super::devices::scroll_factor_of(
            &self.settings,
            event.source(),
            &event.device().name(),
        );
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let v120 = event.amount_v120(axis).map(|v| v * factor);
            let amount = event
                .amount(axis)
                .map(|a| a * factor)
                .unwrap_or_else(|| v120.unwrap_or(0.0) * 15.0 / 120.0);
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

    /// The wheel goes to the surface a finger there would: the shell's own (a panel, home, the
    /// dock, the whole grid, the greeter's list) never pass it on; a client's gets it.
    pub fn pointer_axis(&mut self, frame: AxisFrame, delta: Point<f64, Logical>) {
        self.cursor.used(self.monotonic());
        if self.input.shell_pointer && self.input.floating_grab.is_some() {
            return;
        }
        let pointer = self.seat.get_pointer().unwrap();
        let at = pointer.current_location();
        if self
            .output_at(at)
            .and_then(|output| self.with_display(&output, |s| s.top_bar_wheel(at, delta)))
            == Some(true)
        {
            return;
        }
        if let Some((here, id)) = self.pointer_surface(at)
            && self.with_display(&here.output, |s| s.surface_wheel(&here, id, at, delta))
                == Some(true)
        {
            return;
        }
        if pointer.current_focus() != self.pointer_under(at).map(|(s, _)| s) {
            self.pointer_retarget();
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }
}
