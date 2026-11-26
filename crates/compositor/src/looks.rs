//! Which look the shell is drawn in: `appearance.look`, a built-in one or a file of one's own read
//! again whenever it changes. An unknown name or a broken file draws the default, with one warning.
//! A session leaves its look where the login screen finds it, which draws the picked user's.

use std::{
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use subline_config::{
    file::Chosen,
    look_file::{self, FOLDER},
};
use subline_look::{
    self as look, Look,
    file::{parse, with_tunes},
};

use crate::state::Subline;

#[derive(Default)]
pub struct Looks {
    chosen: Chosen,
    /// What `appearance.look` draws, untuned.
    own: Option<Look>,
    /// Its tunes as `[look.<name>]` turns them.
    tunes: Vec<(String, f64)>,
    /// Where the session leaves its look for the login screen; none but in a session.
    pub share: Option<PathBuf>,
}

/// Where sessions leave their looks and accents, files for each user: written by its user only,
/// in a directory everyone may write in and no one may take another's file from (sticky).
pub fn shared_dir() -> PathBuf {
    std::env::var_os("SUBLINE_SHARED_LOOKS")
        .filter(|v| !v.is_empty())
        .map_or_else(|| PathBuf::from("/var/lib/subline/looks"), PathBuf::from)
}

fn shared_file(dir: &Path, user: &str, kind: &str) -> Option<PathBuf> {
    (!user.is_empty()
        && user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        && !user.starts_with('.'))
    .then(|| dir.join(format!("{user}.{kind}")))
}

/// The look user `user`'s session left, in their accent, if it is theirs and whole.
pub fn shared(user: &str) -> Option<Look> {
    let (dir, uid) = (shared_dir(), uid_of(user)?);
    let look = parse(&shared_in(&dir, user, uid, "toml")?)
        .map_err(|why| tracing::warn!(user, why, "a shared look"))
        .ok()?;
    Some(
        match shared_in(&dir, user, uid, "accent")
            .as_deref()
            .and_then(hex)
        {
            Some(accent) => look.with_accent(accent),
            None => look,
        },
    )
}

fn hex(text: &str) -> Option<[u8; 3]> {
    let hex = text
        .trim()
        .strip_prefix('#')
        .filter(|h| h.len() == 6 && h.is_ascii())?;
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// The text of user `user`'s shared file `kind`, if it is theirs.
fn shared_in(dir: &Path, user: &str, uid: u32, kind: &str) -> Option<String> {
    let path = shared_file(dir, user, kind)?;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.uid() != uid || meta.len() > FOLDER.max_bytes {
        tracing::warn!(path = %path.display(), "a shared look not its user's own: not drawn");
        return None;
    }
    let mut text = String::new();
    std::io::Read::read_to_string(&mut file, &mut text).ok()?;
    Some(text)
}

/// Writes `text` as `user`'s shared file `kind` unless it is that already: a file of one's own
/// renamed into place, so nothing planted there is followed or written through.
fn share_in(dir: &Path, user: &str, kind: &str, text: &str) -> std::io::Result<()> {
    let path =
        shared_file(dir, user, kind).ok_or_else(|| std::io::Error::other("not a user's name"))?;
    if std::fs::read_to_string(&path).is_ok_and(|now| now == text) {
        return Ok(());
    }
    let temporary = dir.join(format!(".{user}.{kind}.{}", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(&temporary)?;
        file.write_all(text.as_bytes())?;
        std::fs::rename(&temporary, &path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

fn uid_of(user: &str) -> Option<u32> {
    let name = std::ffi::CString::new(user).ok()?;
    // Safety: the greeter is single-threaded and reads the entry before anything else asks.
    let pw = unsafe { libc::getpwnam(name.as_ptr()) };
    (!pw.is_null()).then(|| unsafe { (*pw).pw_uid })
}

fn own_name() -> Option<String> {
    // Safety: as in uid_of.
    let pw = unsafe { libc::getpwuid(libc::getuid()) };
    (!pw.is_null()).then(|| {
        unsafe { std::ffi::CStr::from_ptr((*pw).pw_name) }
            .to_string_lossy()
            .into_owned()
    })
}

impl Looks {
    fn tuned(&self) -> Option<Look> {
        Some(
            self.own?
                .tuned(self.tunes.iter().map(|(n, v)| (n.as_str(), *v))),
        )
    }

    /// The look picked, read now.
    fn load(&mut self) -> Look {
        let built_in = look::built_in(self.chosen.name());
        let not_a_name = format!(
            "not a look: {} or a file's name of letters, digits, - and _",
            look::BUILT_IN.join(", ")
        );
        crate::settings::picked(
            &mut self.chosen,
            "appearance.look",
            built_in,
            look_file::load,
            &not_a_name,
            "drawn in the default look",
        )
        .unwrap_or_else(look::default)
    }
}

impl Subline {
    pub fn look_choose(&mut self) {
        let name = self.settings.text("appearance.look").to_owned();
        let tunes = self.settings.look_numbers(&name);
        let picked = self.looks.chosen.choose(&name, &FOLDER);
        if !picked && self.looks.tunes == tunes {
            return;
        }
        if picked {
            self.looks.own = Some(self.looks.load());
        }
        self.looks.tunes = tunes;
        self.look_follow();
        self.look_share();
    }

    /// A look file of one's own changed: drawn anew.
    pub fn look_poll(&mut self) {
        if !self.looks.chosen.changed() {
            return;
        }
        self.looks.own = Some(self.looks.load());
        self.look_follow();
        self.look_share();
    }

    /// Draws the look of the user the login screen has picked, or else its own.
    pub fn look_follow(&mut self) {
        let look = self
            .greeter
            .as_ref()
            .and_then(|g| g.look)
            .or_else(|| self.looks.tuned())
            .unwrap_or_else(look::default);
        let look = match look.glass {
            Some(glass) if !self.caps.shader => {
                tracing::info!(
                    fallback = glass.fallback,
                    "look: glass needs the GPU, drawn in its fallback"
                );
                look::built_in(glass.fallback).unwrap_or_else(look::default)
            }
            _ => look,
        };
        self.look_set(look);
    }

    /// Leaves the look `appearance.look` names for the login screen, a built-in one by its name
    /// and one's own file as it is (a broken one leaves the last whole one there), with its tunes
    /// written in, and the accent.
    pub fn look_share(&mut self) {
        let Some(dir) = &self.looks.share else { return };
        let name = self.looks.chosen.name();
        let look = match look::built_in(name) {
            Some(_) => Some(format!("base = \"{name}\"\n")),
            None => self
                .looks
                .chosen
                .path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .filter(|text| parse(text).is_ok()),
        };
        let look = match (look, self.looks.tuned()) {
            (Some(text), Some(tuned)) => with_tunes(&text, &tuned).ok(),
            (look, _) => look,
        };
        let [r, g, b] = self.settings.accent();
        let accent = Some(format!("#{r:02x}{g:02x}{b:02x}\n"));
        let Some(user) = own_name() else { return };
        for (kind, text) in [("toml", look), ("accent", accent)] {
            let Some(text) = text else { continue };
            if let Err(err) = share_in(dir, &user, kind, &text) {
                tracing::debug!(dir = %dir.display(), kind, %err, "not shared with the login screen");
            }
        }
    }

    fn look_set(&mut self, look: Look) {
        if look::set(look) {
            tracing::info!(base = look.base, "look");
            if self.paint.set_mono(look.parts.font == look::Font::Mono) {
                self.osk.baked.forget();
                self.home.forget_apps();
            }
            self.layouts_changed();
            self.request_redraw();
            self.accent_tell();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shared_look_is_its_users_own_and_whole() {
        let dir = std::env::temp_dir().join(format!("subline-looks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let me = unsafe { libc::getuid() };
        assert_eq!(
            shared_in(&dir, "someone", me, "toml"),
            None,
            "nothing left yet"
        );
        share_in(&dir, "someone", "toml", "base = \"segment\"\n").unwrap();
        assert_eq!(
            shared_in(&dir, "someone", me, "toml").as_deref(),
            Some("base = \"segment\"\n")
        );
        assert_eq!(
            shared_in(&dir, "someone", me + 1, "toml"),
            None,
            "a file another left for them"
        );
        share_in(&dir, "someone", "toml", "[parts]\nnumbers = \"dots\"\n").unwrap();
        assert_eq!(
            shared_in(&dir, "someone", me, "toml").as_deref(),
            Some("[parts]\nnumbers = \"dots\"\n"),
            "written over"
        );
        std::os::unix::fs::symlink(dir.join("someone.toml"), dir.join("linked.toml")).unwrap();
        assert_eq!(
            shared_in(&dir, "linked", me, "toml"),
            None,
            "a link is not followed"
        );
        assert!(
            shared_file(&dir, "../etc", "toml").is_none()
                && shared_file(&dir, ".hidden", "toml").is_none()
        );
        assert_eq!(
            (hex("#e01b24\n"), hex("e01b24"), hex("#e01b2")),
            (Some([0xe0, 0x1b, 0x24]), None, None)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
