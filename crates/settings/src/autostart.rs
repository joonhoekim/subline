//! 로그인할 때 시작: XDG autostart entries, the user's ($XDG_CONFIG_HOME/autostart) over the
//! system's ($XDG_CONFIG_DIRS/autostart) by file name. A system entry is turned off by a copy
//! in the user's folder with Hidden=true, and on again by removing that copy. subline's session
//! starts them through systemd's xdg-autostart generator, so a change shows at the next login.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};

use crate::ui::{Row, Rows, Ui};

/// The `[Desktop Entry]` group's keys.
pub fn entry_keys(text: &str) -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
        } else if inside && let Some((k, v)) = line.split_once('=') {
            keys.entry(k.trim().to_owned()).or_insert_with(|| v.trim().to_owned());
        }
    }
    keys
}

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
    let list = |key: &str| keys.get(key).map(|v| v.split(';').filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>());
    if list("OnlyShowIn").is_some_and(|only| !only.iter().any(|d| desktops.contains(d))) {
        return false;
    }
    if list("NotShowIn").is_some_and(|not| not.iter().any(|d| desktops.contains(d))) {
        return false;
    }
    !keys.contains_key("X-GNOME-Autostart-Phase") && !truthy(keys, "X-systemd-skip") && keys.get("Type").is_none_or(|t| t == "Application")
}

/// A localized key: `Name[ko_KR]`, `Name[ko]`, then `Name`.
fn localized(keys: &BTreeMap<String, String>, key: &str, languages: &[String]) -> Option<String> {
    languages.iter().find_map(|l| keys.get(&format!("{key}[{l}]"))).or_else(|| keys.get(key)).cloned()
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
        let user = std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| glib::home_dir().join(".config"));
        let system = std::env::var("XDG_CONFIG_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
        Dirs { user: user.join("autostart"), system: system.split(':').filter(|s| !s.is_empty()).map(|d| Path::new(d).join("autostart")).collect() }
    }

    fn system_file(&self, file: &str) -> Option<String> {
        self.system.iter().find_map(|d| std::fs::read_to_string(d.join(file)).ok())
    }
}

fn desktop_files(dir: &Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    read.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".desktop")).collect()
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
            if !applies(&keys, desktops) || keys.get("TryExec").is_some_and(|t| glib::find_program_in_path(t).is_none()) {
                return None;
            }
            Some(Entry {
                name: localized(&keys, "Name", languages).unwrap_or_else(|| file.trim_end_matches(".desktop").to_owned()),
                comment: localized(&keys, "Comment", languages).unwrap_or_default(),
                icon: keys.get("Icon").cloned().unwrap_or_default(),
                enabled: !truthy(&keys, "Hidden"),
                own,
                file,
            })
        })
        .collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.file.cmp(&b.file)));
    list
}

/// What turning an entry on or off does to the user's file: `Some(text)` writes it, `None`
/// removes it.
pub fn toggled(user: Option<&str>, system: Option<&str>, on: bool) -> Option<String> {
    match (user, system, on) {
        (_, Some(system), false) => Some(set_hidden(user.unwrap_or(system), true)),
        (Some(user), Some(system), true) if set_hidden(user, true) == set_hidden(system, true) => None,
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

/// Where an installed app's desktop file is, by its id.
fn desktop_file(id: &str) -> Option<PathBuf> {
    std::iter::once(glib::user_data_dir()).chain(glib::system_data_dirs()).map(|d| d.join("applications").join(id)).find(|p| p.is_file())
}

fn desktops() -> Vec<String> {
    let names: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().split(':').filter(|s| !s.is_empty()).map(str::to_owned).collect();
    if names.is_empty() { vec!["subline".to_owned()] } else { names }
}

fn languages() -> Vec<String> {
    glib::language_names().iter().map(|s| s.to_string()).collect()
}

struct AutoRow {
    row: adw::ActionRow,
    icon: gtk::Image,
    switch: gtk::Switch,
    remove: gtk::Button,
}

impl Row for AutoRow {
    fn row(&self) -> &adw::ActionRow {
        &self.row
    }
}

struct Page {
    ui: Ui,
    dirs: Dirs,
    rows: Rows<AutoRow>,
    entries: std::cell::RefCell<BTreeMap<String, Entry>>,
}

pub fn group(ui: &Ui, page: &adw::PreferencesPage) -> adw::PreferencesGroup {
    let rows = Rows::new("로그인할 때 시작", "로그인할 때 시작하는 앱이 없다");
    rows.group.set_description(Some("바꾼 것은 다음 로그인부터 적용된다."));
    let add = gtk::Button::from_icon_name("list-add-symbolic");
    add.add_css_class("flat");
    add.add_css_class("touch");
    add.set_tooltip_text(Some("앱 더하기"));
    rows.group.set_header_suffix(Some(&add));
    let group = rows.group.clone();
    let this = Rc::new(Page { ui: ui.clone(), dirs: Dirs::from_env(), rows, entries: Default::default() });
    {
        let me = this.clone();
        page.connect_map(move |_| me.refresh());
    }
    {
        let me = this.clone();
        add.connect_clicked(move |_| me.clone().add());
    }
    group
}

impl Page {
    fn refresh(self: &Rc<Self>) {
        let list = entries(&self.dirs, &desktops(), &languages());
        let keys: Vec<String> = list.iter().map(|e| e.file.clone()).collect();
        self.entries.replace(list.into_iter().map(|e| (e.file.clone(), e)).collect());
        let make = |file: &str| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let icon = gtk::Image::new();
            icon.set_pixel_size(32);
            row.add_prefix(&icon);
            let remove = gtk::Button::from_icon_name("user-trash-symbolic");
            remove.set_valign(gtk::Align::Center);
            remove.add_css_class("flat");
            remove.add_css_class("touch");
            remove.set_tooltip_text(Some("목록에서 빼기"));
            row.add_suffix(&remove);
            let switch = gtk::Switch::new();
            switch.set_valign(gtk::Align::Center);
            row.add_suffix(&switch);
            row.set_activatable_widget(Some(&switch));
            {
                let (me, file) = (self.clone(), file.to_owned());
                switch.connect_active_notify(move |switch| {
                    let on = switch.is_active();
                    if me.entries.borrow().get(&file).is_some_and(|e| e.enabled != on) {
                        if let Err(err) = set_enabled(&me.dirs, &file, on) {
                            me.ui.toast(&format!("바꾸지 못했다: {err}"));
                        }
                        let me = me.clone();
                        glib::idle_add_local_once(move || me.refresh());
                    }
                });
            }
            {
                let (me, file) = (self.clone(), file.to_owned());
                remove.connect_clicked(move |_| me.remove(&file));
            }
            AutoRow { row, icon, switch, remove }
        };
        let update = |file: &str, r: &AutoRow| {
            let entries = self.entries.borrow();
            let Some(e) = entries.get(file) else { return };
            r.row.set_title(&e.name);
            r.row.set_subtitle(&e.comment);
            let theme = gtk::IconTheme::for_display(&r.row.display());
            r.icon.set_icon_name(Some(if !e.icon.is_empty() && theme.has_icon(&e.icon) { &e.icon } else { "application-x-executable" }));
            if r.switch.is_active() != e.enabled {
                r.switch.set_active(e.enabled);
            }
            r.remove.set_visible(e.own);
        };
        self.rows.show(&keys, make, update);
    }

    fn remove(self: &Rc<Self>, file: &str) {
        let path = self.dirs.user.join(file);
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        if let Err(err) = std::fs::remove_file(&path) {
            self.ui.toast(&format!("빼지 못했다: {err}"));
            return;
        }
        let name = self.entries.borrow().get(file).map(|e| e.name.clone()).unwrap_or_default();
        self.refresh();
        let me = self.clone();
        self.ui.toast_undo(&format!("{name}을(를) 뺐다"), move || {
            let _ = std::fs::write(&path, &text);
            me.refresh();
        });
    }

    /// Picks an installed app to start at login: its desktop file is copied in.
    fn add(self: Rc<Self>) {
        let mut apps: Vec<(gio::AppInfo, PathBuf)> = gio::AppInfo::all().into_iter().filter(|a| a.should_show()).filter_map(|a| Some((a.clone(), desktop_file(&a.id()?)?))).collect();
        apps.sort_by_key(|(a, _)| a.display_name().to_lowercase());
        let dialog = adw::Dialog::new();
        dialog.set_title("로그인할 때 시작할 앱");
        dialog.set_content_width(480);
        dialog.set_content_height(640);
        let entry = gtk::SearchEntry::new();
        entry.set_placeholder_text(Some("앱 찾기"));
        entry.set_hexpand(true);
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        list.set_valign(gtk::Align::Start);
        let mut rows = Vec::new();
        for (app, _) in &apps {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            row.set_title(&app.display_name());
            row.set_activatable(true);
            let icon = gtk::Image::new();
            icon.set_pixel_size(32);
            match app.icon() {
                Some(gicon) => icon.set_from_gicon(&gicon),
                None => icon.set_icon_name(Some("application-x-executable")),
            }
            row.add_prefix(&icon);
            list.append(&row);
            rows.push((row, app.display_name().to_lowercase()));
        }
        let rows = Rc::new(rows);
        {
            let rows = rows.clone();
            entry.connect_search_changed(move |entry| {
                let words: Vec<String> = entry.text().split_whitespace().map(str::to_lowercase).collect();
                for (row, name) in rows.iter() {
                    row.set_visible(words.iter().all(|w| name.contains(w.as_str())));
                }
            });
        }
        {
            let (me, dialog) = (self.clone(), dialog.clone());
            list.connect_row_activated(move |_, row| {
                let Some((app, source)) = usize::try_from(row.index()).ok().and_then(|i| apps.get(i)) else { return };
                dialog.close();
                let Some(name) = source.file_name() else { return };
                let target = me.dirs.user.join(name);
                let result = std::fs::create_dir_all(&me.dirs.user).and_then(|_| std::fs::read_to_string(source)).and_then(|text| std::fs::write(&target, set_hidden(&text, false)));
                match result {
                    Ok(()) => me.ui.toast(&format!("{}을(를) 로그인할 때 시작한다", app.display_name())),
                    Err(err) => me.ui.toast(&format!("더하지 못했다: {err}")),
                };
                me.refresh();
            });
        }
        let clamp = adw::Clamp::new();
        clamp.set_child(Some(&list));
        clamp.set_margin_top(12);
        clamp.set_margin_bottom(12);
        clamp.set_margin_start(12);
        clamp.set_margin_end(12);
        let scroll = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).vexpand(true).build();
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        bar.set_margin_start(12);
        bar.set_margin_end(12);
        bar.set_margin_bottom(6);
        bar.append(&entry);
        view.add_top_bar(&bar);
        view.set_content(Some(&scroll));
        dialog.set_child(Some(&view));
        self.ui.present(&dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: &str = "[Desktop Entry]\nType=Application\nName=Agent\nName[ko]=에이전트\nExec=agent\n\n[Desktop Action x]\nHidden=true\n";

    fn scratch(name: &str) -> Dirs {
        let base = std::env::temp_dir().join(format!("subline-autostart-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dirs = Dirs { user: base.join("user/autostart"), system: vec![base.join("xdg/autostart")] };
        std::fs::create_dir_all(&dirs.system[0]).unwrap();
        dirs
    }

    fn langs() -> Vec<String> {
        vec!["ko_KR".into(), "ko".into(), "C".into()]
    }

    #[test]
    fn hidden_goes_into_the_entry_group_only() {
        let off = set_hidden(SYSTEM, true);
        assert_eq!(entry_keys(&off).get("Hidden").map(String::as_str), Some("true"));
        assert!(off.contains("[Desktop Action x]\nHidden=true"), "other groups stay: {off}");
        assert_eq!(off.matches("Hidden=true").count(), 2);
        let on = set_hidden(&off, false);
        assert_eq!(entry_keys(&on).get("Hidden"), None);
        assert_eq!(set_hidden(&set_hidden(SYSTEM, true), true), set_hidden(SYSTEM, true));
        assert_eq!(entry_keys("[Desktop Entry]\nName=a\n[Other]\nName=b\n").get("Name").map(String::as_str), Some("a"));
    }

    #[test]
    fn which_entries_apply() {
        let d = |s: &str| vec![s.to_owned()];
        let keys = |t: &str| entry_keys(&format!("[Desktop Entry]\nType=Application\nName=a\n{t}\n"));
        assert!(applies(&keys(""), &d("subline")));
        assert!(!applies(&keys("OnlyShowIn=GNOME;"), &d("subline")));
        assert!(applies(&keys("OnlyShowIn=GNOME;subline;"), &d("subline")));
        assert!(!applies(&keys("NotShowIn=subline;"), &d("subline")));
        assert!(!applies(&keys("X-GNOME-Autostart-Phase=Initialization"), &d("subline")));
        assert!(!applies(&keys("X-systemd-skip=true"), &d("subline")));
    }

    #[test]
    fn turning_system_entries_off_and_on() {
        let dirs = scratch("system");
        std::fs::write(dirs.system[0].join("agent.desktop"), SYSTEM).unwrap();
        std::fs::write(dirs.system[0].join("gnome.desktop"), "[Desktop Entry]\nType=Application\nName=G\nExec=g\nOnlyShowIn=GNOME;\n").unwrap();
        let list = entries(&dirs, &["subline".into()], &langs());
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].name.as_str(), list[0].enabled, list[0].own), ("에이전트", true, false));

        set_enabled(&dirs, "agent.desktop", false).unwrap();
        let user = std::fs::read_to_string(dirs.user.join("agent.desktop")).unwrap();
        assert_eq!(user, set_hidden(SYSTEM, true));
        assert!(!entries(&dirs, &["subline".into()], &langs())[0].enabled);
        assert_eq!(std::fs::read_to_string(dirs.system[0].join("agent.desktop")).unwrap(), SYSTEM, "the system's file stays");

        set_enabled(&dirs, "agent.desktop", true).unwrap();
        assert!(!dirs.user.join("agent.desktop").exists(), "our copy goes");
        assert!(entries(&dirs, &["subline".into()], &langs())[0].enabled);
    }

    #[test]
    fn a_changed_user_copy_is_kept() {
        let dirs = scratch("changed");
        std::fs::write(dirs.system[0].join("agent.desktop"), SYSTEM).unwrap();
        std::fs::create_dir_all(&dirs.user).unwrap();
        let mine = "[Desktop Entry]\nType=Application\nName=Agent\nExec=agent --quiet\nHidden=true\n";
        std::fs::write(dirs.user.join("agent.desktop"), mine).unwrap();
        set_enabled(&dirs, "agent.desktop", true).unwrap();
        let text = std::fs::read_to_string(dirs.user.join("agent.desktop")).unwrap();
        assert!(text.contains("--quiet") && !text.contains("Hidden"), "{text}");
    }

    #[test]
    fn own_entries() {
        let dirs = scratch("own");
        std::fs::create_dir_all(&dirs.user).unwrap();
        std::fs::write(dirs.user.join("mine.desktop"), "[Desktop Entry]\nType=Application\nName=Mine\nExec=mine\n").unwrap();
        let list = entries(&dirs, &["subline".into()], &langs());
        assert_eq!((list[0].own, list[0].enabled), (true, true));
        set_enabled(&dirs, "mine.desktop", false).unwrap();
        assert!(!entries(&dirs, &["subline".into()], &langs())[0].enabled);
        set_enabled(&dirs, "mine.desktop", true).unwrap();
        assert!(dirs.user.join("mine.desktop").exists());
        assert!(entries(&dirs, &["subline".into()], &langs())[0].enabled);
    }
}
