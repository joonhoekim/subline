//! 홈에서 숨긴 앱: `[home] hidden`, the desktop file ids home's grid and search leave out.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;

use crate::{
    file::Shared,
    installed,
    ui::{Row, Rows, Ui},
    widgets::{self, icon_button},
};

struct HiddenRow {
    row: adw::ActionRow,
    icon: gtk::Image,
}

impl Row for HiddenRow {
    fn row(&self) -> &adw::PreferencesRow {
        self.row.upcast_ref()
    }
}

struct Hidden {
    ui: Ui,
    file: Shared,
    rows: Rows<HiddenRow>,
    apps: RefCell<Vec<(String, gio::AppInfo)>>,
    hidden: RefCell<Vec<String>>,
}

/// The installed apps by their desktop file ids without `.desktop`.
fn installed() -> Vec<(String, gio::AppInfo)> {
    installed::list()
        .into_iter()
        .map(|app| {
            (
                app.id
                    .strip_suffix(".desktop")
                    .unwrap_or(&app.id)
                    .to_owned(),
                app.info,
            )
        })
        .collect()
}

/// `hidden` with `id` in it, or `None` when it already is.
pub fn added(hidden: &[String], id: &str) -> Option<Vec<String>> {
    if hidden.iter().any(|h| h.eq_ignore_ascii_case(id)) {
        return None;
    }
    let mut list = hidden.to_vec();
    list.push(id.to_owned());
    Some(list)
}

pub fn group(ui: &Ui, file: &Shared, page: &adw::PreferencesPage) -> adw::PreferencesGroup {
    let rows = Rows::new(&tr!("hidden-title"), &tr!("hidden-empty"));
    rows.group.set_description(Some(&tr!("hidden-about")));
    let add = icon_button("list-add-symbolic", &tr!("hidden-add"));
    rows.group.set_header_suffix(Some(&add));
    let group = rows.group.clone();
    let this = Rc::new(Hidden {
        ui: ui.clone(),
        file: file.clone(),
        rows,
        apps: Default::default(),
        hidden: Default::default(),
    });
    {
        let this = this.clone();
        file.listen(move |settings| {
            this.hidden.replace(settings.home_hidden.clone());
            this.render();
        });
    }
    {
        let this = this.clone();
        page.connect_map(move |_| {
            this.apps.replace(installed());
            this.render();
        });
    }
    {
        let this = this.clone();
        add.connect_clicked(move |_| this.clone().add());
    }
    group
}

impl Hidden {
    fn app(&self, id: &str) -> Option<gio::AppInfo> {
        self.apps
            .borrow()
            .iter()
            .find(|(a, _)| a.eq_ignore_ascii_case(id))
            .map(|(_, info)| info.clone())
    }

    fn render(self: &Rc<Self>) {
        let keys = self.hidden.borrow().clone();
        let make = |id: &str| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let icon = widgets::app_icon(None, None);
            row.add_prefix(&icon);
            let show = icon_button("view-reveal-symbolic", &tr!("hidden-show"));
            row.add_suffix(&show);
            let (this, id) = (self.clone(), id.to_owned());
            show.connect_clicked(move |_| this.remove(&id));
            HiddenRow { row, icon }
        };
        let none = self.apps.borrow().is_empty();
        let update = |id: &str, r: &HiddenRow| match self.app(id) {
            Some(app) => {
                r.row.set_title(&app.display_name());
                r.row.set_subtitle(id);
                widgets::set_app_icon(&r.icon, app.icon().as_ref(), None);
            }
            None => {
                r.row.set_title(id);
                r.row.set_subtitle(&if none {
                    String::new()
                } else {
                    tr!("pinned-not-installed")
                });
                widgets::set_app_icon(&r.icon, None, None);
            }
        };
        self.rows.show(&keys, make, update);
    }

    fn write(self: &Rc<Self>, list: Vec<String>) {
        self.file
            .change(move |text| subline_config::edit_home_hidden(text, &list));
    }

    fn remove(self: &Rc<Self>, id: &str) {
        let before = self.hidden.borrow().clone();
        let name = self
            .app(id)
            .map_or_else(|| id.to_owned(), |a| a.display_name().to_string());
        self.write(before.iter().filter(|h| *h != id).cloned().collect());
        let this = self.clone();
        self.ui
            .toast_undo(&tr!("hidden-shown", name = name), move || {
                this.write(before.clone())
            });
    }

    fn add(self: Rc<Self>) {
        let apps = installed();
        let hidden = self.hidden.borrow().clone();
        let offered: Vec<usize> = (0..apps.len())
            .filter(|&i| added(&hidden, &apps[i].0).is_some())
            .collect();
        let choice = installed::choice(tr!("hidden-choose"), offered.iter().map(|&i| &apps[i].1));
        glib::spawn_future_local(async move {
            let Some(&app) = self.ui.choose(choice).await.and_then(|i| offered.get(i)) else {
                return;
            };
            let hidden = self.hidden.borrow().clone();
            if let Some(list) = added(&hidden, &apps[app].0) {
                self.write(list);
            }
            self.apps.replace(apps);
            self.render();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_is_by_desktop_id_and_once() {
        let list = vec!["org.gnome.Settings".to_owned()];
        assert_eq!(added(&list, "org.gnome.settings"), None);
        let out = added(&list, "foot").unwrap();
        assert_eq!(out, ["org.gnome.Settings", "foot"]);
        let text = subline_config::edit_home_hidden("# mine\n", &out).unwrap();
        assert_eq!(subline_config::Settings::parse(&text).0.home_hidden, out);
    }
}
