//! The shell's own text field (11장): the greeter's password, home's search. While one is
//! focused, the OSK and the physical keyboard (Hangul composition included) type into it
//! instead of an app's text input.

use std::io::{Read, Write};

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    reexports::calloop::channel,
    wayland::selection::data_device::{current_data_device_selection_userdata, request_data_device_client_selection, set_data_device_selection},
};
use subline_osk_layout::code;

use crate::state::Subline;

/// What a shell field is for, which says what Enter does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The greeter's: shown as dots, never composed or copied; Enter logs in.
    Password,
    /// Home's: Enter launches the first app found.
    Search,
}

#[derive(Debug)]
pub struct Field {
    pub purpose: Purpose,
    pub text: String,
    /// The syllable being composed, shown but not yet part of `text`.
    pub preedit: String,
    /// Enter was pressed, to act on once the keyboard is let go of: acting reaches back into it.
    submitted: bool,
    /// All of `text` is selected (Ctrl+A): what is typed next replaces it.
    pub selected: bool,
}

impl Field {
    pub fn new(purpose: Purpose) -> Self {
        Self { purpose, text: String::new(), preedit: String::new(), submitted: false, selected: false }
    }

    pub fn secret(&self) -> bool {
        self.purpose == Purpose::Password
    }

    /// What the field shows.
    pub fn shown(&self) -> String {
        if self.secret() {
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
        self.osk_hangul() && !self.field.as_ref().is_some_and(|f| f.secret())
    }

    /// A key pressed while a shell field is focused, from either keyboard. The field takes every
    /// key: there is no app behind it.
    pub fn field_key(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) {
        let ctrl = |c: char| mods.ctrl && !mods.alt && sym.key_char().is_some_and(|k| k.eq_ignore_ascii_case(&c));
        if ctrl('a') {
            if let Some(field) = &mut self.field {
                field.selected = !field.secret() && !field.text.is_empty();
            }
            self.request_redraw();
            return;
        }
        if ctrl('c') || ctrl('x') {
            self.field_copy(ctrl('x'));
            return;
        }
        if ctrl('v') {
            self.field_paste();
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

    /// Enter in a shell field, acted on after the key: the greeter logs in, home launches.
    pub fn field_submit_pending(&mut self) {
        let Some(field) = self.field.as_mut().filter(|f| f.submitted) else { return };
        field.submitted = false;
        match field.purpose {
            Purpose::Password => self.greeter_login(),
            Purpose::Search => self.home_submit(),
        }
    }

    /// The selected text to the clipboard (only all of it can be selected); a secret is never
    /// copied. With `cut`, out of the field too.
    fn field_copy(&mut self, cut: bool) {
        let Some(field) = &mut self.field else { return };
        if !field.selected || field.secret() {
            return;
        }
        let text = std::mem::take(&mut field.text);
        field.selected = false;
        if !cut {
            field.text.clone_from(&text);
            field.selected = true;
        }
        set_data_device_selection(&self.display_handle, &self.seat, TEXT_TYPES.iter().map(|t| t.to_string()).collect(), text);
        self.request_redraw();
    }

    /// The clipboard's text into the field, on one line: ours at once, an app's once it has
    /// written it through a pipe.
    fn field_paste(&mut self) {
        if let Some(text) = current_data_device_selection_userdata(&self.seat).map(|t| t.clone()) {
            self.field_insert(&text);
            return;
        }
        let Ok((read, write)) = std::io::pipe() else { return };
        let requested = TEXT_TYPES.iter().any(|t| request_data_device_client_selection(&self.seat, t.to_string(), write.try_clone().unwrap().into()).is_ok());
        drop(write);
        if !requested {
            return;
        }
        let (tx, rx) = channel::channel::<String>();
        let _ = self.loop_handle.insert_source(rx, |event, _, state| {
            if let channel::Event::Msg(text) = event {
                state.field_insert(&text);
            }
        });
        std::thread::spawn(move || {
            let mut text = String::new();
            let mut limited = read.take(64 * 1024);
            if limited.read_to_string(&mut text).is_ok() {
                let _ = tx.send(text);
            }
        });
    }

    fn field_insert(&mut self, text: &str) {
        self.compose_flush();
        let Some(field) = &mut self.field else { return };
        let line = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        if field.selected {
            field.text.clear();
            field.selected = false;
        }
        field.text.push_str(&line);
        self.request_redraw();
    }
}

/// What a text selection is offered as, the usual names first.
const TEXT_TYPES: [&str; 5] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "TEXT", "STRING"];

/// Writes the shell's own selection to an app that asked for it, off the event loop.
pub fn send_selection(text: String, fd: std::os::fd::OwnedFd) {
    std::thread::spawn(move || {
        let _ = std::fs::File::from(fd).write_all(text.as_bytes());
    });
}
