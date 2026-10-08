//! Desktop entries (.desktop files): home's apps, the dock's and strip's icons, the greeter's
//! sessions all read them through here.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

/// The keys of an entry's [Desktop Entry] group; the first of a repeated key wins.
#[derive(Debug, Default)]
pub struct Entry {
    keys: HashMap<String, String>,
}

impl Entry {
    pub fn parse(text: &str) -> Self {
        let mut keys = HashMap::new();
        let mut in_entry = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_entry = line == "[Desktop Entry]";
            } else if in_entry && let Some((k, v)) = line.split_once('=') {
                keys.entry(k.trim().to_owned()).or_insert_with(|| v.trim().to_owned());
            }
        }
        Self { keys }
    }

    pub fn read(path: &Path) -> Option<Self> {
        Some(Self::parse(&fs::read_to_string(path).ok()?))
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.keys.get(key).map(String::as_str)
    }

    pub fn flag(&self, key: &str) -> bool {
        self.get(key) == Some("true")
    }

    /// `key[ll_CC]`, then `key[ll]`, then `key`, for a locale like `ko_KR`.
    pub fn localized(&self, key: &str, lang: &str) -> Option<&str> {
        let short = lang.split('_').next().unwrap_or("");
        self.get(&format!("{key}[{lang}]")).or_else(|| self.get(&format!("{key}[{short}]"))).or_else(|| self.get(key))
    }
}

/// Where data lives, the user's own first (XDG base directories, then Flatpak's exports).
pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut dirs = vec![std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"))];
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty());
    dirs.extend(system.as_deref().unwrap_or("/usr/local/share:/usr/share").split(':').map(PathBuf::from));
    dirs.push(home.join(".local/share/flatpak/exports/share"));
    dirs.push("/var/lib/flatpak/exports/share".into());
    dirs
}

/// Every application entry, by desktop file id (`org.gnome.Calculator`), the user's own copy
/// shadowing the system's.
pub fn applications() -> Vec<(String, Entry)> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for dir in data_dirs().into_iter().map(|d| d.join("applications")) {
        let Ok(files) = fs::read_dir(&dir) else { continue };
        let mut paths: Vec<_> = files.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
        paths.sort();
        for path in paths {
            let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            if seen.insert(id.clone())
                && let Some(entry) = Entry::read(&path)
            {
                entries.push((id, entry));
            }
        }
    }
    entries
}

/// The locale for names, as `ll_CC`.
pub fn lang() -> String {
    let lang = std::env::var("LANG").unwrap_or_default();
    lang.split(['.', '@']).next().unwrap_or("").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_of_the_desktop_entry_group_only() {
        let entry = Entry::parse("[Desktop Entry]\nName=Editor\nName[ko]=편집기\nIcon=edit\nNoDisplay=true\n[Desktop Action new]\nIcon=other\n");
        assert_eq!(entry.get("Icon"), Some("edit"));
        assert_eq!(entry.localized("Name", "ko_KR"), Some("편집기"));
        assert_eq!(entry.localized("Name", "en_US"), Some("Editor"));
        assert!(entry.flag("NoDisplay"));
        assert_eq!(entry.get("StartupWMClass"), None);
    }
}
