//! The apps installed, as the app grid shows them, their desktop files, and a list to pick one
//! from.

use std::{collections::BTreeMap, path::PathBuf};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;

use crate::{ui::Choice, widgets};

pub struct App {
    pub info: gio::AppInfo,
    /// The desktop file's name, with `.desktop`.
    pub id: String,
    pub path: Option<PathBuf>,
}

/// Where an installed app's desktop file is, by its id.
pub fn desktop_file(id: &str) -> Option<PathBuf> {
    std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .map(|d| d.join("applications").join(id))
        .find(|p| p.is_file())
}

/// The `[Desktop Entry]` group's keys.
pub fn entry_keys(text: &str) -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
        } else if inside && let Some((k, v)) = line.split_once('=') {
            keys.entry(k.trim().to_owned())
                .or_insert_with(|| v.trim().to_owned());
        }
    }
    keys
}

/// Whether the app grid shows an entry: as GIO would, but another desktop's apps (OnlyShowIn)
/// too.
pub fn shown(keys: &BTreeMap<String, String>) -> bool {
    let yes = |k: &str| keys.get(k).is_some_and(|v| v == "true");
    let not_here = keys
        .get("NotShowIn")
        .is_some_and(|v| v.split(';').any(|d| d.eq_ignore_ascii_case("subline")));
    keys.get("Type").is_some_and(|t| t == "Application")
        && !yes("NoDisplay")
        && !yes("Hidden")
        && !not_here
}

/// The apps shown in the app grid, by name.
pub fn list() -> Vec<App> {
    let mut apps: Vec<App> = gio::AppInfo::all()
        .into_iter()
        .filter_map(|info| {
            let id = info.id()?.to_string();
            let path = desktop_file(&id);
            let keys = path
                .as_deref()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|t| entry_keys(&t));
            keys.map_or(info.should_show(), |k| shown(&k))
                .then_some(App { info, id, path })
        })
        .collect();
    apps.sort_by_key(|a| a.info.display_name().to_lowercase());
    apps
}

/// A list of apps to pick one from, found by name.
pub fn choice<'a>(title: String, apps: impl IntoIterator<Item = &'a gio::AppInfo>) -> Choice {
    let (rows, names) = apps
        .into_iter()
        .map(|app| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            row.set_title(&app.display_name());
            row.add_prefix(&widgets::app_icon(app.icon().as_ref(), None));
            (row, app.display_name().to_lowercase())
        })
        .unzip();
    Choice {
        title,
        placeholder: tr!("apps-find"),
        rows,
        filter: widgets::words_filter(names),
        current: None,
        sections: Vec::new(),
        found_only_from: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_desktops_apps_are_shown() {
        let shown = |text: &str| {
            shown(&entry_keys(&format!(
                "[Desktop Entry]\nType=Application\nName=A\n{text}"
            )))
        };
        assert!(shown(""));
        assert!(shown("OnlyShowIn=GNOME;\n"));
        assert!(!shown("NoDisplay=true\n"));
        assert!(!shown("NotShowIn=KDE;subline;\n"));
        assert!(!super::shown(&entry_keys(
            "[Desktop Entry]\nType=Link\nName=L\n"
        )));
    }
}
