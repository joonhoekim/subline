//! The shell's own text field (11장): the greeter's password, home's search. While one is
//! focused, the OSK and the physical keyboard (Hangul composition included) type into it
//! instead of an app's text input.

use smithay::input::keyboard::{Keysym, ModifiersState};
use subline_osk_layout::code;

use crate::state::Subline;

#[derive(Debug)]
pub struct Field {
    pub text: String,
    /// The syllable being composed, shown but not yet part of `text`.
    pub preedit: String,
    /// Shown as dots and never composed.
    pub secret: bool,
    /// Enter was pressed; the owner takes it and clears it.
    pub submitted: bool,
    /// All of `text` is selected (Ctrl+A): what is typed next replaces it.
    pub selected: bool,
}

impl Field {
    pub fn new(secret: bool) -> Self {
        Self { text: String::new(), preedit: String::new(), secret, submitted: false, selected: false }
    }

    /// What the field shows.
    pub fn shown(&self) -> String {
        if self.secret {
            "•".repeat(self.text.chars().count())
        } else {
            format!("{}{}", self.text, self.preedit)
        }
    }
}

impl Subline {
    /// Typed text goes to the focused shell field, or else to the focused app's text input.
    pub fn type_text(&mut self, commit: &str, preedit: &str) {
        match &mut self.field {
            Some(field) => {
                if field.selected && !(commit.is_empty() && preedit.is_empty()) {
                    field.text.clear();
                    field.selected = false;
                }
                field.text.push_str(commit);
                field.preedit = preedit.to_owned();
                self.request_redraw();
            }
            None => self.text_inputs.send(commit, preedit),
        }
    }

    /// Something takes typed text: a shell field, or an app's enabled text input.
    pub fn typing(&self) -> bool {
        self.field.is_some() || self.text_inputs.active().is_some()
    }

    /// Hangul composition applies: not into a secret field.
    pub fn composing(&self) -> bool {
        self.osk_hangul() && !self.field.as_ref().is_some_and(|f| f.secret)
    }

    /// A key pressed while a shell field is focused, from either keyboard. The field takes every
    /// key: there is no app behind it.
    pub fn field_key(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) {
        // TODO: cut, copy and paste (Ctrl+X/C/V) need the compositor to own and read the
        // clipboard (wl_data_device selection).
        if mods.ctrl && !mods.alt && sym.key_char().is_some_and(|c| c.eq_ignore_ascii_case(&'a')) {
            if let Some(field) = &mut self.field {
                field.selected = !field.secret && !field.text.is_empty();
            }
            self.request_redraw();
            return;
        }
        if self.compose_key(evdev, mods, sym) {
            return;
        }
        let Some(field) = &mut self.field else { return };
        if field.selected && evdev == code::BACKSPACE {
            field.text.clear();
            field.selected = false;
            self.request_redraw();
            return;
        }
        match evdev {
            code::BACKSPACE => {
                field.text.pop();
            }
            code::ENTER => field.submitted = true,
            _ if mods.ctrl || mods.alt || mods.logo => {}
            _ => {
                if let Some(c) = sym.key_char().filter(|c| !c.is_control()) {
                    if field.selected {
                        field.text.clear();
                        field.selected = false;
                    }
                    field.text.push(c);
                }
            }
        }
        self.request_redraw();
    }
}
