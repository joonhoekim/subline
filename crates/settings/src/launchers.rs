//! 직접 만든 앱: apps made here from a name and a command, as desktop entries in the user's
//! applications folder (entries.rs). Home and the dock follow that folder at once.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use subline_i18n::tr;

use crate::{
    ui::{Row, Rows, Ui},
    widgets::{self, icon_button},
};

mod entries;

use entries::*;

fn set_icon(image: &gtk::Image, icon: &str) {
    let icon = icon.trim();
    if icon.starts_with('/') && std::path::Path::new(icon).is_file() {
        image.set_from_file(Some(icon));
    } else {
        widgets::set_app_icon(image, None, Some(icon));
    }
}

struct LauncherRow {
    row: adw::ActionRow,
    icon: gtk::Image,
}

impl Row for LauncherRow {
    fn row(&self) -> &adw::PreferencesRow {
        self.row.upcast_ref()
    }
}

struct Page {
    ui: Ui,
    rows: Rows<LauncherRow>,
    launchers: RefCell<BTreeMap<String, Launcher>>,
}

pub fn group(ui: &Ui, page: &adw::PreferencesPage) -> adw::PreferencesGroup {
    let rows = Rows::new(&tr!("launchers-title"), &tr!("launchers-empty"));
    rows.group.set_description(Some(&tr!("launchers-about")));
    let add = icon_button("list-add-symbolic", &tr!("launchers-add"));
    rows.group.set_header_suffix(Some(&add));
    let group = rows.group.clone();
    let this = Rc::new(Page {
        ui: ui.clone(),
        rows,
        launchers: Default::default(),
    });
    {
        let this = this.clone();
        page.connect_map(move |_| this.refresh());
    }
    {
        let this = this.clone();
        add.connect_clicked(move |_| this.clone().edit(None));
    }
    group
}

impl Page {
    fn refresh(self: &Rc<Self>) {
        let list = list(&user_dir());
        let keys: Vec<String> = list.iter().map(|(file, _)| file.clone()).collect();
        self.launchers.replace(list.into_iter().collect());
        let make = |file: &str| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let icon = widgets::app_icon(None, None);
            row.add_prefix(&icon);
            let remove = icon_button("user-trash-symbolic", &tr!("launchers-remove"));
            row.add_suffix(&remove);
            let edit = icon_button("document-edit-symbolic", &tr!("launchers-edit"));
            row.add_suffix(&edit);
            row.set_activatable_widget(Some(&edit));
            {
                let (this, file) = (self.clone(), file.to_owned());
                edit.connect_clicked(move |_| this.clone().edit(Some(file.clone())));
            }
            {
                let (this, file) = (self.clone(), file.to_owned());
                remove.connect_clicked(move |_| this.remove(&file));
            }
            LauncherRow { row, icon }
        };
        let update = |file: &str, r: &LauncherRow| {
            let launchers = self.launchers.borrow();
            let Some(l) = launchers.get(file) else { return };
            r.row.set_title(&l.name);
            r.row.set_subtitle(&if runnable(&l.command) {
                l.command.clone()
            } else {
                tr!("launchers-not-found", command = l.command.clone())
            });
            set_icon(&r.icon, &l.icon);
        };
        self.rows.show(&keys, make, update);
    }

    fn remove(self: &Rc<Self>, file: &str) {
        let path = user_dir().join(file);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        if let Err(err) = std::fs::remove_file(&path) {
            self.ui.report(&tr!("launchers-remove-failed"), err);
            return;
        }
        let name = self
            .launchers
            .borrow()
            .get(file)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        self.refresh();
        let this = self.clone();
        self.ui
            .toast_undo(&tr!("launchers-removed", name = name), move || {
                if let Err(err) = subline_config::file::write_atomic(&path, &text) {
                    this.ui.report(&tr!("launchers-save-failed"), err);
                }
                this.refresh();
            });
    }

    /// Makes a new launcher, or changes the one in `file`.
    fn edit(self: Rc<Self>, file: Option<String>) {
        let old = file
            .as_ref()
            .and_then(|f| self.launchers.borrow().get(f).cloned())
            .unwrap_or_default();
        let heading = if file.is_some() {
            tr!("launchers-edit")
        } else {
            tr!("launchers-add")
        };
        let dialog = self.ui.dialog(&heading, &tr!("launchers-dialog-about"));
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        let entry = |title: String, text: &str| {
            let row = adw::EntryRow::new();
            row.set_title(&title);
            row.set_text(text);
            list.append(&row);
            row
        };
        let name = entry(tr!("launchers-name"), &old.name);
        let command = entry(tr!("launchers-command"), &old.command);
        let icon = entry(tr!("launchers-icon"), &old.icon);
        let preview = widgets::app_icon(None, None);
        set_icon(&preview, &old.icon);
        icon.add_suffix(&preview);
        let terminal = adw::SwitchRow::new();
        terminal.set_title(&tr!("launchers-terminal"));
        terminal.set_subtitle(&tr!("launchers-terminal-about"));
        terminal.set_active(old.terminal);
        list.append(&terminal);
        dialog.set_extra_child(Some(&list));
        dialog.add_responses(&[
            ("cancel", &tr!("ui-cancel")),
            ("save", &tr!("launchers-save")),
        ]);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        let valid = {
            let (name, command, dialog) = (name.clone(), command.clone(), dialog.clone());
            move || {
                dialog.set_response_enabled(
                    "save",
                    !name.text().trim().is_empty() && !command.text().trim().is_empty(),
                )
            }
        };
        valid();
        for row in [&name, &command] {
            let valid = valid.clone();
            row.connect_changed(move |_| valid());
        }
        {
            let preview = preview.clone();
            icon.connect_changed(move |row| set_icon(&preview, &row.text()));
        }
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&self.ui.window)).await != "save" {
                return;
            }
            let launcher = Launcher {
                name: name.text().trim().to_owned(),
                command: command.text().trim().to_owned(),
                icon: icon.text().trim().to_owned(),
                terminal: terminal.is_active(),
            };
            let dir = user_dir();
            let file = file.unwrap_or_else(|| file_name(&launcher.name, |f| dir.join(f).exists()));
            let old = std::fs::read_to_string(dir.join(&file)).ok();
            match subline_config::file::write_atomic(
                &dir.join(&file),
                &to_entry(&launcher, old.as_deref()),
            ) {
                Ok(()) if runnable(&launcher.command) => {
                    self.ui
                        .toast(&tr!("launchers-saved", name = launcher.name.clone()));
                }
                Ok(()) => {
                    self.ui.toast(&tr!(
                        "launchers-saved-not-found",
                        name = launcher.name.clone()
                    ));
                }
                Err(err) => self.ui.report(&tr!("launchers-save-failed"), err),
            }
            self.refresh();
        });
    }
}
