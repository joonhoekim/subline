//! 내 명령: home's palette (`>`) lists them with the shell's actions; `[home] commands`, each a
//! name and a shell command, run in a terminal or not, added and taken out here.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use subline_config::commands::Command;
use subline_i18n::tr;

use crate::{file::Shared, ui::Rows, widgets::icon_button};

/// The command typed in the fields, when both have something.
pub fn typed(name: &str, run: &str, terminal: bool) -> Option<Command> {
    let (name, run) = (name.trim(), run.trim());
    (!name.is_empty() && !run.is_empty()).then(|| Command {
        name: name.to_owned(),
        run: run.to_owned(),
        terminal,
    })
}

fn key(command: &Command) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}",
        command.name, command.run, command.terminal
    )
}

/// The commands, and under them the fields for a new one.
pub fn groups(file: &Shared) -> [adw::PreferencesGroup; 2] {
    let rows: Rows = Rows::new(&tr!("commands-mine"), &tr!("commands-none")).ordered();
    rows.group.set_description(Some(&tr!("commands-about")));
    let mine = rows.group.clone();
    let commands: Rc<RefCell<Vec<Command>>> = Rc::default();
    let rows = Rc::new(rows);
    {
        let (commands, rows, file) = (commands.clone(), rows.clone(), file.clone());
        file.clone().listen(move |settings| {
            commands.replace(settings.commands.clone());
            let list = settings.commands.clone();
            let keys: Vec<String> = list.iter().map(key).collect();
            let make = |k: &str| {
                let command = list
                    .iter()
                    .find(|c| key(c) == k)
                    .cloned()
                    .unwrap_or_default();
                let row = adw::ActionRow::new();
                row.set_title(&command.name);
                let subtitle = if command.terminal {
                    tr!("commands-in-terminal", run = command.run.as_str())
                } else {
                    command.run.clone()
                };
                row.set_subtitle(&subtitle);
                let remove = icon_button("list-remove-symbolic", &tr!("commands-remove"));
                let (commands, file) = (commands.clone(), file.clone());
                remove.connect_clicked(move |_| {
                    let left: Vec<Command> = commands
                        .borrow()
                        .iter()
                        .filter(|c| **c != command)
                        .cloned()
                        .collect();
                    file.change(move |text| subline_config::commands::edit(text, &left));
                });
                row.add_suffix(&remove);
                row
            };
            rows.show(&keys, make, |_, _| {});
        });
    }

    let name = adw::EntryRow::new();
    name.set_title(&tr!("commands-name"));
    let run = adw::EntryRow::new();
    run.set_title(&tr!("commands-run"));
    let terminal = adw::SwitchRow::new();
    terminal.set_title(&tr!("commands-terminal"));
    let add = icon_button("list-add-symbolic", &tr!("commands-add"));
    add.set_valign(gtk::Align::Center);
    run.add_suffix(&add);
    {
        let (name, run, terminal, file) =
            (name.clone(), run.clone(), terminal.clone(), file.clone());
        add.connect_clicked(move |_| {
            let Some(command) = typed(&name.text(), &run.text(), terminal.is_active()) else {
                return;
            };
            let mut all = commands.borrow().clone();
            all.push(command);
            file.change(move |text| subline_config::commands::edit(text, &all));
            name.set_text("");
            run.set_text("");
            terminal.set_active(false);
        });
    }
    let new = adw::PreferencesGroup::new();
    new.set_title(&tr!("commands-new"));
    new.add(&name);
    new.add(&run);
    new.add(&terminal);
    [mine, new]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_a_command() {
        assert_eq!(
            typed(" NAS ", " ssh nas ", true),
            Some(Command {
                name: "NAS".into(),
                run: "ssh nas".into(),
                terminal: true
            })
        );
        assert_eq!(typed("", "x", false), None);
        assert_eq!(typed("x", "  ", false), None);
    }
}
