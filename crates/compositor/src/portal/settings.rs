use std::{collections::HashMap, sync::Mutex};

use zbus::{
    fdo,
    zvariant::{OwnedValue, Value},
};

const APPEARANCE: &str = "org.freedesktop.appearance";
const SETTINGS: &str = "org.freedesktop.impl.portal.Settings";

/// What `org.freedesktop.appearance` says: color-scheme (1 dark, 2 light) and the accent.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Appearance {
    scheme: u32,
    accent: [u8; 3],
}

static NOW: Mutex<Appearance> = Mutex::new(Appearance { scheme: 1, accent: [0x35, 0x84, 0xe4] });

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
    let Some(bus) = super::BUS.get().filter(|_| old != new).cloned() else { return };
    std::thread::spawn(move || {
        for ((key, value), (_, was)) in new.values().into_iter().zip(old.values()) {
            if value != was {
                let sent = bus.emit_signal(None::<()>, super::PATH, SETTINGS, "SettingChanged", &(APPEARANCE, key, Value::from(value)));
                if let Err(err) = sent {
                    tracing::warn!(%err, key, "portal setting not told");
                }
            }
        }
    });
}

pub(super) struct Settings;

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
        self.read_one(namespace, key)
    }

    fn read_one(&self, namespace: String, key: String) -> fdo::Result<OwnedValue> {
        if namespace != APPEARANCE {
            return Err(not_found());
        }
        NOW.lock().unwrap().get(&key).ok_or_else(not_found)
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}
