//! 로그인할 때 시작: XDG autostart entries, the user's ($XDG_CONFIG_HOME/autostart) over the
//! system's ($XDG_CONFIG_DIRS/autostart) by file name. A system entry is turned off by a copy
//! in the user's folder with Hidden=true, and on again by removing that copy. subline's session
//! starts them through systemd's xdg-autostart generator, so a change shows at the next login.

use std::{collections::BTreeMap, path::PathBuf, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;

use crate::{
    installed,
    ui::{Row, Rows, Ui},
    widgets::{self, icon_button},
};

mod entries;

use entries::*;

fn desktops() -> Vec<String> {
    let names: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if names.is_empty() {
        vec!["subline".to_owned()]
    } else {
        names
    }
}

fn languages() -> Vec<String> {
    glib::language_names()
        .iter()
        .map(|s| s.to_string())
        .collect()
}

struct AutoRow {
    row: adw::ActionRow,
    icon: gtk::Image,
    switch: gtk::Switch,
    remove: gtk::Button,
}

impl Row for AutoRow {
    fn row(&self) -> &adw::PreferencesRow {
        self.row.upcast_ref()
    }
}

struct Page {
    ui: Ui,
    dirs: Dirs,
    rows: Rows<AutoRow>,
    entries: std::cell::RefCell<BTreeMap<String, Entry>>,
}

pub fn group(ui: &Ui, page: &adw::PreferencesPage) -> adw::PreferencesGroup {
    let rows = Rows::new(&tr!("autostart-title"), &tr!("autostart-empty"));
    rows.group.set_description(Some(&tr!("autostart-about")));
    let add = icon_button("list-add-symbolic", &tr!("autostart-add"));
    rows.group.set_header_suffix(Some(&add));
    let group = rows.group.clone();
    let this = Rc::new(Page {
        ui: ui.clone(),
        dirs: Dirs::from_env(),
        rows,
        entries: Default::default(),
    });
    {
        let this = this.clone();
        page.connect_map(move |_| this.refresh());
    }
    {
        let this = this.clone();
        add.connect_clicked(move |_| this.clone().add());
    }
    group
}

impl Page {
    fn refresh(self: &Rc<Self>) {
        let list = entries(&self.dirs, &desktops(), &languages());
        let keys: Vec<String> = list.iter().map(|e| e.file.clone()).collect();
        self.entries
            .replace(list.into_iter().map(|e| (e.file.clone(), e)).collect());
        let make = |file: &str| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let icon = widgets::app_icon(None, None);
            row.add_prefix(&icon);
            let remove = icon_button("user-trash-symbolic", &tr!("autostart-remove"));
            row.add_suffix(&remove);
            let switch = gtk::Switch::new();
            switch.set_valign(gtk::Align::Center);
            row.add_suffix(&switch);
            row.set_activatable_widget(Some(&switch));
            {
                let (this, file) = (self.clone(), file.to_owned());
                switch.connect_active_notify(move |switch| {
                    let on = switch.is_active();
                    if this
                        .entries
                        .borrow()
                        .get(&file)
                        .is_some_and(|e| e.enabled != on)
                    {
                        if let Err(err) = set_enabled(&this.dirs, &file, on) {
                            this.ui.report(&tr!("autostart-change-failed"), err);
                        }
                        let this = this.clone();
                        glib::idle_add_local_once(move || this.refresh());
                    }
                });
            }
            {
                let (this, file) = (self.clone(), file.to_owned());
                remove.connect_clicked(move |_| this.remove(&file));
            }
            AutoRow {
                row,
                icon,
                switch,
                remove,
            }
        };
        let update = |file: &str, r: &AutoRow| {
            let entries = self.entries.borrow();
            let Some(e) = entries.get(file) else { return };
            r.row.set_title(&e.name);
            r.row.set_subtitle(&e.comment);
            widgets::set_app_icon(&r.icon, None, Some(&e.icon));
            if r.switch.is_active() != e.enabled {
                r.switch.set_active(e.enabled);
            }
            r.remove.set_visible(e.own);
        };
        self.rows.show(&keys, make, update);
    }

    fn remove(self: &Rc<Self>, file: &str) {
        let path = self.dirs.user.join(file);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        if let Err(err) = std::fs::remove_file(&path) {
            self.ui.report(&tr!("autostart-remove-failed"), err);
            return;
        }
        let name = self
            .entries
            .borrow()
            .get(file)
            .map(|e| e.name.clone())
            .unwrap_or_default();
        self.refresh();
        let this = self.clone();
        self.ui
            .toast_undo(&tr!("autostart-removed", name = name), move || {
                if let Err(err) = std::fs::write(&path, &text) {
                    this.ui.report(&tr!("autostart-undo-failed"), err);
                }
                this.refresh();
            });
    }

    /// Picks an installed app to start at login: its desktop file is copied in.
    fn add(self: Rc<Self>) {
        let apps: Vec<(gio::AppInfo, PathBuf)> = installed::list()
            .into_iter()
            .filter_map(|a| Some((a.info, a.path?)))
            .collect();
        let choice = installed::choice(tr!("autostart-choose"), apps.iter().map(|(a, _)| a));
        glib::spawn_future_local(async move {
            let Some((app, source)) = self.ui.choose(choice).await.and_then(|i| apps.get(i)) else {
                return;
            };
            let Some(name) = source.file_name() else {
                return;
            };
            let target = self.dirs.user.join(name);
            let result = std::fs::create_dir_all(&self.dirs.user)
                .and_then(|_| std::fs::read_to_string(source))
                .and_then(|text| std::fs::write(&target, set_hidden(&text, false)));
            match result {
                Ok(()) => {
                    self.ui.toast(&tr!(
                        "autostart-added",
                        name = app.display_name().to_string()
                    ));
                }
                Err(err) => self.ui.report(&tr!("autostart-add-failed"), err),
            };
            self.refresh();
        });
    }
}
