//! The shell's own text field (greeter password, home search); while focused it takes typing
//! instead of an app's text input. The greeter's password is typed into a `Secret`, as the
//! lock's: it is never a `String`, copied or pasted into.

use std::io::{Read, Write};

use smithay::{
    input::keyboard::{Keysym, ModifiersState},
    wayland::selection::data_device::{
        current_data_device_selection_userdata, request_data_device_client_selection,
        set_data_device_selection,
    },
};
use subline_osk_layout::code;

use crate::{lock::Secret, state::Subline};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The greeter's: shown as dots, never composed, copied or pasted into; Enter logs in.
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
    typed: Typed,
    pub preedit: String,
    /// Enter was pressed, to act on once the keyboard is let go of: acting reaches back into it.
    submitted: bool,
    /// All of `text` is selected (Ctrl+A): what is typed next replaces it.
    pub selected: bool,
}

#[derive(Debug)]
enum Typed {
    Text(String),
    Secret(Secret),
}

impl Field {
    pub fn new(purpose: Purpose) -> Self {
        Self::holding(purpose, String::new())
    }

    /// With `text` typed already; the greeter's password starts empty.
    pub fn holding(purpose: Purpose, text: String) -> Self {
        let typed = match purpose {
            Purpose::Password => Typed::Secret(Secret::default()),
            Purpose::Search | Purpose::WifiPassword | Purpose::WifiName | Purpose::Filter => {
                Typed::Text(text)
            }
        };
        Self {
            purpose,
            typed,
            preedit: String::new(),
            submitted: false,
            selected: false,
        }
    }

    pub fn secret(&self) -> bool {
        matches!(self.purpose, Purpose::Password | Purpose::WifiPassword)
    }

    /// What is typed, the letter being composed too; nothing for the greeter's password.
    pub fn shown(&self) -> String {
        match &self.typed {
            Typed::Text(text) => format!("{text}{}", self.preedit),
            Typed::Secret(_) => String::new(),
        }
    }

    pub fn chars(&self) -> usize {
        match &self.typed {
            Typed::Text(text) => text.chars().count(),
            Typed::Secret(secret) => secret.chars(),
        }
    }

    pub fn password(&self) -> Option<&Secret> {
        match &self.typed {
            Typed::Text(_) => None,
            Typed::Secret(secret) => Some(secret),
        }
    }

    pub fn clear(&mut self) {
        self.selected = false;
        match &mut self.typed {
            Typed::Text(text) => text.clear(),
            Typed::Secret(secret) => secret.clear(),
        }
    }

    /// Typed at the end, over all of it while it is selected.
    fn push(&mut self, typed: &str) {
        if self.selected && !typed.is_empty() {
            self.clear();
        }
        match &mut self.typed {
            Typed::Text(text) => text.push_str(typed),
            Typed::Secret(secret) => {
                secret.push(typed);
            }
        }
    }

    fn backspace(&mut self) {
        if self.selected {
            return self.clear();
        }
        match &mut self.typed {
            Typed::Text(text) => {
                text.pop();
            }
            Typed::Secret(secret) => secret.pop(),
        }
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
                if field.selected && !preedit.is_empty() {
                    field.clear();
                }
                field.push(commit);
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
                field.selected = !field.secret() && field.chars() > 0;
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
        match evdev {
            code::BACKSPACE => field.backspace(),
            code::ENTER => field.submitted = true,
            _ if mods.ctrl || mods.alt || mods.logo => {}
            _ => {
                if let Some(c) = sym.key_char().filter(|c| !c.is_control()) {
                    let mut buf = [0u8; 4];
                    field.push(c.encode_utf8(&mut buf));
                    buf.fill(0);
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
        let Typed::Text(text) = &mut field.typed else {
            return;
        };
        let text = if cut {
            field.selected = false;
            std::mem::take(text)
        } else {
            text.clone()
        };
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

    /// The shell owns the clipboard, holding files: as URIs for file managers and, for one
    /// picture, as the picture itself.
    pub fn clipboard_set_files(&mut self, paths: Vec<std::path::PathBuf>) {
        let mut mimes = vec![URI_LIST.to_owned(), GNOME_FILES.to_owned()];
        if let [path] = paths.as_slice()
            && let Some(mime) = picture_mime(path)
        {
            mimes.push(mime.to_owned());
        }
        set_data_device_selection(
            &self.display_handle,
            &self.seat,
            mimes,
            ShellSelection::Files(paths),
        );
    }

    /// On one line: ours at once, an app's once it has written it through a pipe.
    fn field_paste(&mut self) {
        if self.field.as_ref().is_none_or(|f| f.password().is_some()) {
            return;
        }
        match current_data_device_selection_userdata(&self.seat).map(|t| t.clone()) {
            Some(ShellSelection::Text(text)) => return self.field_insert(&text),
            Some(ShellSelection::Png(_) | ShellSelection::Files(_)) => return,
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
        let Some(field) = self.field.as_mut().filter(|f| f.password().is_none()) else {
            return;
        };
        let line = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if field.selected {
            field.clear();
        }
        field.push(&line);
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

const URI_LIST: &str = "text/uri-list";
/// What Nautilus and the file managers that follow it paste files from.
const GNOME_FILES: &str = "x-special/gnome-copied-files";

/// A picture's own type, offered with the file: an app that takes pictures pastes it.
fn picture_mime(path: &std::path::Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    Some(crate::providers::files::mime_of(name)).filter(|m| m.starts_with("image/"))
}

/// What the shell holds on the clipboard.
#[derive(Debug, Clone)]
pub enum ShellSelection {
    Text(String),
    Png(std::sync::Arc<Vec<u8>>),
    Files(Vec<std::path::PathBuf>),
}

/// `held` as `mime`, written on a thread of its own: a file's bytes are read there.
pub fn send_selection(held: ShellSelection, mime: String, fd: std::os::fd::OwnedFd) {
    std::thread::spawn(move || {
        let mut out = std::fs::File::from(fd);
        let _ = match held {
            ShellSelection::Text(text) => out.write_all(text.as_bytes()),
            ShellSelection::Png(png) => out.write_all(&png),
            ShellSelection::Files(paths) => files_as(&paths, &mime, &mut out),
        };
    });
}

/// Files as `mime`: their URIs a line each, Nautilus's copy, or one picture's bytes copied from
/// the file as it is opened (a regular file only: a pipe put in its place may never end).
fn files_as(
    paths: &[std::path::PathBuf],
    mime: &str,
    out: &mut std::fs::File,
) -> std::io::Result<()> {
    let uris = paths.iter().map(|p| crate::picture::file_url(p));
    match mime {
        URI_LIST => out.write_all(uris.map(|u| u + "\r\n").collect::<String>().as_bytes()),
        GNOME_FILES => out.write_all(
            std::iter::once("copy".to_owned())
                .chain(uris)
                .collect::<Vec<_>>()
                .join("\n")
                .as_bytes(),
        ),
        _ => match paths {
            [path] if picture_mime(path) == Some(mime) => {
                // Not held up by a pipe while it is opened; a regular file reads as ever.
                let mut file = std::os::unix::fs::OpenOptionsExt::custom_flags(
                    std::fs::OpenOptions::new().read(true),
                    libc::O_NONBLOCK,
                )
                .open(path)?;
                if !file.metadata()?.is_file() {
                    return Err(std::io::ErrorKind::InvalidInput.into());
                }
                std::io::copy(&mut file, out).map(|_| ())
            }
            _ => Ok(()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{Field, Purpose};

    #[test]
    fn the_greeters_password_is_typed_into_a_secret_and_no_string() {
        let mut field = Field::new(Purpose::Password);
        field.push("pw");
        field.push("ü");
        field.backspace();
        assert_eq!(field.password().map(|s| s.bytes()), Some(&b"pw"[..]));
        assert_eq!(field.chars(), 2);
        assert_eq!(field.shown(), "", "none of it to show");
        assert!(
            !format!("{field:?}").contains("pw"),
            "nor to log: {field:?}"
        );
        field.clear();
        assert_eq!(field.password().map(|s| s.bytes()), Some(&b""[..]));

        let mut search = Field::holding(Purpose::Search, "p".into());
        search.push("w");
        assert!(search.password().is_none());
        assert_eq!(search.shown(), "pw");
    }
}
