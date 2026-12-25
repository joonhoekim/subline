//! What a desktop shell knows outside the backend: desktop entries (.desktop files) and where
//! data lives, programs on the PATH, the terminal, pictures apps hand over, the clock in words,
//! and the shell's colours and sizes.

pub mod calc;
pub mod fonts;
pub mod picture;
pub mod terminal;
pub mod theme;
pub mod time;
pub mod xkb;

mod i18n;

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

/// The keys of an entry's [Desktop Entry] group, and of its [Desktop Action ..] groups; the
/// first of a repeated key wins.
#[derive(Debug, Default)]
pub struct Entry {
    keys: HashMap<String, String>,
    actions: HashMap<String, Entry>,
}

impl Entry {
    pub fn parse(text: &str) -> Self {
        let mut entry = Self::default();
        let mut group: Option<Option<String>> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                group = match line
                    .strip_prefix("[Desktop Action ")
                    .and_then(|l| l.strip_suffix(']'))
                {
                    Some(id) => Some(Some(id.to_owned())),
                    None => (line == "[Desktop Entry]").then_some(None),
                };
            } else if let (Some(group), Some((k, v))) = (&group, line.split_once('=')) {
                let keys = match group {
                    Some(id) => &mut entry.actions.entry(id.clone()).or_default().keys,
                    None => &mut entry.keys,
                };
                keys.entry(k.trim().to_owned())
                    .or_insert_with(|| unescape(v.trim()));
            }
        }
        entry
    }

    /// The actions `Actions` lists, in its order, each with its group's keys; listed ones
    /// without a group are left out.
    pub fn actions(&self) -> Vec<(&str, &Entry)> {
        self.get("Actions")
            .unwrap_or("")
            .split(';')
            .filter(|id| !id.is_empty())
            .filter_map(|id| Some((id, self.actions.get(id)?)))
            .collect()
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
        self.get(&format!("{key}[{lang}]"))
            .or_else(|| self.get(&format!("{key}[{short}]")))
            .or_else(|| self.get(key))
    }
}

/// A desktop entry's string value as meant: `\s`, `\n`, `\t`, `\r` and `\\` unescaped.
pub fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            // Not one of the spec's: kept as written (`\;` in lists, a loose `\"` in Exec).
            other => out.extend(std::iter::once('\\').chain(other)),
        }
    }
    out
}

/// An XDG user directory (`PICTURES`, `VIDEOS`) as `user-dirs.dirs` names it, or `fallback`
/// under home.
pub fn user_dir(name: &str, fallback: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let named = fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|text| named_user_dir(&text, name, &home));
    named.unwrap_or_else(|| home.join(fallback))
}

/// `XDG_<name>_DIR="$HOME/..."` in a `user-dirs.dirs`; home itself means the directory is off.
fn named_user_dir(text: &str, name: &str, home: &Path) -> Option<PathBuf> {
    let key = format!("XDG_{name}_DIR=");
    let value = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix(key.as_str()))
        .next_back()?
        .trim()
        .trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path != home).then_some(path)
}

/// Where data lives, the user's own first (XDG base directories, then Flatpak's exports).
pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut dirs = vec![
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share")),
    ];
    dirs.extend(system_data_dirs());
    dirs.push(home.join(".local/share/flatpak/exports/share"));
    dirs.push("/var/lib/flatpak/exports/share".into());
    dirs
}

/// The ids `list` (a `mimeapps.list`) gives as the default for `kind`, in its order.
fn defaults_in(list: &str, kind: &str) -> Vec<String> {
    let mut defaults = false;
    let mut ids = Vec::new();
    for line in list.lines().map(str::trim) {
        if line.starts_with('[') {
            defaults = line == "[Default Applications]";
        } else if defaults
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == kind
        {
            ids.extend(
                v.split(';')
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(|id| id.trim_end_matches(".desktop").to_owned()),
            );
        }
    }
    ids
}

/// The app that opens `kind` (a MIME type: `inode/directory`, `x-scheme-handler/https`), of
/// `apps`: the default the `lists` (each a `mimeapps.list`, the person's first) name; with none
/// named, the first app that says it takes the kind, one of the kind's own category (a file
/// manager for directories, a browser for links) before any other that merely opens it.
pub fn default_among<'a>(
    apps: &'a [(String, Entry)],
    lists: &[String],
    kind: &str,
) -> Option<&'a (String, Entry)> {
    let takes = |e: &Entry| {
        e.get("MimeType")
            .is_some_and(|m| m.split(';').any(|t| t.trim() == kind))
    };
    let category = match kind {
        "inode/directory" => Some("FileManager"),
        "x-scheme-handler/https" | "x-scheme-handler/http" => Some("WebBrowser"),
        _ => None,
    };
    lists
        .iter()
        .flat_map(|list| defaults_in(list, kind))
        .find_map(|id| apps.iter().find(|(app, _)| *app == id))
        .or_else(|| {
            apps.iter().find(|(_, e)| {
                takes(e)
                    && !e.flag("NoDisplay")
                    && category.is_some_and(|c| {
                        e.get("Categories")
                            .is_some_and(|all| all.split(';').any(|k| k.trim() == c))
                    })
            })
        })
        .or_else(|| apps.iter().find(|(_, e)| takes(e) && !e.flag("NoDisplay")))
        .or_else(|| apps.iter().find(|(_, e)| takes(e)))
}

/// The app that opens `kind` on this machine, with its desktop id.
pub fn default_app(kind: &str) -> Option<(String, Entry)> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let system = std::env::var("XDG_CONFIG_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/etc/xdg".to_owned());
    let files = std::iter::once(config)
        .chain(system.split(':').map(PathBuf::from))
        .map(|d| d.join("mimeapps.list"))
        .chain(
            data_dirs()
                .into_iter()
                .map(|d| d.join("applications/mimeapps.list")),
        );
    let lists: Vec<String> = files.filter_map(|f| fs::read_to_string(f).ok()).collect();
    let mut apps = applications();
    let chosen = default_among(&apps, &lists, kind).map(|d| d.0.clone())?;
    let i = apps.iter().position(|a| a.0 == chosen)?;
    Some(apps.swap_remove(i))
}

/// `$XDG_DATA_DIRS` in order, or the spec's default when it is unset (NixOS sets it).
pub fn system_data_dirs() -> Vec<PathBuf> {
    split_dirs(std::env::var("XDG_DATA_DIRS").ok().as_deref())
}

fn split_dirs(var: Option<&str>) -> Vec<PathBuf> {
    let list = var
        .filter(|s| !s.is_empty())
        .unwrap_or("/usr/local/share:/usr/share");
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in list
        .split(':')
        .filter(|d| d.starts_with('/'))
        .map(PathBuf::from)
    {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// The files with `ext` in `sub` of each directory, by file name; the first directory's
/// copy shadows the later ones'.
pub fn files_in(dirs: &[PathBuf], sub: &str, ext: &str) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for dir in dirs.iter().map(|d| d.join(sub)) {
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<_> = files
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == ext))
            .collect();
        paths.sort();
        for path in paths {
            if path.file_name().is_some_and(|n| seen.insert(n.to_owned())) {
                found.push(path);
            }
        }
    }
    found
}

/// The environment a display manager gives a session of `wayland-sessions` (as GDM does): its
/// type, the file's name as the session desktop, `DesktopNames` as the current desktop.
pub fn session_env(path: &Path, entry: &Entry) -> Vec<String> {
    let mut env = vec!["XDG_SESSION_TYPE=wayland".to_owned()];
    if let Some(stem) = path.file_stem() {
        env.push(format!("XDG_SESSION_DESKTOP={}", stem.to_string_lossy()));
    }
    let names: Vec<&str> = entry
        .get("DesktopNames")
        .unwrap_or("")
        .split(';')
        .filter(|n| !n.is_empty())
        .collect();
    if !names.is_empty() {
        env.push(format!("XDG_CURRENT_DESKTOP={}", names.join(":")));
    }
    env
}

/// By desktop file id; the user's own copy shadows the system's.
pub fn applications() -> Vec<(String, Entry)> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for dir in data_dirs().into_iter().map(|d| d.join("applications")) {
        let Ok(files) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<_> = files
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        paths.sort();
        for path in paths {
            let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            if seen.insert(id.clone())
                && let Some(entry) = Entry::read(&path)
            {
                entries.push((id, entry));
            }
        }
    }
    entries
}

/// Whether a program of that name is installed: a file in one of `$PATH`'s directories.
pub fn on_path(name: &str) -> bool {
    in_path(name, std::env::var_os("PATH").as_deref())
}

pub(crate) fn in_path(name: &str, path: Option<&std::ffi::OsStr>) -> bool {
    path.is_some_and(|p| std::env::split_paths(p).any(|d| d.join(name).is_file()))
}

/// The locale entries' names are looked up in: the language chosen in the settings, or LANG.
pub fn lang() -> String {
    match subline_i18n::chosen() {
        Some(subline_i18n::Lang::En) => return "en".into(),
        Some(subline_i18n::Lang::Ko) => return "ko".into(),
        None => {}
    }
    let lang = std::env::var("LANG").unwrap_or_default();
    lang.split(['.', '@']).next().unwrap_or("").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_dirs_are_read_from_their_file() {
        let home = Path::new("/home/a");
        let text = "# written by xdg-user-dirs-update\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\nXDG_VIDEOS_DIR=\"/media/videos\"\nXDG_MUSIC_DIR=\"$HOME/\"\n";
        assert_eq!(
            named_user_dir(text, "PICTURES", home),
            Some(PathBuf::from("/home/a/Bilder"))
        );
        assert_eq!(
            named_user_dir(text, "VIDEOS", home),
            Some(PathBuf::from("/media/videos"))
        );
        assert_eq!(named_user_dir(text, "MUSIC", home), None);
        assert_eq!(named_user_dir(text, "DOCUMENTS", home), None);
    }

    #[test]
    fn values_are_unescaped_as_the_spec_says() {
        assert_eq!(unescape(r"a\sb\nc\\d"), "a b\nc\\d");
        assert_eq!(
            unescape(r#"sh -c "x \"y\"" a\;b \"#),
            r#"sh -c "x \"y\"" a\;b \"#
        );
        assert_eq!(
            Entry::parse("[Desktop Entry]\nExec=sh -c \"printf 'a\\\\\\\\nb'\"\n").get("Exec"),
            Some(r#"sh -c "printf 'a\\nb'""#)
        );
    }

    #[test]
    fn keys_of_the_desktop_entry_group_only() {
        let entry = Entry::parse(
            "[Desktop Entry]\nName=Editor\nName[ko]=편집기\nIcon=edit\nNoDisplay=true\n[Desktop Action new]\nIcon=other\n",
        );
        assert_eq!(entry.get("Icon"), Some("edit"));
        assert_eq!(entry.localized("Name", "ko_KR"), Some("편집기"));
        assert_eq!(entry.localized("Name", "en_US"), Some("Editor"));
        assert!(entry.flag("NoDisplay"));
        assert_eq!(entry.get("StartupWMClass"), None);
    }

    #[test]
    fn actions_in_their_listed_order() {
        let entry = Entry::parse(
            "[Desktop Entry]\nName=Web\nActions=private;new;gone;\n[Desktop Action new]\nName=New Window\nName[ko]=새 창\nExec=web --new\n[Desktop Action private]\nName=Private\nExec=web --private\n[Other]\nExec=no\n",
        );
        let actions: Vec<_> = entry
            .actions()
            .into_iter()
            .map(|(id, a)| (id, a.localized("Name", "ko_KR"), a.get("Exec")))
            .collect();
        assert_eq!(
            actions,
            [
                ("private", Some("Private"), Some("web --private")),
                ("new", Some("새 창"), Some("web --new"))
            ]
        );
        assert_eq!(
            entry.get("Exec"),
            None,
            "an action's keys are not the entry's"
        );
    }

    #[test]
    fn a_session_gets_its_type_and_desktop_names() {
        let gnome = Entry::parse(
            "[Desktop Entry]\nName=GNOME\nExec=/usr/bin/gnome-session\nDesktopNames=GNOME;\n",
        );
        assert_eq!(
            session_env(
                Path::new("/usr/share/wayland-sessions/gnome-wayland.desktop"),
                &gnome
            ),
            [
                "XDG_SESSION_TYPE=wayland",
                "XDG_SESSION_DESKTOP=gnome-wayland",
                "XDG_CURRENT_DESKTOP=GNOME"
            ]
        );
        let two = Entry::parse("[Desktop Entry]\nDesktopNames=ubuntu;GNOME\n");
        assert_eq!(
            session_env(Path::new("ubuntu.desktop"), &two)[2],
            "XDG_CURRENT_DESKTOP=ubuntu:GNOME"
        );
        assert_eq!(
            session_env(
                Path::new("weston.desktop"),
                &Entry::parse("[Desktop Entry]\nName=Weston\n")
            ),
            ["XDG_SESSION_TYPE=wayland", "XDG_SESSION_DESKTOP=weston"]
        );
    }

    #[test]
    fn the_default_app_is_the_one_named_then_the_first_that_takes_the_kind() {
        let app = |id: &str, mime: &str| {
            (
                id.to_owned(),
                Entry::parse(&format!(
                    "[Desktop Entry]\nExec={id}\nMimeType={mime}\nCategories={}\n",
                    if id == "baobab" {
                        "Utility;"
                    } else {
                        "System;FileManager;"
                    }
                )),
            )
        };
        let apps = [
            app("baobab", "inode/directory;"),
            app("thunar", "inode/directory;"),
            app("org.gnome.Nautilus", "inode/directory;application/x-7z;"),
            app("firefox", "text/html;x-scheme-handler/https;"),
        ];
        let mine = "[Added Associations]\ninode/directory=thunar.desktop;\n[Default Applications]\ninode/directory=gone.desktop;org.gnome.Nautilus.desktop;\n".to_owned();
        let systems = "[Default Applications]\ninode/directory=thunar.desktop\n".to_owned();
        let id =
            |lists: &[String], kind: &str| default_among(&apps, lists, kind).map(|a| a.0.as_str());
        assert_eq!(
            id(&[mine.clone(), systems.clone()], "inode/directory"),
            Some("org.gnome.Nautilus"),
            "the person's list first, past an app no longer there"
        );
        assert_eq!(id(&[systems], "inode/directory"), Some("thunar"));
        assert_eq!(
            id(&[], "inode/directory"),
            Some("thunar"),
            "none named: the first file manager that takes it, not the disk analyzer before it"
        );
        assert_eq!(id(&[mine], "x-scheme-handler/https"), Some("firefox"));
        assert_eq!(id(&[], "x-scheme-handler/mailto"), None);
    }

    #[test]
    fn data_dirs_follow_the_variable_in_order() {
        assert_eq!(
            split_dirs(None),
            [PathBuf::from("/usr/local/share"), "/usr/share".into()]
        );
        assert_eq!(split_dirs(Some("")), split_dirs(None));
        let nixos = "/run/current-system/sw/share:/etc/profiles/per-user/me/share::relative:/run/current-system/sw/share";
        assert_eq!(
            split_dirs(Some(nixos)),
            [
                PathBuf::from("/run/current-system/sw/share"),
                "/etc/profiles/per-user/me/share".into()
            ]
        );
    }

    #[test]
    fn the_first_directory_shadows_a_file_of_the_same_name() {
        let root = std::env::temp_dir().join(format!("subline-files-in-{}", std::process::id()));
        let (a, b) = (root.join("a"), root.join("b"));
        for (dir, name) in [
            (&a, "subline.desktop"),
            (&b, "subline.desktop"),
            (&b, "niri.desktop"),
            (&b, "notes.txt"),
        ] {
            fs::create_dir_all(dir.join("wayland-sessions")).unwrap();
            fs::write(dir.join("wayland-sessions").join(name), "").unwrap();
        }
        let found = files_in(
            &[a.clone(), root.join("missing"), b.clone()],
            "wayland-sessions",
            "desktop",
        );
        assert_eq!(
            found,
            [
                a.join("wayland-sessions/subline.desktop"),
                b.join("wayland-sessions/niri.desktop")
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
