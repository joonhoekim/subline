//! Where subline's files are, writing them whole, and noticing when they change: shared by the
//! compositor and the settings app.

use std::{
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

fn base(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(fallback)
    })
}

/// `$XDG_CONFIG_HOME/subline`.
pub fn config_dir() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config").join("subline")
}

/// `$XDG_DATA_HOME/subline`.
pub fn data_dir() -> PathBuf {
    base("XDG_DATA_HOME", ".local/share").join("subline")
}

/// `$XDG_STATE_HOME/subline`.
pub fn state_dir() -> PathBuf {
    base("XDG_STATE_HOME", ".local/state").join("subline")
}

/// The settings file.
pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

/// The displays' arrangements, kept apart from the settings.
pub fn displays_path() -> PathBuf {
    config_dir().join("displays.toml")
}

/// The file's text; a file that is not there is empty.
pub fn read_or_empty(path: &Path) -> io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

/// Writes `text` whole to a file beside it and renames it into place, so no reader sees half a
/// file. A symlink stays and its target is replaced, made if it is not there yet (a target in a
/// read-only store fails). The old file's permissions are kept.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    let path = resolve(path);
    let dir = path.parent().ok_or_else(|| io::Error::other("no directory"))?;
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().ok_or_else(|| io::Error::other("no file name"))?.to_string_lossy();
    let temporary = dir.join(format!(".{name}.{}.subline", std::process::id()));
    let written = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        if let Ok(old) = std::fs::metadata(&path) {
            file.set_permissions(old.permissions())?;
        }
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temporary, &path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written?;
    if let Ok(dir) = std::fs::File::open(dir) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// The file `path` names through any symlinks, including a last one pointing at nothing yet.
fn resolve(path: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    let mut path = path.to_owned();
    for _ in 0..40 {
        let Ok(target) = std::fs::read_link(&path) else { break };
        path = match path.parent() {
            Some(dir) => dir.join(target),
            None => target,
        };
    }
    path
}

/// What a file is now, through any symlinks: a home-manager switch swaps the link for one to
/// another store file, whose mtime is 1 like the old one's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    target: PathBuf,
    inode: u64,
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    /// None when there is no file.
    pub fn of(path: &Path) -> Option<Self> {
        let target = std::fs::canonicalize(path).ok()?;
        let meta = std::fs::metadata(&target).ok()?;
        Some(Self { target, inode: meta.ino(), modified: meta.modified().ok(), len: meta.len() })
    }
}

/// A file looked at now and then.
#[derive(Debug, Clone)]
pub struct Watch {
    pub path: PathBuf,
    seen: Option<Stamp>,
}

impl Watch {
    /// Takes the file as it is now as seen.
    pub fn new(path: PathBuf) -> Self {
        let seen = Stamp::of(&path);
        Self { path, seen }
    }

    /// Whether the file is not as it was last seen; it is seen as it is now.
    pub fn changed(&mut self) -> bool {
        let now = Stamp::of(&self.path);
        if now == self.seen {
            return false;
        }
        self.seen = now;
        true
    }

    /// After a write of one's own, which is not to be read back as a change.
    pub fn seen_now(&mut self) {
        self.seen = Stamp::of(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("subline-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn set_mtime(path: &Path, secs: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
    }

    #[test]
    fn a_swapped_symlink_is_a_change_though_mtimes_are_the_same() {
        let dir = dir("swap");
        let store = dir.join("store");
        std::fs::create_dir_all(&store).unwrap();
        let (a, b) = (store.join("a-config.toml"), store.join("b-config.toml"));
        std::fs::write(&a, "x = 1\n").unwrap();
        std::fs::write(&b, "x = 2\n").unwrap();
        set_mtime(&a, 1);
        set_mtime(&b, 1);
        let link = dir.join("config.toml");
        std::os::unix::fs::symlink(&a, &link).unwrap();
        let mut watch = Watch::new(link.clone());
        assert!(!watch.changed());
        let next = dir.join("config.toml.new");
        std::os::unix::fs::symlink(&b, &next).unwrap();
        std::fs::rename(&next, &link).unwrap();
        assert!(watch.changed(), "the link points elsewhere");
        assert!(!watch.changed(), "seen once");
        std::fs::remove_file(&link).unwrap();
        assert!(watch.changed(), "gone");
        assert!(!watch.changed());
        std::fs::write(&link, "x = 3\n").unwrap();
        assert!(watch.changed(), "back");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rewrite_with_the_same_mtime_is_a_change() {
        let dir = dir("rewrite");
        let path = dir.join("config.toml");
        std::fs::write(&path, "x = 1\n").unwrap();
        set_mtime(&path, 5);
        let mut watch = Watch::new(path.clone());
        write_atomic(&path, "x = 10\n").unwrap();
        set_mtime(&path, 5);
        assert!(watch.changed(), "another file under the name");
        write_atomic(&path, "x = 11\n").unwrap();
        watch.seen_now();
        assert!(!watch.changed(), "our own write");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_keeps_a_symlink_and_leaves_no_temporary() {
        let dir = dir("write");
        let real = dir.join("dotfiles/config.toml");
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, "old\n").unwrap();
        let link = dir.join("config.toml");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, "new\n").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new\n");
        let fresh = dir.join("sub/displays.toml");
        write_atomic(&fresh, "a\n").unwrap();
        assert_eq!(read_or_empty(&fresh).unwrap(), "a\n");
        assert_eq!(read_or_empty(&dir.join("none")).unwrap(), "");
        let names = |d: &Path| std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert!(names(real.parent().unwrap()).iter().all(|n| !n.starts_with('.')));
        assert!(names(&dir.join("sub")).iter().all(|n| !n.starts_with('.')));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_through_a_dangling_symlink_makes_its_target() {
        let dir = dir("dangling");
        std::fs::create_dir_all(dir.join("dotfiles")).unwrap();
        let link = dir.join("config.toml");
        std::os::unix::fs::symlink("dotfiles/config.toml", &link).unwrap();
        write_atomic(&link, "new\n").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(dir.join("dotfiles/config.toml")).unwrap(), "new\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_keeps_the_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = dir("mode");
        let path = dir.join("config.toml");
        std::fs::write(&path, "old\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_atomic(&path, "new\n").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
