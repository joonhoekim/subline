//! The xdg-desktop-portal backend for what only the compositor knows: setting the background
//! picture (Files' "Set as Background") and the appearance apps follow (dark style, accent).
//! The portal finds it through `subline.portal`.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, OnceLock},
};

use zbus::{
    fdo,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const NAME: &str = "org.freedesktop.impl.portal.desktop.subline";
const PATH: &str = "/org/freedesktop/portal/desktop";

struct Wallpaper;

#[zbus::interface(name = "org.freedesktop.impl.portal.Wallpaper")]
impl Wallpaper {
    /// 0 when the picture is set, 2 when it could not be.
    #[zbus(name = "SetWallpaperURI")]
    fn set_wallpaper_uri(&self, _handle: OwnedObjectPath, app_id: String, _parent_window: String, uri: String, options: HashMap<String, OwnedValue>) -> u32 {
        let on = options.get("set-on").and_then(|v| String::try_from(v.clone()).ok()).unwrap_or_default();
        if on == "lockscreen" {
            return 2;
        }
        match set_background(&uri) {
            Ok(path) => {
                tracing::info!(app_id, path = %path.display(), "background picture from the portal");
                0
            }
            Err(err) => {
                tracing::warn!(app_id, uri, err, "background picture from the portal");
                2
            }
        }
    }
}

const APPEARANCE: &str = "org.freedesktop.appearance";
const SETTINGS: &str = "org.freedesktop.impl.portal.Settings";

/// What `org.freedesktop.appearance` says: color-scheme (1 dark, 2 light) and the accent.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Appearance {
    scheme: u32,
    accent: [u8; 3],
}

static NOW: Mutex<Appearance> = Mutex::new(Appearance { scheme: 1, accent: [0x35, 0x84, 0xe4] });
static BUS: OnceLock<zbus::blocking::Connection> = OnceLock::new();

impl Appearance {
    fn values(&self) -> [(&'static str, OwnedValue); 3] {
        let [r, g, b] = self.accent.map(|c| c as f64 / 255.0);
        let owned = |v: Value| OwnedValue::try_from(v).expect("no fds");
        [("color-scheme", owned(Value::U32(self.scheme))), ("accent-color", owned(Value::from((r, g, b)))), ("contrast", owned(Value::U32(0)))]
    }

    fn get(&self, key: &str) -> Option<OwnedValue> {
        self.values().into_iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }
}

/// The appearance the settings ask for; apps listening hear what changed.
pub fn appearance(dark: bool, accent: [u8; 3]) {
    let new = Appearance { scheme: if dark { 1 } else { 2 }, accent };
    let old = std::mem::replace(&mut *NOW.lock().unwrap(), new);
    let Some(bus) = BUS.get().filter(|_| old != new).cloned() else { return };
    std::thread::spawn(move || {
        for ((key, value), (_, was)) in new.values().into_iter().zip(old.values()) {
            if value != was {
                let sent = bus.emit_signal(None::<()>, PATH, SETTINGS, "SettingChanged", &(APPEARANCE, key, Value::from(value)));
                if let Err(err) = sent {
                    tracing::warn!(%err, key, "portal setting not told");
                }
            }
        }
    });
}

struct Settings;

/// `namespace` asked for by `patterns` (none is all; a trailing `.*` matches under it).
fn asked(patterns: &[String], namespace: &str) -> bool {
    patterns.is_empty() || patterns.iter().any(|p| p == namespace || p.strip_suffix(".*").is_some_and(|prefix| namespace.starts_with(&format!("{prefix}."))))
}

fn not_found() -> fdo::Error {
    fdo::Error::Failed("org.freedesktop.portal.Error.NotFound".into())
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    fn read_all(&self, namespaces: Vec<String>) -> HashMap<String, HashMap<String, OwnedValue>> {
        let mut all = HashMap::new();
        if asked(&namespaces, APPEARANCE) {
            all.insert(APPEARANCE.to_owned(), NOW.lock().unwrap().values().into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
        }
        all
    }

    fn read(&self, namespace: String, key: String) -> fdo::Result<OwnedValue> {
        let value = self.read_one(namespace, key)?;
        OwnedValue::try_from(Value::Value(Box::new(Value::from(value)))).map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    fn read_one(&self, namespace: String, key: String) -> fdo::Result<OwnedValue> {
        if namespace != APPEARANCE {
            return Err(not_found());
        }
        NOW.lock().unwrap().get(&key).ok_or_else(not_found)
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        2
    }
}

/// Serves the backend on the session bus for as long as the compositor runs.
pub fn serve() {
    let spawned = std::thread::Builder::new().name("portal".into()).spawn(|| {
        let built = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.serve_at(PATH, Wallpaper))
            .and_then(|b| b.serve_at(PATH, Settings))
            .and_then(|b| b.name(NAME))
            .and_then(|b| b.build());
        match built {
            Ok(conn) => {
                let _ = BUS.set(conn);
                loop {
                    std::thread::park();
                }
            }
            Err(err) => tracing::warn!(%err, "no portal backend"),
        }
    });
    if let Err(err) = spawned {
        tracing::warn!(%err, "no portal backend");
    }
}

/// Copies the picture to subline's own folder (an app's file, or the document portal's, may
/// go away) and names the copy in the settings file, which the compositor then reads.
fn set_background(uri: &str) -> Result<std::path::PathBuf, String> {
    let from = subline_desktop::picture::local_path(uri).ok_or("not a local file")?;
    image::ImageReader::open(&from).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?.format().ok_or("not a picture")?;
    let dir = subline_config::file::data_dir().join("backgrounds");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = from.file_name().ok_or("no file name")?;
    let to = dir.join(name);
    if !same_file(&from, &to) {
        std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
    }
    let config = subline_config::file::config_path();
    let text = subline_config::file::read_or_empty(&config).map_err(|e| e.to_string())?;
    let text = subline_config::edit_background_image(&text, &to.to_string_lossy())?;
    subline_config::file::write_atomic(&config, &text).map_err(|e| e.to_string())?;
    Ok(to)
}

fn same_file(a: &Path, b: &Path) -> bool {
    a.canonicalize().ok().is_some_and(|a| b.canonicalize().ok() == Some(a))
}
