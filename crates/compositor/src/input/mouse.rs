//! One mouse told from the others: what `[[mouse.devices]]` gives its buttons, and its cursor.

use smithay::backend::input::{ButtonState, Device, InputTime};
use subline_config::mice::{MouseButton, Press};

use super::pointer::BTN_LEFT;
use crate::state::Subline;

/// A button held whose press was given something else to do: its release goes the same way,
/// whatever the settings say by then.
pub struct Held {
    device: String,
    button: u32,
    action: Action,
}

enum Action {
    Mapped(Press),
    Pan,
}

impl Subline {
    /// Its own click, or what the settings give the button instead.
    pub(super) fn mouse_button<D: Device + 'static>(
        &mut self,
        device: &D,
        button: u32,
        state: ButtonState,
        time: InputTime,
    ) {
        let id = device.id();
        let action = match state {
            ButtonState::Pressed => {
                let mouse = super::devices::mouse_name(device);
                let press = MouseButton::of_code(button)
                    .and_then(|b| self.settings.mouse(&mouse)?.buttons.get(&b).cloned());
                // One whose release never came (it came while the screen was off) is over.
                self.input
                    .mouse_held
                    .retain(|h| h.button != button || h.device != id);
                if let Some(press) = &press {
                    self.input.mouse_held.push(Held {
                        device: id.clone(),
                        button,
                        action: Action::Mapped(press.clone()),
                    });
                } else if button == MouseButton::Middle.code()
                    && !mouse.is_empty()
                    && self.settings.mouse_knobs(&mouse).flag("mouse.middle_pan")
                {
                    self.pointer_button_from(button, state, time, Some(&id));
                    if self.input.pan.is_some() {
                        self.input.mouse_held.push(Held {
                            device: id,
                            button,
                            action: Action::Pan,
                        });
                    }
                    return;
                }
                press.map(Action::Mapped)
            }
            ButtonState::Released => {
                let held = &mut self.input.mouse_held;
                held.iter()
                    .position(|h| h.button == button && h.device == id)
                    .map(|at| held.swap_remove(at).action)
            }
        };
        match action {
            None => self.pointer_button(button, state, time),
            Some(Action::Pan) => self.end_pan(Some(&id), time),
            Some(Action::Mapped(Press::Click(as_button))) => {
                let button = as_button.map_or(BTN_LEFT, MouseButton::code);
                self.pointer_button(button, state, time);
            }
            // The lock and the login screen are not the shell's to act over.
            Some(Action::Mapped(Press::Bound(bound))) => {
                if state == ButtonState::Pressed && self.modal().is_none() {
                    self.end_pan(None, time);
                    self.perform_bound(bound);
                }
            }
        }
    }
}
