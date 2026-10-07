use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent, KeyState,
        KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, TouchEvent,
    },
    input::{
        keyboard::FilterResult,
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
        touch::{DownEvent, MotionEvent as TouchMotionEvent, UpEvent},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};

use crate::{action::Action, state::Subline};

impl Subline {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::Keyboard { event } => self.on_key::<I>(event),
            InputEvent::PointerMotionAbsolute { event } => {
                let Some(pos) = self.output_position(&event) else {
                    return;
                };
                let under = self.surface_under(pos);
                let pointer = self.seat.get_pointer().unwrap();
                pointer.motion(
                    self,
                    under,
                    &MotionEvent { location: pos, serial: SERIAL_COUNTER.next_serial(), time: event.time() },
                );
                pointer.frame(self);
            }
            InputEvent::PointerButton { event } => {
                let pointer = self.seat.get_pointer().unwrap();
                if event.state() == ButtonState::Pressed && !pointer.is_grabbed() {
                    self.focus_at(pointer.current_location());
                }
                pointer.button(
                    self,
                    &ButtonEvent {
                        button: event.button_code(),
                        state: event.state(),
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time(),
                    },
                );
                pointer.frame(self);
            }
            InputEvent::PointerAxis { event } => {
                let mut frame = AxisFrame::new(event.time()).source(event.source());
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let v120 = event.amount_v120(axis);
                    let amount = event.amount(axis).unwrap_or_else(|| v120.unwrap_or(0.0) * 15.0 / 120.0);
                    if amount != 0.0 {
                        frame = frame.value(axis, amount);
                        if let Some(v120) = v120 {
                            frame = frame.v120(axis, v120 as i32);
                        }
                    } else if event.source() == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                        frame = frame.stop(axis);
                    }
                }
                let pointer = self.seat.get_pointer().unwrap();
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            InputEvent::TouchDown { event } => {
                let Some(pos) = self.output_position(&event) else {
                    return;
                };
                self.focus_at(pos);
                let under = self.surface_under(pos);
                let touch = self.seat.get_touch().unwrap();
                touch.down(
                    self,
                    under,
                    &DownEvent {
                        slot: event.slot(),
                        location: pos,
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time(),
                    },
                );
            }
            InputEvent::TouchMotion { event } => {
                let Some(pos) = self.output_position(&event) else {
                    return;
                };
                let under = self.surface_under(pos);
                let touch = self.seat.get_touch().unwrap();
                touch.motion(
                    self,
                    under,
                    &TouchMotionEvent { slot: event.slot(), location: pos, time: event.time() },
                );
            }
            InputEvent::TouchUp { event } => {
                let touch = self.seat.get_touch().unwrap();
                touch.up(
                    self,
                    &UpEvent { slot: event.slot(), serial: SERIAL_COUNTER.next_serial(), time: event.time() },
                );
            }
            InputEvent::TouchFrame { .. } => self.seat.get_touch().unwrap().frame(self),
            InputEvent::TouchCancel { .. } => self.seat.get_touch().unwrap().cancel(self),
            _ => {}
        }
    }

    fn on_key<I: InputBackend>(&mut self, event: I::KeyboardKeyEvent) {
        let code = event.key_code().raw();
        let pressed = event.state() == KeyState::Pressed;
        let action = self.keyboard().input(
            self,
            event.key_code(),
            event.state(),
            SERIAL_COUNTER.next_serial(),
            event.time(),
            |state, mods, keysym| {
                tracing::trace!(code, pressed, sym = ?keysym.modified_sym(), ?mods, "key");
                if !pressed {
                    let Some(i) = state.suppressed_keys.iter().position(|&k| k == code) else {
                        return FilterResult::Forward;
                    };
                    state.suppressed_keys.swap_remove(i);
                    return FilterResult::Intercept(None);
                }
                match Action::from_shortcut(state.mod_key, mods, keysym.modified_sym()) {
                    Some(action) => {
                        state.suppressed_keys.push(code);
                        FilterResult::Intercept(Some(action))
                    }
                    None => FilterResult::Forward,
                }
            },
        );
        if let Some(Some(action)) = action {
            self.perform(action);
        }
    }

    fn output_position<E: AbsolutePositionEvent<I>, I: InputBackend>(&self, event: &E) -> Option<Point<f64, Logical>> {
        let output = self.space.outputs().next()?;
        let geo = self.space.output_geometry(output)?;
        Some(event.position_transformed(geo.size) + geo.loc.to_f64())
    }

    fn focus_at(&mut self, pos: Point<f64, Logical>) {
        if let Some((window, _)) = self.space.element_under(pos) {
            let window = window.clone();
            if self.ribbon.focus_window(&window) {
                self.relayout();
            }
        }
    }
}
