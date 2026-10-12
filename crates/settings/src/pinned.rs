//! 독에 고정한 앱: `[dock] pinned` as a list to order, trim and add to. The compositor's dock
//! writes the same key when apps are pinned or moved there, and each side follows the other.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gio, glib};

use crate::{
    autostart::entry_keys,
    file::Shared,
    ui::{Choice, Row, Rows, Ui},
};

/// An installed app as the dock knows it: its desktop file id without `.desktop`.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    pub id: String,
    pub wm_class: Option<String>,
}

/// The app a pinned entry (a desktop file id or a window's app_id) stands for, found the way
/// the dock finds it: by id, then StartupWMClass, then the ids' last segments.
pub fn find(apps: &[Known], entry: &str) -> Option<usize> {
    if entry.is_empty() {
        return None;
    }
    let lower = entry.to_lowercase();
    let last = |id: &str| id.rsplit('.').next().unwrap_or(id).to_owned();
    let ids: Vec<String> = apps.iter().map(|a| a.id.to_lowercase()).collect();
    let by = |f: &dyn Fn(usize) -> bool| (0..apps.len()).find(|&i| f(i));
    by(&|i| ids[i] == lower)
        .or_else(|| by(&|i| apps[i].wm_class.as_deref().is_some_and(|c| c.to_lowercase() == lower)))
        .or_else(|| by(&|i| last(&ids[i]) == lower || ids[i] == last(&lower)))
        .or_else(|| by(&|i| last(&ids[i]) == last(&lower)))
}

/// `pinned` with entry `i` moved one place toward the start (`up`) or the end.
pub fn moved(pinned: &[String], i: usize, up: bool) -> Vec<String> {
    let mut list = pinned.to_vec();
    let j = if up { i.checked_sub(1) } else { Some(i + 1) };
    if let Some(j) = j.filter(|&j| i < list.len() && j < list.len()) {
        list.swap(i, j);
    }
    list
}

/// `pinned` with app `app` at the end, or `None` when an entry already stands for it.
pub fn added(pinned: &[String], apps: &[Known], app: usize) -> Option<Vec<String>> {
    let id = &apps.get(app)?.id;
    if pinned.iter().any(|p| p == id || find(apps, p) == Some(app)) {
        return None;
    }
    let mut list = pinned.to_vec();
    list.push(id.clone());
    Some(list)
}

fn desktop_file(id: &str) -> Option<PathBuf> {
    std::iter::once(glib::user_data_dir()).chain(glib::system_data_dirs()).map(|d| d.join("applications").join(id)).find(|p| p.is_file())
}

fn wm_class(path: &Path) -> Option<String> {
    entry_keys(&std::fs::read_to_string(path).ok()?).remove("StartupWMClass")
}

/// The apps shown in the app grid, by name.
fn installed() -> Vec<(Known, gio::AppInfo)> {
    let mut apps: Vec<(Known, gio::AppInfo)> = gio::AppInfo::all()
        .into_iter()
        .filter(|a| a.should_show())
        .filter_map(|a| {
            let file = a.id()?.to_string();
            let id = file.strip_suffix(".desktop").unwrap_or(&file).to_owned();
            let wm_class = desktop_file(&file).and_then(|p| wm_class(&p));
            Some((Known { id, wm_class }, a))
        })
        .collect();
    apps.sort_by_key(|(_, a)| a.display_name().to_lowercase());
    apps
}

struct PinRow {
    row: adw::ActionRow,
    icon: gtk::Image,
    up: gtk::Button,
    down: gtk::Button,
}

impl Row for PinRow {
    fn row(&self) -> &adw::ActionRow {
        &self.row
    }
}

struct Pinned {
    ui: Ui,
    file: Shared,
    rows: Rows<PinRow>,
    apps: RefCell<Vec<(Known, gio::AppInfo)>>,
    pinned: RefCell<Vec<String>>,
}

fn button(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.set_valign(gtk::Align::Center);
    b.add_css_class("flat");
    b.add_css_class("touch");
    b.set_tooltip_text(Some(tip));
    b
}

pub fn group(ui: &Ui, file: &Shared, page: &adw::PreferencesPage) -> adw::PreferencesGroup {
    let rows = Rows::new("독에 고정한 앱", "고정한 앱이 없다").ordered();
    rows.group.set_description(Some("독의 구분선 앞에 이 차례로 놓인다. 독에서 아이콘을 길게 눌러 끌어도 바뀐다."));
    let add = button("list-add-symbolic", "앱 고정하기");
    rows.group.set_header_suffix(Some(&add));
    let group = rows.group.clone();
    let this = Rc::new(Pinned { ui: ui.clone(), file: file.clone(), rows, apps: Default::default(), pinned: Default::default() });
    {
        let me = this.clone();
        file.listen(move |settings| {
            me.pinned.replace(settings.dock_pinned.clone());
            me.refresh();
        });
    }
    {
        let me = this.clone();
        page.connect_map(move |_| {
            me.apps.replace(installed());
            me.refresh();
        });
    }
    {
        let me = this.clone();
        add.connect_clicked(move |_| me.clone().add());
    }
    group
}

impl Pinned {
    fn refresh(self: &Rc<Self>) {
        let keys = self.pinned.borrow().clone();
        let make = |entry: &str| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let icon = gtk::Image::new();
            icon.set_pixel_size(32);
            row.add_prefix(&icon);
            let (up, down, remove) = (button("go-up-symbolic", "앞으로"), button("go-down-symbolic", "뒤로"), button("user-trash-symbolic", "고정 해제"));
            for b in [&up, &down, &remove] {
                row.add_suffix(b);
            }
            for (b, up) in [(&up, true), (&down, false)] {
                let (me, entry) = (self.clone(), entry.to_owned());
                b.connect_clicked(move |_| me.shift(&entry, up));
            }
            {
                let (me, entry) = (self.clone(), entry.to_owned());
                remove.connect_clicked(move |_| me.remove(&entry));
            }
            PinRow { row, icon, up, down }
        };
        let apps = self.apps.borrow();
        let known: Vec<Known> = apps.iter().map(|(k, _)| k.clone()).collect();
        let last = keys.len().saturating_sub(1);
        let update = |entry: &str, r: &PinRow| {
            let i = keys.iter().position(|k| k == entry).unwrap_or(0);
            r.up.set_sensitive(i > 0);
            r.down.set_sensitive(i < last);
            match find(&known, entry).map(|a| &apps[a].1) {
                Some(app) => {
                    r.row.set_title(&app.display_name());
                    r.row.set_subtitle("");
                    match app.icon() {
                        Some(gicon) => r.icon.set_from_gicon(&gicon),
                        None => r.icon.set_icon_name(Some("application-x-executable")),
                    }
                }
                None => {
                    r.row.set_title(entry);
                    r.row.set_subtitle(if apps.is_empty() { "" } else { "설치된 앱에서 찾지 못했다" });
                    r.icon.set_icon_name(Some("application-x-executable"));
                }
            }
        };
        self.rows.show(&keys, make, update);
    }

    fn write(self: &Rc<Self>, list: Vec<String>) {
        self.file.change(move |text| subline_config::edit_dock_pinned(text, &list));
    }

    fn shift(self: &Rc<Self>, entry: &str, up: bool) {
        let pinned = self.pinned.borrow().clone();
        let Some(i) = pinned.iter().position(|p| p == entry) else { return };
        self.write(moved(&pinned, i, up));
    }

    fn remove(self: &Rc<Self>, entry: &str) {
        let before = self.pinned.borrow().clone();
        let name = self.name_of(entry);
        self.write(before.iter().filter(|p| *p != entry).cloned().collect());
        let me = self.clone();
        self.ui.toast_undo(&format!("{name}을(를) 고정 해제했다"), move || me.write(before.clone()));
    }

    fn name_of(&self, entry: &str) -> String {
        let apps = self.apps.borrow();
        let known: Vec<Known> = apps.iter().map(|(k, _)| k.clone()).collect();
        find(&known, entry).map_or_else(|| entry.to_owned(), |a| apps[a].1.display_name().to_string())
    }

    fn add(self: Rc<Self>) {
        let apps = installed();
        let known: Vec<Known> = apps.iter().map(|(k, _)| k.clone()).collect();
        let pinned = self.pinned.borrow().clone();
        let offered: Vec<usize> = (0..apps.len()).filter(|&i| added(&pinned, &known, i).is_some()).collect();
        let names: Vec<String> = offered.iter().map(|&i| apps[i].1.display_name().to_lowercase()).collect();
        let rows = offered
            .iter()
            .map(|&i| {
                let app = &apps[i].1;
                let row = adw::ActionRow::new();
                row.set_use_markup(false);
                row.set_title(&app.display_name());
                let icon = gtk::Image::new();
                icon.set_pixel_size(32);
                match app.icon() {
                    Some(gicon) => icon.set_from_gicon(&gicon),
                    None => icon.set_icon_name(Some("application-x-executable")),
                }
                row.add_prefix(&icon);
                row
            })
            .collect();
        let choice = Choice {
            title: "독에 고정할 앱",
            placeholder: "앱 찾기",
            rows,
            filter: Box::new(move |query| {
                let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
                names.iter().enumerate().filter(|(_, n)| words.iter().all(|w| n.contains(w.as_str()))).map(|(i, _)| i).collect()
            }),
            current: None,
        };
        glib::spawn_future_local(async move {
            let Some(&app) = self.ui.choose(choice).await.and_then(|i| offered.get(i)) else { return };
            let pinned = self.pinned.borrow().clone();
            if let Some(list) = added(&pinned, &known, app) {
                self.write(list);
            }
            self.apps.replace(apps);
            self.refresh();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn apps() -> Vec<Known> {
        vec![
            Known { id: "org.gnome.Nautilus".into(), wm_class: None },
            Known { id: "firefox".into(), wm_class: Some("Firefox".into()) },
            Known { id: "foot".into(), wm_class: None },
        ]
    }

    #[test]
    fn entries_are_found_as_the_dock_finds_them() {
        let apps = apps();
        assert_eq!(find(&apps, "org.gnome.Nautilus"), Some(0));
        assert_eq!(find(&apps, "ORG.GNOME.NAUTILUS"), Some(0));
        assert_eq!(find(&apps, "firefox"), Some(1), "by id before the class");
        assert_eq!(find(&apps, "Nautilus"), Some(0), "the id's last segment");
        assert_eq!(find(&apps, "org.codeberg.dnkl.foot"), Some(2), "the app_id's last segment");
        assert_eq!(find(&apps, "gedit"), None);
        assert_eq!(find(&apps, ""), None);
        let classed = vec![Known { id: "org.mozilla.firefox".into(), wm_class: Some("Navigator".into()) }];
        assert_eq!(find(&classed, "navigator"), Some(0));
    }

    #[test]
    fn moving_stays_in_the_list() {
        let list = s(&["a", "b", "c"]);
        assert_eq!(moved(&list, 1, true), s(&["b", "a", "c"]));
        assert_eq!(moved(&list, 1, false), s(&["a", "c", "b"]));
        assert_eq!(moved(&list, 0, true), list);
        assert_eq!(moved(&list, 2, false), list);
        assert_eq!(moved(&list, 5, true), list);
    }

    #[test]
    fn adding_is_by_desktop_id_and_once() {
        let apps = apps();
        assert_eq!(added(&s(&["foot"]), &apps, 0), Some(s(&["foot", "org.gnome.Nautilus"])));
        assert_eq!(added(&s(&["nautilus"]), &apps, 0), None, "an app_id already stands for it");
        assert_eq!(added(&s(&["Firefox"]), &apps, 1), None);
        assert_eq!(added(&[], &apps, 9), None);
        let text = "# mine\n[dock]\npinned = [\"foot\"] # mine\n";
        let list = added(&s(&["foot"]), &apps, 1).unwrap();
        let out = subline_config::edit_dock_pinned(text, &moved(&list, 1, true)).unwrap();
        assert_eq!(subline_config::Settings::parse(&out).0.dock_pinned, ["firefox", "foot"]);
        assert!(out.contains("# mine\n[dock]") && out.ends_with("# mine\n"), "comments stay: {out}");
    }
}
