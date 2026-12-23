//! One mouse told from the others: what `[[mouse.devices]]` gives its buttons, and its cursor.

use smithay::{backend::input::ButtonState, backend::input::InputTime};
use subline_config::mice::{MouseButton, Press};

use super::pointer::BTN_LEFT;
use crate::state::Subline;

/// A button held whose press was given something else to do: its release goes the same way,
/// whatever the settings say by then.
pub struct Held {
    mouse: String,
    button: u32,
    press: Press,
}

impl Subline {
    /// The mouse called `mouse` moves the pointer.
    pub(super) fn mouse_moves(&mut self, mouse: &str) {
        self.cursor_of_mouse(mouse);
    }

    /// Its own click, or what the settings give the button instead.
    pub(super) fn mouse_button(
        &mut self,
        mouse: &str,
        button: u32,
        state: ButtonState,
        time: InputTime,
    ) {
        let press = match state {
            ButtonState::Pressed => {
                let press = MouseButton::of_code(button)
                    .and_then(|b| self.settings.mouse(mouse)?.buttons.get(&b).cloned());
                // One whose release never came (it came while the screen was off) is over.
                self.input
                    .mouse_held
                    .retain(|h| h.button != button || h.mouse != mouse);
                if let Some(press) = &press {
                    self.input.mouse_held.push(Held {
                        mouse: mouse.to_owned(),
                        button,
                        press: press.clone(),
                    });
                }
                press
            }
            ButtonState::Released => {
                let held = &mut self.input.mouse_held;
                held.iter()
                    .position(|h| h.button == button && h.mouse == mouse)
                    .map(|at| held.swap_remove(at).press)
            }
        };
        match press {
            None => self.pointer_button(button, state, time),
            Some(Press::Click(as_button)) => {
                let button = as_button.map_or(BTN_LEFT, MouseButton::code);
                self.pointer_button(button, state, time);
            }
            // The lock and the login screen are not the shell's to act over.
            Some(Press::Bound(bound)) => {
                if state == ButtonState::Pressed && self.modal().is_none() {
                    self.perform_bound(bound);
                }
            }
        }
    }
}
