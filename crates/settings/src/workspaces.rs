//! How many workspaces there are, their names in the overview's list, and what happens at login.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use adw::prelude::*;

use crate::{file::Shared, knobs, pages::PAGES};

const ROWS: usize = 9;

pub fn page(file: &Shared, rows: &mut HashMap<&'static str, adw::ActionRow>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let index = crate::pages::find("workspaces").expect("a workspaces page");
    let (first, rest) = PAGES[index].groups.split_first().expect("the workspaces page's groups");
    page.add(&knobs::group(first, file, rows));
    let group = adw::PreferencesGroup::new();
    group.set_title("워크스페이스 이름");
    group.set_description(Some("오버뷰의 워크스페이스 목록에 보인다. 위에서부터 자리마다 붙고, 비워 두면 \"워크스페이스 N\"이다."));
    let names: Rc<RefCell<Vec<String>>> = Rc::default();
    let entries: Vec<adw::EntryRow> = (0..ROWS)
        .map(|i| {
            let row = adw::EntryRow::new();
            row.set_title(&format!("워크스페이스 {}", i + 1));
            let (file, names) = (file.clone(), names.clone());
            row.connect_changed(move |row| {
                if file.updating() {
                    return;
                }
                names.borrow_mut()[i] = row.text().to_string();
                let names = names.borrow().clone();
                file.change(move |text| subline_config::edit_workspace_names(text, &names));
            });
            group.add(&row);
            row
        })
        .collect();
    file.listen(move |settings| {
        let mut wanted = settings.workspace_names.clone();
        wanted.resize(ROWS.max(wanted.len()), String::new());
        let shown = match settings.choice("workspaces.mode") {
            "fixed" => settings.number("workspaces.count").round() as usize,
            _ => ROWS,
        };
        for (i, (row, name)) in entries.iter().zip(&wanted).enumerate() {
            row.set_visible(i < shown);
            let typing = row.root().and_then(|w| w.focus()).is_some_and(|f| f.is_ancestor(row));
            if !typing && row.text().trim() != name.trim() {
                row.set_text(name);
            }
        }
        let mut names = names.borrow_mut();
        *names = entries.iter().map(|r| r.text().to_string()).collect();
        names.extend(wanted.into_iter().skip(ROWS));
    });
    page.add(&group);
    for group in rest {
        page.add(&knobs::group(group, file, rows));
    }
    page
}
