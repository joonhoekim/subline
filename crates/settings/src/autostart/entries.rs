//! XDG autostart entries in the user's and the system's folders, and turning them on and off.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use gtk::glib;

use crate::installed::entry_keys;

/// `text` with Hidden set in its `[Desktop Entry]` group, the rest as it was.
pub fn set_hidden(text: &str, hidden: bool) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    let mut done = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if inside && !done && hidden {
                out.push("Hidden=true".to_owned());
                done = true;
            }
            inside = t == "[Desktop Entry]";
        } else if inside && t.split_once('=').is_some_and(|(k, _)| k.trim() == "Hidden") {
            if hidden && !done {
                out.push("Hidden=true".to_owned());
                done = true;
            }
            continue;
        }
        out.push(line.to_owned());
    }
    if inside && !done && hidden {
        out.push("Hidden=true".to_owned());
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

fn truthy(keys: &BTreeMap<String, String>, key: &str) -> bool {
    keys.get(key).is_some_and(|v| v == "true")
}

/// Whether an entry is for `desktops` (XDG_CURRENT_DESKTOP's names) and would be started at all.
fn applies(keys: &BTreeMap<String, String>, desktops: &[String]) -> bool {
    let list = |key: &str| {
        keys.get(key).map(|v| {
            v.split(';')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
    };
    if list("OnlyShowIn").is_some_and(|only| !only.iter().any(|d| desktops.contains(d))) {
        return false;
    }
    if list("NotShowIn").is_some_and(|not| not.iter().any(|d| desktops.contains(d))) {
        return false;
    }
    !keys.contains_key("X-GNOME-Autostart-Phase")
        && !truthy(keys, "X-systemd-skip")
        && keys.get("Type").is_none_or(|t| t == "Application")
}

/// A localized key: `Name[ko_KR]`, `Name[ko]`, then `Name`.
fn localized(keys: &BTreeMap<String, String>, key: &str, languages: &[String]) -> Option<String> {
    languages
        .iter()
        .find_map(|l| keys.get(&format!("{key}[{l}]")))
        .or_else(|| keys.get(key))
        .cloned()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub file: String,
    pub name: String,
    pub comment: String,
    pub icon: String,
    pub enabled: bool,
    /// Only in the user's folder: it can be removed.
    pub own: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dirs {
    pub user: PathBuf,
    /// Most important first.
    pub system: Vec<PathBuf>,
}

impl Dirs {
    pub fn from_env() -> Self {
        let user = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| glib::home_dir().join(".config"));
        let system = std::env::var("XDG_CONFIG_DIRS")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/etc/xdg".into());
        Dirs {
            user: user.join("autostart"),
            system: system
                .split(':')
                .filter(|s| !s.is_empty())
                .map(|d| Path::new(d).join("autostart"))
                .collect(),
        }
    }

    fn system_file(&self, file: &str) -> Option<String> {
        self.system
            .iter()
            .find_map(|d| std::fs::read_to_string(d.join(file)).ok())
    }
}

fn desktop_files(dir: &Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    read.filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".desktop"))
        .collect()
}

pub fn entries(dirs: &Dirs, desktops: &[String], languages: &[String]) -> Vec<Entry> {
    let mut files: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for dir in dirs.system.iter().rev() {
        for name in desktop_files(dir) {
            if let Ok(text) = std::fs::read_to_string(dir.join(&name)) {
                files.insert(name, (text, false));
            }
        }
    }
    for name in desktop_files(&dirs.user) {
        if let Ok(text) = std::fs::read_to_string(dirs.user.join(&name)) {
            let own = !files.contains_key(&name);
            files.insert(name, (text, own));
        }
    }
    let mut list: Vec<Entry> = files
        .into_iter()
        .filter_map(|(file, (text, own))| {
            let keys = entry_keys(&text);
            if !applies(&keys, desktops)
                || keys
                    .get("TryExec")
                    .is_some_and(|t| glib::find_program_in_path(t).is_none())
            {
                return None;
            }
            Some(Entry {
                name: localized(&keys, "Name", languages)
                    .unwrap_or_else(|| file.trim_end_matches(".desktop").to_owned()),
                comment: localized(&keys, "Comment", languages).unwrap_or_default(),
                icon: keys.get("Icon").cloned().unwrap_or_default(),
                enabled: !truthy(&keys, "Hidden"),
                own,
                file,
            })
        })
        .collect();
    list.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.file.cmp(&b.file))
    });
    list
}

/// What turning an entry on or off does to the user's file: `Some(text)` writes it, `None`
/// removes it.
fn toggled(user: Option<&str>, system: Option<&str>, on: bool) -> Option<String> {
    match (user, system, on) {
        (_, Some(system), false) => Some(set_hidden(user.unwrap_or(system), true)),
        (Some(user), Some(system), true) if set_hidden(user, true) == set_hidden(system, true) => {
            None
        }
        (Some(user), _, on) => Some(set_hidden(user, !on)),
        (None, None, _) | (None, Some(_), true) => None,
    }
}

/// Turns an entry on or off in the user's folder.
pub fn set_enabled(dirs: &Dirs, file: &str, on: bool) -> std::io::Result<()> {
    let path = dirs.user.join(file);
    let user = std::fs::read_to_string(&path).ok();
    let system = dirs.system_file(file);
    if user.is_none() && (on || system.is_none()) {
        return Ok(());
    }
    match toggled(user.as_deref(), system.as_deref(), on) {
        Some(text) => {
            std::fs::create_dir_all(&dirs.user)?;
            std::fs::write(&path, text)
        }
        None => std::fs::remove_file(&path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: &str = "[Desktop Entry]\nType=Application\nName=Agent\nName[ko]=에이전트\nExec=agent\n\n[Desktop Action x]\nHidden=true\n";

    fn scratch(name: &str) -> Dirs {
        let base =
            std::env::temp_dir().join(format!("subline-autostart-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dirs = Dirs {
            user: base.join("user/autostart"),
            system: vec![base.join("xdg/autostart")],
        };
        std::fs::create_dir_all(&dirs.system[0]).unwrap();
        dirs
    }

    fn langs() -> Vec<String> {
        vec!["ko_KR".into(), "ko".into(), "C".into()]
    }

    #[test]
    fn hidden_goes_into_the_entry_group_only() {
        let off = set_hidden(SYSTEM, true);
        assert_eq!(
            entry_keys(&off).get("Hidden").map(String::as_str),
            Some("true")
        );
        assert!(
            off.contains("[Desktop Action x]\nHidden=true"),
            "other groups stay: {off}"
        );
        assert_eq!(off.matches("Hidden=true").count(), 2);
        let on = set_hidden(&off, false);
        assert_eq!(entry_keys(&on).get("Hidden"), None);
        assert_eq!(
            set_hidden(&set_hidden(SYSTEM, true), true),
            set_hidden(SYSTEM, true)
        );
        assert_eq!(
            entry_keys("[Desktop Entry]\nName=a\n[Other]\nName=b\n")
                .get("Name")
                .map(String::as_str),
            Some("a")
        );
    }

    #[test]
    fn which_entries_apply() {
        let d = |s: &str| vec![s.to_owned()];
        let keys =
            |t: &str| entry_keys(&format!("[Desktop Entry]\nType=Application\nName=a\n{t}\n"));
        assert!(applies(&keys(""), &d("subline")));
        assert!(!applies(&keys("OnlyShowIn=GNOME;"), &d("subline")));
        assert!(applies(&keys("OnlyShowIn=GNOME;subline;"), &d("subline")));
        assert!(!applies(&keys("NotShowIn=subline;"), &d("subline")));
        assert!(!applies(
            &keys("X-GNOME-Autostart-Phase=Initialization"),
            &d("subline")
        ));
        assert!(!applies(&keys("X-systemd-skip=true"), &d("subline")));
    }

    #[test]
    fn turning_system_entries_off_and_on() {
        let dirs = scratch("system");
        std::fs::write(dirs.system[0].join("agent.desktop"), SYSTEM).unwrap();
        std::fs::write(
            dirs.system[0].join("gnome.desktop"),
            "[Desktop Entry]\nType=Application\nName=G\nExec=g\nOnlyShowIn=GNOME;\n",
        )
        .unwrap();
        let list = entries(&dirs, &["subline".into()], &langs());
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].name.as_str(), list[0].enabled, list[0].own),
            ("에이전트", true, false)
        );

        set_enabled(&dirs, "agent.desktop", false).unwrap();
        let user = std::fs::read_to_string(dirs.user.join("agent.desktop")).unwrap();
        assert_eq!(user, set_hidden(SYSTEM, true));
        assert!(!entries(&dirs, &["subline".into()], &langs())[0].enabled);
        assert_eq!(
            std::fs::read_to_string(dirs.system[0].join("agent.desktop")).unwrap(),
            SYSTEM,
            "the system's file stays"
        );

        set_enabled(&dirs, "agent.desktop", true).unwrap();
        assert!(!dirs.user.join("agent.desktop").exists(), "our copy goes");
        assert!(entries(&dirs, &["subline".into()], &langs())[0].enabled);
    }

    #[test]
    fn a_changed_user_copy_is_kept() {
        let dirs = scratch("changed");
        std::fs::write(dirs.system[0].join("agent.desktop"), SYSTEM).unwrap();
        std::fs::create_dir_all(&dirs.user).unwrap();
        let mine =
            "[Desktop Entry]\nType=Application\nName=Agent\nExec=agent --quiet\nHidden=true\n";
        std::fs::write(dirs.user.join("agent.desktop"), mine).unwrap();
        set_enabled(&dirs, "agent.desktop", true).unwrap();
        let text = std::fs::read_to_string(dirs.user.join("agent.desktop")).unwrap();
        assert!(
            text.contains("--quiet") && !text.contains("Hidden"),
            "{text}"
        );
    }

    #[test]
    fn own_entries() {
        let dirs = scratch("own");
        std::fs::create_dir_all(&dirs.user).unwrap();
        std::fs::write(
            dirs.user.join("mine.desktop"),
            "[Desktop Entry]\nType=Application\nName=Mine\nExec=mine\n",
        )
        .unwrap();
        let list = entries(&dirs, &["subline".into()], &langs());
        assert_eq!((list[0].own, list[0].enabled), (true, true));
        set_enabled(&dirs, "mine.desktop", false).unwrap();
        assert!(!entries(&dirs, &["subline".into()], &langs())[0].enabled);
        set_enabled(&dirs, "mine.desktop", true).unwrap();
        assert!(dirs.user.join("mine.desktop").exists());
        assert!(entries(&dirs, &["subline".into()], &langs())[0].enabled);
    }
}
