//! Where the engines keep what they learn: one directory with one writer, whom a lock names.

use std::ffi::{CString, OsStr};
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{Error, ErrorKind};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LOCK: &str = "lock";
const TEMPORARY: &str = "subline-ime";

/// The engines' own directories in it: all there is to delete.
pub const MOZC: &str = "mozc";
pub const RIME: &str = "rime";
const LEARNED: [&str; 2] = [MOZC, RIME];

/// A helper that was just let go of, or killed, is gone by then. Any other is another session's.
const PATIENCE: Duration = Duration::from_secs(1);
const FORGET_PATIENCE: Duration = Duration::from_secs(4);

#[derive(Debug)]
pub struct Profile {
    dir: PathBuf,
    lock: File,
    temporary: bool,
}

impl Profile {
    /// The user's own; while another session has it, or it cannot be trusted, a temporary one.
    pub fn open() -> std::io::Result<Profile> {
        match Profile::own(PATIENCE) {
            Ok(profile) => Ok(profile),
            Err(_) => Profile::temporary(),
        }
    }

    fn own(patience: Duration) -> std::io::Result<Profile> {
        let dir = home()?;
        private_dir(&dir)?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dir.join(LOCK))?;
        let until = Instant::now() + patience;
        while let Err(taken) = lock.try_lock() {
            if Instant::now() >= until {
                return Err(taken.into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(Profile {
            dir,
            lock,
            temporary: false,
        })
    }

    /// One nobody else reads, gone with this process. Nothing is learned in it.
    pub fn temporary() -> std::io::Result<Profile> {
        let parent = ["XDG_RUNTIME_DIR", "TMPDIR"]
            .iter()
            .find_map(|name| std::env::var_os(name).filter(|dir| Path::new(dir).is_dir()))
            .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
        // Safety: a system call without arguments.
        let parent = parent.join(format!("{TEMPORARY}-{}", unsafe { libc::geteuid() }));
        private_dir(&parent)?;
        sweep(&parent);
        let name = parent.join("XXXXXX");
        let name = CString::new(name.into_os_string().into_vec())?.into_raw();
        // Safety: mkdtemp writes over the X in place, and the string goes back to its owner.
        let (made, name) = unsafe {
            let made = !libc::mkdtemp(name).is_null();
            (made, CString::from_raw(name))
        };
        if !made {
            return Err(Error::last_os_error());
        }
        let dir = PathBuf::from(OsStr::from_bytes(name.as_bytes()));
        // Locked before it has its name, so that nobody sweeps it.
        let lock = File::create(dir.join("new"))?;
        lock.lock()?;
        std::fs::rename(dir.join("new"), dir.join(LOCK))?;
        Ok(Profile {
            dir,
            lock,
            temporary: true,
        })
    }

    pub fn learns(&self) -> bool {
        !self.temporary
    }

    /// The directory that holds the engines' own.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// An engine's own directory.
    pub fn engine_dir(&self, engine: &str) -> std::io::Result<PathBuf> {
        let dir = self.dir.join(engine);
        private_dir(&dir)?;
        Ok(dir)
    }

    /// For a child that writes here too: with this open, it holds the lock as long as it lives.
    pub fn lock_fd(&self) -> i32 {
        self.lock.as_raw_fd()
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        if self.temporary {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// Deletes all that was learned.
pub fn forget() -> Result<(), String> {
    let failed = |error: Error| format!("cannot delete what was learned: {error}");
    let dir = home().map_err(failed)?;
    if !dir.exists() {
        return Ok(());
    }
    let profile = Profile::own(FORGET_PATIENCE).map_err(|error| match error.kind() {
        ErrorKind::WouldBlock => "busy: another session is using it".to_string(),
        _ => failed(error),
    })?;
    for name in LEARNED {
        let path = profile.dir().join(name);
        let gone = match std::fs::symlink_metadata(&path) {
            Ok(found) if found.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        };
        gone.map_err(failed)?;
    }
    Ok(())
}

fn home() -> std::io::Result<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_DATA_HOME")
        .or_else(|| Some(absolute("HOME")?.join(".local/share")))
        .map(|data| data.join("subline/ime"))
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "no home directory"))
}

/// Makes `dir` ours alone, or fails where it is someone else's or a link.
fn private_dir(dir: &Path) -> std::io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let found = std::fs::symlink_metadata(dir)?;
    // Safety: a system call without arguments.
    let me = unsafe { libc::geteuid() };
    if !found.is_dir() || found.uid() != me {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "the directory is not this user's",
        ));
    }
    if found.mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Removes the temporary profiles of helpers that were killed.
fn sweep(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let lock = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(entry.path().join(LOCK));
        if let Ok(lock) = lock
            && lock.try_lock().is_ok()
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}
