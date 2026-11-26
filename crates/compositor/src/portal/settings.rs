use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use zbus::{
    fdo,
    zvariant::{OwnedValue, Value},
};

pub(super) const APPEARANCE: &str = "org.freedesktop.appearance";
pub(super) const SETTINGS: &str = "org.freedesktop.impl.portal.Settings";

/// What `org.freedesktop.appearance` says: color-scheme (1 dark, 2 light) and the accent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Appearance {
    scheme: u32,
    accent: [u8; 3],
}

impl Default for Appearance {
    fn default() -> Self {
        Self::new(true, [0x35, 0x84, 0xe4])
    }
}

impl Appearance {
    pub fn new(dark: bool, accent: [u8; 3]) -> Self {
        Self {
            scheme: if dark { 1 } else { 2 },
            accent,
        }
    }

    pub(super) fn values(&self) -> [(&'static str, OwnedValue); 3] {
        let [r, g, b] = self.accent.map(|c| c as f64 / 255.0);
        let owned = |v: Value| OwnedValue::try_from(v).expect("no fds");
        [
            ("color-scheme", owned(Value::U32(self.scheme))),
            ("accent-color", owned(Value::from((r, g, b)))),
            ("contrast", owned(Value::U32(0))),
        ]
    }

    fn get(&self, key: &str) -> Option<OwnedValue> {
        self.values()
            .into_iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v)
    }
}

/// What the compositor last said.
pub(super) struct Settings(pub(super) Arc<Mutex<Appearance>>);

/// `namespace` asked for by `patterns` (none is all; a trailing `.*` matches under it).
fn asked(patterns: &[String], namespace: &str) -> bool {
    patterns.is_empty()
        || patterns.iter().any(|p| {
            p == namespace
                || p.strip_suffix(".*")
                    .is_some_and(|prefix| namespace.starts_with(&format!("{prefix}.")))
        })
}

fn not_found() -> fdo::Error {
    fdo::Error::Failed("org.freedesktop.portal.Error.NotFound".into())
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    fn read_all(&self, namespaces: Vec<String>) -> HashMap<String, HashMap<String, OwnedValue>> {
        let mut all = HashMap::new();
        if asked(&namespaces, APPEARANCE) {
            all.insert(
                APPEARANCE.to_owned(),
                self.0
                    .lock()
                    .unwrap()
                    .values()
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v))
                    .collect(),
            );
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
        self.0.lock().unwrap().get(&key).ok_or_else(not_found)
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }
}
