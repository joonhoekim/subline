//! The shell's own text field (greeter password, home search); while focused it takes typing
//! instead of an app's text input.

use std::io::{Read, Write};

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    wayland::selection::data_device::{
        current_data_device_selection_userdata, request_data_device_client_selection,
        set_data_device_selection,
    },
};
use subline_osk_layout::code;

use crate::state::Subline;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The greeter's: shown as dots, never composed or copied; Enter logs in.
    Password,
    Search,
    /// A Wi-Fi network's, on the card that joins it: secret as the greeter's; Enter joins.
    WifiPassword,
    /// The name of a Wi-Fi network that does not tell it, on the same card.
    WifiName,
    /// The clipboard panel's: what is typed in it narrows the history.
    Filter,
}

#[derive(Debug)]
pub struct Field {
    pub purpose: Purpose,
    pub text: String,
    pub preedit: String,
    /// Enter was pressed, to act on once the keyboard is let go of: acting reaches back into it.
    submitted: bool,
    /// All of `text` is selected (Ctrl+A): what is typed next replaces it.
    pub selected: bool,
}

impl Field {
    pub fn new(purpose: Purpose) -> Self {
        Self {
            purpose,
            text: String::new(),
            preedit: String::new(),
            submitted: false,
            selected: false,
        }
    }

    pub fn secret(&self) -> bool {
        matches!(self.purpose, Purpose::Password | Purpose::WifiPassword)
    }
}

impl Subline {
    pub fn type_text(&mut self, commit: &str, preedit: &str) {
        // Locked, typing is the lock's or nobody's: never an app's behind it.
        if self.lock.locked() {
            if self.lock_typing() {
                self.lock_type(commit);
            }
            return;
        }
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

    pub fn typing(&self) -> bool {
        if self.lock.locked() {
            return self.lock_typing();
        }
        self.field.is_some() || self.text_inputs.active().is_some()
    }

    pub fn composing(&self) -> bool {
        self.osk_hangul() && !self.lock.locked() && !self.field.as_ref().is_some_and(|f| f.secret())
    }

    /// The field takes every key: there is no app behind it.
    pub fn field_key(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) {
        let ctrl = |c: char| {
            mods.ctrl && !mods.alt && sym.key_char().is_some_and(|k| k.eq_ignore_ascii_case(&c))
        };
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

    pub fn field_submit_pending(&mut self) {
        let Some(field) = self.field.as_mut().filter(|f| f.submitted) else {
            return;
        };
        field.submitted = false;
        match field.purpose {
            Purpose::Password => self.greeter_login(),
            Purpose::Search => self.home_submit(),
            Purpose::WifiPassword | Purpose::WifiName => self.join_submit(),
            Purpose::Filter => {}
        }
    }

    /// Only all of the text can be selected; a secret is never copied.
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
        self.clipboard_set(text);
        self.request_redraw();
    }

    /// The shell owns the clipboard, holding `text`.
    pub fn clipboard_set(&mut self, text: String) {
        set_data_device_selection(
            &self.display_handle,
            &self.seat,
            TEXT_TYPES.iter().map(|t| t.to_string()).collect(),
            ShellSelection::Text(text),
        );
    }

    /// The shell owns the clipboard, holding a picture.
    pub fn clipboard_set_png(&mut self, png: std::sync::Arc<Vec<u8>>) {
        set_data_device_selection(
            &self.display_handle,
            &self.seat,
            vec!["image/png".to_owned()],
            ShellSelection::Png(png),
        );
    }

    /// On one line: ours at once, an app's once it has written it through a pipe.
    fn field_paste(&mut self) {
        match current_data_device_selection_userdata(&self.seat).map(|t| t.clone()) {
            Some(ShellSelection::Text(text)) => return self.field_insert(&text),
            Some(ShellSelection::Png(_)) => return,
            None => {}
        }
        let Ok((read, write)) = std::io::pipe() else {
            return;
        };
        let requested = TEXT_TYPES.iter().any(|t| {
            request_data_device_client_selection(
                &self.seat,
                t.to_string(),
                write.try_clone().unwrap().into(),
            )
            .is_ok()
        });
        drop(write);
        if !requested {
            return;
        }
        let tx = crate::state::to_loop(&self.loop_handle, |state, text: String| {
            state.field_insert(&text);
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
        let line = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if field.selected {
            field.text.clear();
            field.selected = false;
        }
        field.text.push_str(&line);
        self.request_redraw();
    }
}

const TEXT_TYPES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "TEXT",
    "STRING",
];

/// What the shell holds on the clipboard.
#[derive(Debug, Clone)]
pub enum ShellSelection {
    Text(String),
    Png(std::sync::Arc<Vec<u8>>),
}

pub fn send_selection(held: ShellSelection, fd: std::os::fd::OwnedFd) {
    std::thread::spawn(move || {
        let bytes: &[u8] = match &held {
            ShellSelection::Text(text) => text.as_bytes(),
            ShellSelection::Png(png) => png,
        };
        let _ = std::fs::File::from(fd).write_all(bytes);
    });
}
