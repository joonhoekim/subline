//! Which look the shell is drawn in: `appearance.look`, a built-in one or a file of one's own read
//! again whenever it changes. An unknown name or a broken file draws the default, with one warning.
//! A session leaves its look where the login screen finds it, which draws the picked user's.

use std::{
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use subline_config::file::Watch;
use subline_look::{self as look, Look, file as look_file};

use crate::state::Subline;

#[derive(Default)]
pub struct Looks {
    name: Option<String>,
    watch: Option<Watch>,
    warned: Option<String>,
    /// What `appearance.look` draws.
    own: Option<Look>,
    /// Where the session leaves its look for the login screen; none but in a session.
    pub share: Option<PathBuf>,
}

/// Where sessions leave their looks, one file for each user: written by its user only, in a
/// directory everyone may write in and no one may take another's file from (sticky).
pub fn shared_dir() -> PathBuf {
    std::env::var_os("SUBLINE_SHARED_LOOKS").filter(|v| !v.is_empty()).map_or_else(|| PathBuf::from("/var/lib/subline/looks"), PathBuf::from)
}

fn shared_file(dir: &Path, user: &str) -> Option<PathBuf> {
    (!user.is_empty() && user.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !user.starts_with('.')).then(|| dir.join(format!("{user}.toml")))
}

/// The look user `user`'s session left, if it is theirs and whole.
pub fn shared(user: &str) -> Option<Look> {
    shared_in(&shared_dir(), user, uid_of(user)?)
}

fn shared_in(dir: &Path, user: &str, uid: u32) -> Option<Look> {
    let path = shared_file(dir, user)?;
    let mut file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.uid() != uid || meta.len() > look_file::MAX_BYTES {
        tracing::warn!(path = %path.display(), "a shared look not its user's own: not drawn");
        return None;
    }
    let mut text = String::new();
    std::io::Read::read_to_string(&mut file, &mut text).ok()?;
    look_file::parse(&text).map_err(|why| tracing::warn!(path = %path.display(), why, "a shared look")).ok()
}

/// Writes `text` as `user`'s shared look unless it is that already: a file of one's own renamed
/// into place, so nothing planted there is followed or written through.
fn share_in(dir: &Path, user: &str, text: &str) -> std::io::Result<()> {
    let path = shared_file(dir, user).ok_or_else(|| std::io::Error::other("not a user's name"))?;
    if std::fs::read_to_string(&path).is_ok_and(|now| now == text) {
        return Ok(());
    }
    let temporary = dir.join(format!(".{user}.{}", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(&temporary)?;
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
    (!pw.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr((*pw).pw_name) }.to_string_lossy().into_owned())
}

impl Looks {
    /// The look `name` says, read now.
    fn load(&mut self, name: &str) -> Look {
        if let Some(look) = look::built_in(name) {
            self.warned = None;
            return look;
        }
        let result = match &self.watch {
            None => Err(format!("not a look: {} or a file's name of letters, digits, - and _", look::BUILT_IN.join(", "))),
            Some(watch) => look_file::load(&watch.path).map_err(|e| format!("{}: {e}", watch.path.display())),
        };
        match result {
            Ok(look) => {
                self.warned = None;
                look
            }
            Err(why) => {
                let warning = format!("{name}: {why}");
                if self.warned.as_ref() != Some(&warning) {
                    tracing::warn!(look = name, why, "appearance.look: drawn in the default look");
                    self.warned = Some(warning);
                }
                look::default()
            }
        }
    }
}

impl Subline {
    pub fn look_choose(&mut self) {
        let name = self.settings.text("appearance.look").to_owned();
        if self.looks.name.as_deref() == Some(name.as_str()) {
            return;
        }
        self.looks.watch = look_file::path(&name).map(Watch::new);
        self.looks.own = Some(self.looks.load(&name));
        self.looks.name = Some(name);
        self.look_follow();
        self.look_share();
    }

    /// A look file of one's own changed: drawn anew.
    pub fn look_poll(&mut self) {
        if !self.looks.watch.as_mut().is_some_and(Watch::changed) {
            return;
        }
        let name = self.looks.name.clone().unwrap_or_default();
        self.looks.own = Some(self.looks.load(&name));
        self.look_follow();
        self.look_share();
    }

    /// Draws the look of the user the login screen has picked, or else its own.
    pub fn look_follow(&mut self) {
        let look = self.greeter.as_ref().and_then(|g| g.look).or(self.looks.own).unwrap_or_else(look::default);
        self.look_set(look);
    }

    /// Leaves the look `appearance.look` names for the login screen: a built-in one by its name,
    /// one's own file as it is. A broken one leaves the last whole one there.
    pub fn look_share(&mut self) {
        let (Some(dir), Some(name)) = (&self.looks.share, &self.looks.name) else { return };
        let text = match look::built_in(name) {
            Some(_) => format!("base = \"{name}\"\n"),
            None => match self.looks.watch.as_ref().and_then(|w| std::fs::read_to_string(&w.path).ok()) {
                Some(text) if look_file::parse(&text).is_ok() => text,
                _ => return,
            },
        };
        let Some(user) = own_name() else { return };
        match share_in(dir, &user, &text) {
            Ok(()) => tracing::debug!(dir = %dir.display(), "look shared with the login screen"),
            Err(err) => tracing::debug!(dir = %dir.display(), %err, "look not shared with the login screen"),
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
        assert_eq!(shared_in(&dir, "someone", me), None, "nothing left yet");
        share_in(&dir, "someone", "base = \"segment\"\n").unwrap();
        assert_eq!(shared_in(&dir, "someone", me), look::built_in("segment"));
        assert_eq!(shared_in(&dir, "someone", me + 1), None, "a file another left for them");
        share_in(&dir, "someone", "[parts]\nnumbers = \"dots\"\n").unwrap();
        assert_eq!(shared_in(&dir, "someone", me).map(|l| l.parts.numbers), Some(look::Numbers::Dots), "written over");
        std::fs::write(dir.join("other.toml"), "[colors]\nlitt = 1\n").unwrap();
        assert_eq!(shared_in(&dir, "other", me), None, "broken");
        std::os::unix::fs::symlink(dir.join("someone.toml"), dir.join("linked.toml")).unwrap();
        assert_eq!(shared_in(&dir, "linked", me), None, "a link is not followed");
        assert!(shared_file(&dir, "../etc").is_none() && shared_file(&dir, ".hidden").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
