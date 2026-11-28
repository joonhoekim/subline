//! The panel's world clocks: `[panel] clocks` as a list of time zone names to add to and trim.
//! The page holds the 상단 패널 knobs above it.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use subline_i18n::tr;

use crate::{file::Shared, ui::Rows, widgets::icon_button};

/// `clocks` with `name` at the end, trimmed; none for an empty name or one there already.
pub fn added(clocks: &[String], name: &str) -> Option<Vec<String>> {
    let name = name.trim();
    if name.is_empty() || clocks.iter().any(|c| c == name) {
        return None;
    }
    let mut list = clocks.to_vec();
    list.push(name.to_owned());
    Some(list)
}

pub fn page(ctx: &mut crate::pages::PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    ctx.add_groups(&page);
    let (list, add) = groups(ctx.file);
    page.add(&list);
    page.add(&add);
    page
}

fn groups(file: &Shared) -> (adw::PreferencesGroup, adw::PreferencesGroup) {
    let rows: Rows = Rows::new(&tr!("clocks-title"), &tr!("clocks-empty")).ordered();
    rows.group.set_description(Some(&tr!("clocks-about")));
    let list = rows.group.clone();
    let entry = adw::EntryRow::new();
    entry.set_title(&tr!("clocks-add"));
    entry.set_show_apply_button(true);
    let add = adw::PreferencesGroup::new();
    add.add(&entry);
    let clocks: Rc<RefCell<Vec<String>>> = Rc::default();
    let write = {
        let file = file.clone();
        move |list: Vec<String>| {
            file.change(move |text| subline_config::edit_panel_clocks(text, &list))
        }
    };
    {
        let (clocks, write) = (clocks.clone(), write.clone());
        file.listen(move |settings| {
            clocks.replace(settings.panel_clocks.clone());
            let make = |name: &str| {
                let row = adw::ActionRow::new();
                row.set_use_markup(false);
                let remove = icon_button("user-trash-symbolic", &tr!("clocks-remove"));
                row.add_suffix(&remove);
                let (clocks, write, name) = (clocks.clone(), write.clone(), name.to_owned());
                remove.connect_clicked(move |_| {
                    let list = clocks
                        .borrow()
                        .iter()
                        .filter(|c| **c != name)
                        .cloned()
                        .collect();
                    write(list);
                });
                row
            };
            rows.show(&settings.panel_clocks, make, |name, row| {
                row.set_title(name)
            });
        });
    }
    entry.connect_apply(move |entry| {
        if let Some(list) = added(&clocks.borrow(), &entry.text()) {
            write(list);
        }
        entry.set_text("");
    });
    (list, add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_is_added_once() {
        let list = vec!["Asia/Seoul".to_owned()];
        assert_eq!(
            added(&list, " Europe/London "),
            Some(vec!["Asia/Seoul".to_owned(), "Europe/London".to_owned()])
        );
        assert_eq!(added(&list, "Asia/Seoul"), None);
        assert_eq!(added(&list, "  "), None);
    }
}
