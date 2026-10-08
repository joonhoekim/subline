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

const WRITE_AFTER: Duration = Duration::from_millis(250);
const READ_AFTER: Duration = Duration::from_millis(150);

type Edit = Rc<dyn Fn(&str) -> Result<String, String>>;
type Listener = Rc<dyn Fn(&Settings)>;

pub struct File {
    pub path: PathBuf,
    text: RefCell<String>,
    edits: RefCell<Vec<Edit>>,
    write: RefCell<Option<glib::SourceId>>,
    read: RefCell<Option<glib::SourceId>>,
    updating: Cell<bool>,
    listeners: RefCell<Vec<Listener>>,
    errors: RefCell<Option<Rc<dyn Fn(&str)>>>,
    monitor: RefCell<Option<gio::FileMonitor>>,
}

pub type Shared = Rc<File>;

pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".config")
    });
    base.join("subline/config.toml")
}

fn read(path: &Path) -> io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

impl File {
    pub fn open(path: PathBuf) -> Shared {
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
            monitor: RefCell::default(),
        });
        file.watch();
        file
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
                self.error(&format!("설정 파일을 고치지 못했다: {err}"));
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

    /// Writes the waiting edits now.
    pub fn flush(&self) {
        if let Some(id) = self.write.take() {
            id.remove();
        }
        let edits: Vec<Edit> = self.edits.take();
        if edits.is_empty() {
            return;
        }
        let disk = match read(&self.path) {
            Ok(text) => text,
            Err(err) => {
                self.error(&format!("{}을 읽지 못해 바꾼 값을 쓰지 못했다: {err}", self.path.display()));
                return;
            }
        };
        let text = match edits.iter().try_fold(disk.clone(), |text, edit| edit(&text)) {
            Ok(text) => text,
            Err(err) => {
                self.error(&format!("설정 파일이 그사이 바뀌어 고치지 못했다: {err}"));
                self.text.replace(disk);
                self.changed();
                return;
            }
        };
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(err) = std::fs::write(&self.path, &text) {
            self.error(&format!("{}에 쓰지 못했다: {err}", self.path.display()));
        }
        let differs = *self.text.borrow() != text;
        self.text.replace(text);
        if differs {
            self.changed();
        }
    }

    fn watch(self: &Rc<Self>) {
        let (Some(dir), Some(name)) = (self.path.parent(), self.path.file_name()) else { return };
        let _ = std::fs::create_dir_all(dir);
        let monitor = match gio::File::for_path(dir).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
            Ok(m) => m,
            Err(err) => {
                eprintln!("subline-settings: cannot watch {}: {err}", dir.display());
                return;
            }
        };
        let name = name.to_owned();
        let me: Weak<File> = Rc::downgrade(self);
        monitor.connect_changed(move |_, file, other, _| {
            let ours = |f: Option<&gio::File>| f.and_then(|f| f.basename()).is_some_and(|b| b.as_os_str() == name);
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
                    me.reload();
                }
            });
            me.read.replace(Some(id));
        });
        self.monitor.replace(Some(monitor));
    }

    fn reload(&self) {
        if !self.edits.borrow().is_empty() {
            return;
        }
        let Ok(disk) = read(&self.path) else { return };
        if *self.text.borrow() == disk {
            return;
        }
        self.text.replace(disk);
        self.changed();
    }
}
