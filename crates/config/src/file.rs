//! Where subline's files are, writing them whole, and noticing when they change: shared by the
//! compositor and the settings app.

use std::{
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

fn base(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(fallback)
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
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("no directory"))?;
    std::fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("no file name"))?
        .to_string_lossy();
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
        let Ok(target) = std::fs::read_link(&path) else {
            break;
        };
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
        Some(Self {
            target,
            inode: meta.ino(),
            modified: meta.modified().ok(),
            len: meta.len(),
        })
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

/// Files of one's own of one kind: `<config>/<sub>/<name>.toml`, or `<config>/<sub>/<name>/<file>`
/// for a kind that comes with files of its own (a sound pack's sounds), named with letters,
/// digits, - and _ (so no name leads out of the folder) and not as a built-in one is, read whole
/// up to a size.
#[derive(Debug, Clone, Copy)]
pub struct Folder {
    pub sub: &'static str,
    pub built_in: &'static [&'static str],
    pub max_bytes: u64,
    /// Each one a folder with this file in it, rather than a file.
    pub inner: Option<&'static str>,
    /// With `inner`, a lone `<name>.toml` is one too (a folder of that name first).
    pub loose: bool,
}

const MAX_NAME: usize = 64;

impl Folder {
    pub const fn new(sub: &'static str, built_in: &'static [&'static str]) -> Self {
        Self {
            sub,
            built_in,
            max_bytes: 64 * 1024,
            inner: None,
            loose: false,
        }
    }

    /// Each one a folder named for it, read through its `file`.
    pub(crate) const fn of_folders(
        sub: &'static str,
        built_in: &'static [&'static str],
        file: &'static str,
    ) -> Self {
        Self {
            sub,
            built_in,
            max_bytes: 64 * 1024,
            inner: Some(file),
            loose: false,
        }
    }

    /// Each one a `<name>.toml`, or a folder named for it with `file` in it (and what else that
    /// file names beside it).
    pub(crate) const fn of_either(
        sub: &'static str,
        built_in: &'static [&'static str],
        file: &'static str,
    ) -> Self {
        Self {
            sub,
            built_in,
            max_bytes: 64 * 1024,
            inner: Some(file),
            loose: true,
        }
    }

    pub(crate) fn valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= MAX_NAME
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }

    /// `$XDG_CONFIG_HOME/subline/<sub>`.
    pub fn dir(&self) -> PathBuf {
        config_dir().join(self.sub)
    }

    /// Whether `name` can be a file of one's own here.
    pub fn takes(&self, name: &str) -> bool {
        Self::valid_name(name) && !self.built_in.contains(&name)
    }

    /// The file `name` reads, if it can be one.
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        self.takes(name).then(|| match self.inner {
            Some(file) if self.loose && !self.dir().join(name).join(file).is_file() => {
                self.dir().join(format!("{name}.toml"))
            }
            None => self.dir().join(format!("{name}.toml")),
            Some(file) => self.dir().join(name).join(file),
        })
    }

    /// The files in the folder, by name.
    pub fn found(&self) -> Vec<String> {
        self.found_in(&self.dir())
    }

    /// The files in `dir` as if it were the folder, by name.
    pub(crate) fn found_in(&self, dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|e| {
                let path = e.ok()?.path();
                let name = match self.inner {
                    Some(file) if path.join(file).is_file() => {
                        path.file_name()?.to_str()?.to_owned()
                    }
                    Some(_) if !self.loose => return None,
                    _ => {
                        (path.extension()? == "toml" && path.is_file()).then_some(())?;
                        path.file_stem()?.to_str()?.to_owned()
                    }
                };
                self.takes(&name).then_some(name)
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The text of the file at `path`: its size checked before it is read.
    pub fn read(&self, path: &Path) -> Result<String, String> {
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("not a file".into());
        }
        if meta.len() > self.max_bytes {
            return Err(format!("bigger than {} bytes", self.max_bytes));
        }
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }
}

/// A name picked from a folder, the file it names watched, and the last warning about it: a file
/// is read when the name changes and again when the file does, and a warning is told once until
/// another one, another name or a good read.
#[derive(Debug, Default)]
pub struct Chosen {
    name: Option<String>,
    watch: Option<Watch>,
    warned: Option<String>,
}

impl Chosen {
    /// `name` is picked: whether it is not the one already.
    pub fn choose(&mut self, name: &str, folder: &Folder) -> bool {
        if self.name.as_deref() == Some(name) {
            return false;
        }
        self.name = Some(name.to_owned());
        self.watch = folder.path(name).map(Watch::new);
        self.warned = None;
        true
    }

    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or_default()
    }

    /// The file the name is, if it can be one.
    pub fn path(&self) -> Option<&Path> {
        self.watch.as_ref().map(|w| w.path.as_path())
    }

    /// Whether the file changed on disk since it was last looked at.
    pub fn changed(&mut self) -> bool {
        self.watch.as_mut().is_some_and(Watch::changed)
    }

    /// The picked file read through `load`; a name no file can have is `not_a_name`.
    pub fn read<T>(
        &self,
        load: impl FnOnce(&Path) -> Result<T, String>,
        not_a_name: &str,
    ) -> Result<T, String> {
        match &self.watch {
            None => Err(not_a_name.to_owned()),
            Some(watch) => load(&watch.path).map_err(|e| format!("{}: {e}", watch.path.display())),
        }
    }

    /// What came of a read: a failure not told yet is given back to be told.
    pub fn settle<T>(&mut self, read: Result<T, String>) -> Result<T, Option<String>> {
        match read {
            Ok(t) => {
                self.warned = None;
                Ok(t)
            }
            Err(why) => {
                let new = self.warned.as_ref() != Some(&why);
                self.warned = Some(why.clone());
                Err(new.then_some(why))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("subline-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn set_mtime(path: &Path, secs: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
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
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new\n");
        let fresh = dir.join("sub/displays.toml");
        write_atomic(&fresh, "a\n").unwrap();
        assert_eq!(read_or_empty(&fresh).unwrap(), "a\n");
        assert_eq!(read_or_empty(&dir.join("none")).unwrap(), "");
        let names = |d: &Path| {
            std::fs::read_dir(d)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert!(
            names(real.parent().unwrap())
                .iter()
                .all(|n| !n.starts_with('.'))
        );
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
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("dotfiles/config.toml")).unwrap(),
            "new\n"
        );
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
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_folder_finds_its_files_but_not_the_built_in_ones() {
        let d = dir("folder");
        for name in ["mine.toml", "a.toml", "bad name.toml", "notes.txt"] {
            std::fs::write(d.join(name), "x").unwrap();
        }
        let folder = Folder {
            sub: "lock",
            built_in: &["a"],
            max_bytes: 4,
            inner: None,
            loose: false,
        };
        assert_eq!(folder.found_in(&d), ["mine"]);
        assert!(folder.path("a").is_none() && folder.path("../x").is_none());
        assert!(
            folder
                .path("mine")
                .is_some_and(|p| p.ends_with("lock/mine.toml"))
        );
        assert_eq!(folder.read(&d.join("mine.toml")).unwrap(), "x");
        std::fs::write(d.join("big.toml"), "12345").unwrap();
        assert!(
            folder
                .read(&d.join("big.toml"))
                .unwrap_err()
                .contains("bigger")
        );
        assert!(folder.read(&d).unwrap_err().contains("not a file"));
    }

    #[test]
    fn a_folder_of_folders_finds_those_with_their_file() {
        let d = dir("folders");
        for (name, file) in [
            ("mine", Some("pack.toml")),
            ("empty", None),
            ("soft", Some("pack.toml")),
        ] {
            std::fs::create_dir_all(d.join(name)).unwrap();
            if let Some(file) = file {
                std::fs::write(d.join(name).join(file), "x").unwrap();
            }
        }
        std::fs::write(d.join("loose.toml"), "x").unwrap();
        let folder = Folder::of_folders("osk-sounds", &["soft"], "pack.toml");
        assert_eq!(folder.found_in(&d), ["mine"]);
        assert!(
            folder
                .path("mine")
                .is_some_and(|p| p.ends_with("osk-sounds/mine/pack.toml"))
        );
        let either = Folder {
            sub: "x",
            built_in: &[],
            max_bytes: 4,
            inner: Some("pack.toml"),
            loose: true,
        };
        assert_eq!(
            either.found_in(&d),
            ["loose", "mine", "soft"],
            "folders with their file and lone files"
        );
    }

    #[test]
    fn a_choice_warns_once_until_it_reads() {
        let folder = Folder::new("osk", &[]);
        let mut chosen = Chosen::default();
        assert!(chosen.choose("x y", &folder));
        assert!(!chosen.choose("x y", &folder), "the same name again");
        assert_eq!(
            chosen.settle(chosen.read(|_| Ok(1), "no such name")),
            Err(Some("no such name".into()))
        );
        assert_eq!(
            chosen.settle(chosen.read(|_| Ok(1), "no such name")),
            Err(None),
            "told once"
        );
        assert_eq!(chosen.settle(Ok::<_, String>(2)), Ok(2));
        assert_eq!(
            chosen.settle(chosen.read(|_| Ok(1), "no such name")),
            Err(Some("no such name".into())),
            "told again after a good read"
        );
    }
}
