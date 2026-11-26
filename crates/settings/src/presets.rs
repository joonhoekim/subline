//! The grid presets kept (saved from a grid's menu in the overview): each renamed or removed,
//! through the compositor that keeps them.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use subline_i18n::tr;
use subline_ipc::{PresetCommand, Request, Response};

use crate::{ipc, ui::Ui};

async fn ask(command: PresetCommand) -> Result<Vec<String>, String> {
    match ipc::ask_async(Request::Preset(command)).await? {
        Response::Presets(names) => Ok(names),
        other => Err(ipc::unexpected(other)),
    }
}

pub fn group(ui: &Ui) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("presets"));
    group.set_description(Some(&tr!("presets-about")));
    let rows: Rc<RefCell<Vec<adw::EntryRow>>> = Rc::default();
    refresh(ui, &group, &rows);
    group
}

fn refresh(ui: &Ui, group: &adw::PreferencesGroup, rows: &Rc<RefCell<Vec<adw::EntryRow>>>) {
    let (ui, group, rows) = (ui.clone(), group.clone(), rows.clone());
    glib::spawn_future_local(async move {
        let names = match ask(PresetCommand::List).await {
            Ok(names) => names,
            Err(err) => return ui.report(&tr!("presets-failed"), err),
        };
        for row in rows.borrow_mut().drain(..) {
            group.remove(&row);
        }
        if names.is_empty() {
            let row = adw::EntryRow::new();
            row.set_title(&tr!("presets-none"));
            row.set_editable(false);
            group.add(&row);
            rows.borrow_mut().push(row);
        }
        for name in names {
            let row = adw::EntryRow::new();
            row.set_title(&tr!("presets-name"));
            row.set_text(&name);
            row.set_show_apply_button(true);
            let remove = gtk::Button::from_icon_name("user-trash-symbolic");
            remove.set_tooltip_text(Some(&tr!("presets-remove")));
            remove.set_valign(gtk::Align::Center);
            remove.add_css_class("flat");
            row.add_suffix(&remove);
            {
                let (ui, group, rows, name) =
                    (ui.clone(), group.clone(), rows.clone(), name.clone());
                row.connect_apply(move |row| {
                    let to = row.text().trim().to_owned();
                    let (ui, group, rows, from) =
                        (ui.clone(), group.clone(), rows.clone(), name.clone());
                    glib::spawn_future_local(async move {
                        if to != from
                            && let Err(err) = ask(PresetCommand::Rename { from, to }).await
                        {
                            ui.report(&tr!("presets-failed"), err);
                        }
                        refresh(&ui, &group, &rows);
                    });
                });
            }
            {
                let (ui, group, rows, name) =
                    (ui.clone(), group.clone(), rows.clone(), name.clone());
                remove.connect_clicked(move |_| {
                    let (ui, group, rows, name) =
                        (ui.clone(), group.clone(), rows.clone(), name.clone());
                    glib::spawn_future_local(async move {
                        if let Err(err) = ask(PresetCommand::Remove { name }).await {
                            ui.report(&tr!("presets-failed"), err);
                        }
                        refresh(&ui, &group, &rows);
                    });
                });
            }
            group.add(&row);
            rows.borrow_mut().push(row);
        }
    });
}
