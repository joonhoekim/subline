//! The settings file as the app keeps it. A change is an edit of the file's text: it shows at
//! once and is written a moment after the last one, replayed on the file as it is on disk then,
//! so a change made meanwhile by hand or by another program is kept. Changes on disk are read
//! back and shown, except while edits of ours are waiting to be written.

use std::{
    cell::{Cell, RefCell},
    io,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use subline_config::{Settings, Value};
use subline_i18n::tr;

const WRITE_AFTER: Duration = Duration::from_millis(250);
const READ_AFTER: Duration = Duration::from_millis(150);

type Edit = Rc<dyn Fn(&str) -> Result<String, String>>;
type Listener = Rc<dyn Fn(&Settings)>;
type ErrorSink = Rc<dyn Fn(&str)>;
type OnDisk = Rc<dyn Fn()>;

pub struct File {
    pub path: PathBuf,
    text: RefCell<String>,
    edits: RefCell<Vec<Edit>>,
    write: RefCell<Option<glib::SourceId>>,
    read: RefCell<Option<glib::SourceId>>,
    updating: Cell<bool>,
    listeners: RefCell<Vec<Listener>>,
    errors: RefCell<Option<ErrorSink>>,
    monitors: RefCell<Vec<gio::FileMonitor>>,
    /// What the file is a symlink to, when it is one.
    target: RefCell<Option<PathBuf>>,
    on_disk: RefCell<Option<OnDisk>>,
    /// The look file of one's own being edited, written out and closed with this one.
    pub beside: RefCell<Option<Shared>>,
    /// No file is an empty one, made by the first change; else a change never makes it.
    makes: bool,
}

pub type Shared = Rc<File>;

pub fn default_path() -> PathBuf {
    subline_config::file::config_path()
}

fn read(path: &Path) -> io::Result<String> {
    subline_config::file::read_or_empty(path)
}

impl File {
    /// The file at `path`, made when it is first changed.
    pub fn open(path: PathBuf) -> Shared {
        Self::open_as(path, true)
    }

    /// The file at `path`, which is there: once it is gone, changes to it are told of, not written.
    pub fn open_there(path: PathBuf) -> Shared {
        Self::open_as(path, false)
    }

    fn open_as(path: PathBuf, makes: bool) -> Shared {
        let text = read(&path).unwrap_or_else(|err| {
            eprintln!("subline-settings: {}: {err}", path.display());
            String::new()
        });
        let file = Rc::new(File {
            path,
            text: RefCell::new(text),
            edits: RefCell::default(),
            write: RefCell::default(),
            read: RefCell::default(),
            updating: Cell::new(false),
            listeners: RefCell::default(),
            errors: RefCell::default(),
            monitors: RefCell::default(),
            target: RefCell::default(),
            on_disk: RefCell::default(),
            beside: RefCell::default(),
            makes,
        });
        file.watch();
        file
    }

    /// The file's text with the edits not written yet.
    pub fn text(&self) -> String {
        self.text.borrow().clone()
    }

    pub fn settings(&self) -> Settings {
        Settings::parse(&self.text.borrow()).0
    }

    /// What in the file could not be used.
    pub fn warnings(&self) -> Vec<String> {
        Settings::parse(&self.text.borrow()).1
    }

    /// True while rows are being set from the file; their change handlers do nothing then.
    pub fn updating(&self) -> bool {
        self.updating.get()
    }

    /// Runs `f`, which sets rows, as a change from the file.
    pub fn quietly(&self, f: impl FnOnce()) {
        let was = self.updating.replace(true);
        f();
        self.updating.set(was);
    }

    /// Calls `f` with the settings now and whenever they change, from here or from outside.
    pub fn listen(&self, f: impl Fn(&Settings) + 'static) {
        let f: Listener = Rc::new(f);
        self.updating.set(true);
        f(&self.settings());
        self.updating.set(false);
        self.listeners.borrow_mut().push(f);
    }

    pub fn on_error(&self, f: impl Fn(&str) + 'static) {
        self.errors.replace(Some(Rc::new(f)));
    }

    /// Calls `f` whenever what is shown comes to be what is on disk: written, or read back.
    pub fn on_disk(&self, f: impl Fn() + 'static) {
        self.on_disk.replace(Some(Rc::new(f)));
    }

    /// Calls what listens again: something the settings name changed, not they themselves.
    pub fn show_again(&self) {
        self.changed();
    }

    /// Whether a change can be written: the file is replaced whole, so its folder says.
    pub fn can_write(&self) -> bool {
        let there = std::fs::canonicalize(&self.path).unwrap_or_else(|_| self.path.clone());
        there.parent().is_some_and(|dir| {
            gio::File::for_path(dir)
                .query_info(
                    gio::FILE_ATTRIBUTE_ACCESS_CAN_WRITE,
                    gio::FileQueryInfoFlags::NONE,
                    gio::Cancellable::NONE,
                )
                .is_ok_and(|info| info.boolean(gio::FILE_ATTRIBUTE_ACCESS_CAN_WRITE))
        })
    }

    fn on_disk_now(&self) -> io::Result<String> {
        match self.makes {
            true => read(&self.path),
            false => std::fs::read_to_string(&self.path),
        }
    }

    /// The file could not be read: one that is to be there is shown as gone.
    fn unread(&self) {
        if !self.makes {
            self.text.replace(String::new());
            self.changed();
            self.is_on_disk();
        }
    }

    fn is_on_disk(&self) {
        let f = self.on_disk.borrow().clone();
        if let Some(f) = f {
            f();
        }
    }

    fn error(&self, text: &str) {
        eprintln!("subline-settings: {text}");
        let f = self.errors.borrow().clone();
        if let Some(f) = f {
            f(text);
        }
    }

    fn changed(&self) {
        let settings = self.settings();
        let listeners = self.listeners.borrow().clone();
        let was = self.updating.replace(true);
        for f in listeners {
            f(&settings);
        }
        self.updating.set(was);
    }

    pub fn set(self: &Rc<Self>, key: &'static str, value: Option<Value>) {
        self.change(move |text| subline_config::edit(text, key, value));
    }

    pub fn change(self: &Rc<Self>, edit: impl Fn(&str) -> Result<String, String> + 'static) {
        let edit: Edit = Rc::new(edit);
        let result = edit(&self.text.borrow());
        match result {
            Ok(text) => {
                if *self.text.borrow() == text {
                    return;
                }
                self.text.replace(text);
            }
            Err(err) => {
                self.error(&tr!("file-edit-failed", err = err));
                self.changed();
                return;
            }
        }
        self.edits.borrow_mut().push(edit);
        if self.write.borrow().is_none() {
            let me = Rc::downgrade(self);
            let id = glib::timeout_add_local_once(WRITE_AFTER, move || {
                if let Some(me) = me.upgrade() {
                    me.write.replace(None);
                    me.flush();
                }
            });
            self.write.replace(Some(id));
        }
        self.changed();
    }

    /// Written out and let go: nothing watched or called any more, so what listened can be freed.
    pub fn close(&self) {
        self.flush();
        if let Some(id) = self.read.take() {
            id.remove();
        }
        for monitor in self.monitors.take() {
            monitor.cancel();
        }
        self.listeners.take();
        self.errors.take();
        self.on_disk.take();
        if let Some(beside) = self.beside.take() {
            beside.close();
        }
    }

    /// Writes the waiting edits now; false when they could not be.
    pub fn flush(&self) -> bool {
        let beside = self.beside.borrow().clone();
        if let Some(beside) = beside {
            beside.flush();
        }
        if let Some(id) = self.write.take() {
            id.remove();
        }
        let edits: Vec<Edit> = self.edits.take();
        if edits.is_empty() {
            return true;
        }
        let disk = match self.on_disk_now() {
            Ok(text) => text,
            Err(err) => {
                self.error(&tr!(
                    "file-read-failed",
                    path = self.path.display().to_string(),
                    err = err.to_string()
                ));
                self.unread();
                return false;
            }
        };
        let text = match edits
            .iter()
            .try_fold(disk.clone(), |text, edit| edit(&text))
        {
            Ok(text) => text,
            Err(err) => {
                self.error(&tr!("file-changed-meanwhile", err = err));
                self.text.replace(disk);
                self.changed();
                return false;
            }
        };
        let written = subline_config::file::write_atomic(&self.path, &text);
        let kept = written.is_ok();
        if let Err(err) = written {
            self.error(&tr!(
                "file-write-failed",
                path = self.path.display().to_string(),
                err = err.to_string()
            ));
        } else {
            // The compositor looks at the file once a second: a home opened right after a change
            // would still have the old one.
            glib::spawn_future_local(crate::ipc::ask_async(subline_ipc::Request::SettingsWritten));
        }
        let differs = *self.text.borrow() != text;
        self.text.replace(text);
        if differs {
            self.changed();
        }
        if kept {
            self.is_on_disk();
        }
        kept
    }

    /// Watches the file's directory, and when the file is a symlink its target's as well, for an
    /// edit of the target made there. A link pointed elsewhere is watched anew.
    fn watch(self: &Rc<Self>) {
        let target = std::fs::canonicalize(&self.path)
            .ok()
            .filter(|t| *t != self.path);
        let monitors = std::iter::once(&self.path)
            .chain(&target)
            .filter_map(|path| self.monitor(path))
            .collect();
        self.monitors.replace(monitors);
        self.target.replace(target);
    }

    fn monitor(self: &Rc<Self>, path: &Path) -> Option<gio::FileMonitor> {
        let (dir, name) = (path.parent()?, path.file_name()?);
        let _ = std::fs::create_dir_all(dir);
        let monitor = match gio::File::for_path(dir)
            .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        {
            Ok(m) => m,
            Err(err) => {
                eprintln!("subline-settings: cannot watch {}: {err}", dir.display());
                return None;
            }
        };
        let name = name.to_owned();
        let me: Weak<File> = Rc::downgrade(self);
        monitor.connect_changed(move |_, file, other, _| {
            let ours = |f: Option<&gio::File>| {
                f.and_then(|f| f.basename())
                    .is_some_and(|b| b.as_os_str() == name)
            };
            if !ours(Some(file)) && !ours(other) {
                return;
            }
            let Some(me) = me.upgrade() else { return };
            if let Some(id) = me.read.take() {
                id.remove();
            }
            let weak = Rc::downgrade(&me);
            let id = glib::timeout_add_local_once(READ_AFTER, move || {
                if let Some(me) = weak.upgrade() {
                    me.read.replace(None);
                    if std::fs::canonicalize(&me.path)
                        .ok()
                        .filter(|t| *t != me.path)
                        != *me.target.borrow()
                    {
                        me.watch();
                    }
                    me.reload();
                }
            });
            me.read.replace(Some(id));
        });
        Some(monitor)
    }

    /// Shows what is on disk, unless edits wait to be written.
    pub fn reload(&self) {
        if !self.edits.borrow().is_empty() {
            return;
        }
        let Ok(disk) = self.on_disk_now() else {
            return self.unread();
        };
        if *self.text.borrow() == disk {
            return;
        }
        self.text.replace(disk);
        self.changed();
        self.is_on_disk();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These share the default main context and leave timers and monitors in it, which only the
    /// thread that made them may run: so one after the other, on one thread.
    #[test]
    fn the_file_is_written_and_read_through_the_main_context() {
        let context = glib::MainContext::default();
        let _owner = context.acquire().unwrap();
        edits_are_replayed_on_the_file_as_it_is();
        a_look_file_beside_is_written_and_closed_with_it();
        a_file_gone_is_not_made_by_a_change();
        crate::looks::tests::a_number_stays_in_the_settings_until_the_look_has_it();
        crate::looks::tests::a_look_not_picked_is_not_left_behind();
        an_edit_of_a_symlinks_target_is_read(&context);
    }

    fn edits_are_replayed_on_the_file_as_it_is() {
        let dir =
            std::env::temp_dir().join(format!("subline-settings-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        let file = File::open(path.clone());
        let seen = Rc::new(Cell::new(0));
        {
            let seen = seen.clone();
            file.listen(move |_| seen.set(seen.get() + 1));
        }
        file.set("gesture.edge_mm", Some(Value::Number(5.0)));
        assert_eq!(
            file.settings().number("gesture.edge_mm"),
            5.0,
            "shown at once"
        );
        assert!(!path.exists(), "written a moment later");
        std::fs::write(&path, "version = 1\n# by hand\n[haptics]\nkeys = false\n").unwrap();
        file.reload();
        assert_eq!(
            file.settings().number("gesture.edge_mm"),
            5.0,
            "not read over edits waiting"
        );
        file.flush();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("# by hand")
                && text.contains("keys = false")
                && text.contains("edge_mm = 5"),
            "{text}"
        );
        assert!(
            !file.settings().flag("haptics.keys"),
            "the change made meanwhile shows"
        );
        std::fs::write(&path, "version = 1\n[gesture]\ncommit_mm = 60\n").unwrap();
        file.reload();
        assert_eq!(file.settings().number("gesture.commit_mm"), 60.0);
        assert_eq!(file.settings().number("gesture.edge_mm"), 3.5);
        assert_eq!(seen.get(), 4, "at first, the change, the merge, the reload");
        file.reload();
        assert_eq!(seen.get(), 4, "the same text again is no change");
        std::fs::write(&path, "[gesture\n").unwrap();
        file.reload();
        assert_eq!(file.warnings().len(), 1);
        let errors = Rc::new(Cell::new(0));
        {
            let errors = errors.clone();
            file.on_error(move |_| errors.set(errors.get() + 1));
        }
        file.set("haptics.keys", Some(Value::Bool(false)));
        assert_eq!(errors.get(), 1, "a broken file is not edited");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[gesture\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn a_look_file_beside_is_written_and_closed_with_it() {
        let dir =
            std::env::temp_dir().join(format!("subline-settings-beside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("look/mine.toml");
        let file = File::open(dir.join("config.toml"));
        let look = File::open(path.clone());
        file.beside.replace(Some(look.clone()));
        let written = Rc::new(Cell::new(0));
        {
            let written = written.clone();
            look.on_disk(move || written.set(written.get() + 1));
        }
        look.change(|text| Ok(format!("{text}a = 1\n")));
        file.flush();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a = 1\n");
        assert_eq!(written.get(), 1);
        look.change(|text| Ok(format!("{text}b = 2\n")));
        file.close();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a = 1\nb = 2\n");
        assert!(file.beside.borrow().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn a_file_gone_is_not_made_by_a_change() {
        let dir =
            std::env::temp_dir().join(format!("subline-settings-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mine.toml");
        std::fs::write(&path, "a = 1\n").unwrap();
        let file = File::open_there(path.clone());
        file.change(|text| Ok(format!("{text}b = 2\n")));
        std::fs::remove_file(&path).unwrap();
        assert!(!file.flush());
        assert!(!path.exists());
        std::fs::write(&path, "a = 1\n").unwrap();
        file.reload();
        assert_eq!(file.text(), "a = 1\n", "back as it was");
        file.change(|text| Ok(format!("{text}b = 2\n")));
        assert!(file.flush());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a = 1\nb = 2\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn an_edit_of_a_symlinks_target_is_read(context: &glib::MainContext) {
        let dir =
            std::env::temp_dir().join(format!("subline-settings-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (target, link) = (
            dir.join("dotfiles/config.toml"),
            dir.join("config/config.toml"),
        );
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::fs::write(&target, "version = 1\n").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let file = File::open(link);
        std::fs::write(&target, "version = 1\n[gesture]\ncommit_mm = 60\n").unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while file.settings().number("gesture.commit_mm") != 60.0
            && std::time::Instant::now() < until
        {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(file.settings().number("gesture.commit_mm"), 60.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
