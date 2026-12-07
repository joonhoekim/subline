//! A socket clients find by a path. A restart passes it on listening, so the file stays the
//! one it was (a container that mounted it still reaches the compositor) and whoever connects
//! meanwhile waits for the new image instead of being refused.

use std::{
    ffi::OsStr,
    fs::File,
    io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::{
            fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
            net::UnixListener,
        },
    },
    path::{Path, PathBuf},
};

use smithay::reexports::{
    calloop::{Interest, Mode, generic::Generic},
    rustix::fs::{FlockOperation, flock},
};

/// The file a path names: device and inode.
type FileId = (u64, u64);

pub struct Listening {
    listener: UnixListener,
    /// Held while this listens: no other compositor takes the Wayland display's name.
    lock: Option<File>,
    path: PathBuf,
    file: FileId,
    /// A restart passes it on: the files stay.
    kept: bool,
    /// It is the socket the image before passed on.
    pub passed: bool,
}

/// A listening socket on its way to the image after this one.
pub struct Kept {
    pub fd: OwnedFd,
    /// Held up to the exec, so nobody takes the name while the rest is dropped.
    pub lock: Option<File>,
    pub path: PathBuf,
    pub file: FileId,
}

/// A listening socket the image before passed on, and the file it was bound to.
pub struct Passed {
    pub fd: OwnedFd,
    pub file: FileId,
}

impl Listening {
    /// The Wayland display `name` in the runtime directory, with `passed` if that is it.
    pub fn display_named(name: &str, passed: Option<Passed>) -> io::Result<Self> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
        let path = dir.join(name);
        let lock = lock(&path.with_extension("lock"))?;
        let adopted = passed.and_then(|passed| adopted(passed, &path, &path));
        let passed = adopted.is_some();
        let (listener, file) = match adopted {
            Some(adopted) => adopted,
            None => {
                if path.try_exists()? {
                    std::fs::remove_file(&path)?;
                }
                let listener = UnixListener::bind(&path)?;
                (listener, file_id(&path)?)
            }
        };
        Self::new(listener, Some(lock), path, file, passed)
    }

    /// The first free Wayland display, `wayland-1` on. Not `wayland-0`, which clients that
    /// are told no name take.
    pub fn display_auto() -> io::Result<Self> {
        for n in 1..33 {
            match Self::display_named(&format!("wayland-{n}"), None) {
                Err(err) if err.kind() == io::ErrorKind::AddrInUse => {}
                other => return other,
            }
        }
        Err(io::ErrorKind::AddrInUse.into())
    }

    /// A socket at `path`, with `passed` if that is it.
    pub fn at(path: PathBuf, passed: Option<Passed>) -> io::Result<Self> {
        // Bound under another name and renamed once listening: whoever sees the name can
        // connect.
        let bound = path.with_file_name(format!(
            ".{}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        let adopted = passed.and_then(|passed| adopted(passed, &path, &bound));
        let passed = adopted.is_some();
        let (listener, file) = match adopted {
            Some(adopted) => adopted,
            None => {
                let _ = std::fs::remove_file(&bound);
                let listener = UnixListener::bind(&bound)?;
                std::fs::rename(&bound, &path)?;
                (listener, file_id(&path)?)
            }
        };
        Self::new(listener, None, path, file, passed)
    }

    fn new(
        listener: UnixListener,
        lock: Option<File>,
        path: PathBuf,
        file: FileId,
        passed: bool,
    ) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            lock,
            path,
            file,
            kept: false,
            passed,
        })
    }

    pub fn name(&self) -> &OsStr {
        self.path.file_name().unwrap_or_default()
    }

    /// The event loop's source: readable when someone connects. `accept` until it would block.
    pub fn source(&self) -> io::Result<Generic<UnixListener>> {
        Ok(Generic::new(
            self.listener.try_clone()?,
            Interest::READ,
            Mode::Level,
        ))
    }

    /// Stops owning the socket without removing its file: the image after this one listens on.
    pub fn keep(mut self) -> Option<Kept> {
        let fd = self.listener.try_clone().ok()?.into();
        self.kept = true;
        Some(Kept {
            fd,
            lock: self.lock.take(),
            path: self.path.clone(),
            file: self.file,
        })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        let _ = std::fs::remove_file(&self.path);
        if self.lock.is_some() {
            let _ = std::fs::remove_file(self.path.with_extension("lock"));
        }
    }
}

/// The lock file at `path` held, or `AddrInUse` when another compositor holds it.
fn lock(path: &Path) -> io::Result<File> {
    loop {
        let lock = File::options()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .mode(0o660)
            .open(path)?;
        if flock(&lock, FlockOperation::NonBlockingLockExclusive).is_err() {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        // Whoever held it may have removed the file between the open and the lock: then this
        // is a lock on a file nobody else will find.
        let held = lock.metadata()?;
        match std::fs::metadata(path) {
            Ok(there) if (there.dev(), there.ino()) == (held.dev(), held.ino()) => return Ok(lock),
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
}

fn file_id(path: &Path) -> io::Result<FileId> {
    let meta = std::fs::symlink_metadata(path)?;
    Ok((meta.dev(), meta.ino()))
}

/// `passed` as the listener at `path`, if it listens, was bound as `bound` and the file at
/// `path` is still the one it was bound to. Otherwise it is closed, and the path is free to bind.
fn adopted(passed: Passed, path: &Path, bound: &Path) -> Option<(UnixListener, FileId)> {
    let listener = UnixListener::from(passed.fd);
    let listens = accepting(&listener);
    let bound = listener
        .local_addr()
        .ok()
        .is_some_and(|addr| addr.as_pathname() == Some(bound));
    let there = std::fs::symlink_metadata(path)
        .ok()
        .filter(|meta| meta.file_type().is_socket())
        .map(|meta| (meta.dev(), meta.ino()));
    if !listens || !bound || there != Some(passed.file) {
        return None;
    }
    // The newest socket is the one a shell outside the session takes.
    if let Ok(path) = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()) {
        // Safety: a valid path; null times mean now.
        unsafe { libc::utimensat(libc::AT_FDCWD, path.as_ptr(), std::ptr::null(), 0) };
    }
    Some((listener, passed.file))
}

fn accepting(listener: &UnixListener) -> bool {
    let mut value: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // Safety: `value` and `len` are valid for the option's size.
    let got = unsafe {
        libc::getsockopt(
            listener.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_ACCEPTCONN,
            (&raw mut value).cast(),
            &raw mut len,
        )
    };
    got == 0 && value != 0
}
