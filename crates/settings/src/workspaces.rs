//! How the workspaces are laid out, their names in the overview's list, and what happens at login.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use adw::prelude::*;
use subline_config::Settings;

use crate::{file::Shared, knobs, pages::PAGES};

/// Every cell of the largest grid can have a name.
const NAMES: usize = 81;

/// Grids are numbered 1 to 9, and each can have its cells' names whether it exists now or not.
const GRIDS: usize = 9;

/// What a row says in grid mode, where the count is of rows: (knob, title, subtitle).
const IN_GRID: &[(&str, &str, &str)] = &[
    ("workspaces.count", "줄 수", "격자의 줄 수, 홀수만. 로그인하면 가운데 칸에서 시작한다. 줄이면 없어지는 줄의 창은 가장 가까운 칸으로 간다"),
];

/// Knobs only one mode has: (knob, mode).
const ONLY_IN: &[(&str, &str)] = &[("workspaces.columns", "grid"), ("workspaces.default", "fixed")];

fn grid(settings: &Settings) -> Option<(usize, usize)> {
    (settings.choice("workspaces.mode") == "grid")
        .then(|| (settings.number("workspaces.count").round() as usize, settings.number("workspaces.columns").round() as usize))
}

/// A name row's title: in grid mode the cell's place too, counted the way Mod+number counts.
fn name_title(i: usize, grid: Option<(usize, usize)>) -> String {
    match grid {
        Some((_, columns)) => format!("워크스페이스 {} · {}줄 {}칸", i + 1, i / columns + 1, i % columns + 1),
        None => format!("워크스페이스 {}", i + 1),
    }
}

/// Grid `grid`'s cell names (counted from 0), one for every name row and the rest after.
fn wanted(settings: &Settings, grid: usize) -> Vec<String> {
    let mut wanted = settings.cell_names(grid).to_vec();
    wanted.resize(NAMES.max(wanted.len()), String::new());
    wanted
}

pub fn page(file: &Shared, rows: &mut HashMap<&'static str, adw::ActionRow>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let index = crate::pages::find("workspaces").expect("a workspaces page");
    let (first, rest) = PAGES[index].groups.split_first().expect("the workspaces page's groups");
    page.add(&knobs::group(first, file, rows));
    for &(key, title, about) in IN_GRID {
        let (row, knob) = (rows[key].clone(), subline_config::Knob::get(key).expect("a workspace knob"));
        file.listen(move |settings| {
            let (title, about) = if grid(settings).is_some() { (title, about) } else { (knob.title, knob.about) };
            row.set_title(title);
            if row.is_sensitive() {
                row.set_subtitle(&glib::markup_escape_text(about));
            }
        });
    }
    for &(key, mode) in ONLY_IN {
        let row = rows[key].clone();
        file.listen(move |settings| row.set_visible(settings.choice("workspaces.mode") == mode));
    }

    let group = adw::PreferencesGroup::new();
    group.set_title("워크스페이스 이름");
    let pick = adw::ComboRow::new();
    pick.set_title("격자");
    pick.set_subtitle("이름을 고칠 격자. 지금 없는 격자의 이름도 적어 둘 수 있다");
    let labels: Vec<String> = (1..=GRIDS).map(|g| format!("격자 {g}")).collect();
    pick.set_model(Some(&gtk::StringList::new(&labels.iter().map(String::as_str).collect::<Vec<_>>())));
    group.add(&pick);
    let names: Rc<RefCell<Vec<String>>> = Rc::default();
    let filling = Rc::new(Cell::new(false));
    let entries: Vec<adw::EntryRow> = (0..NAMES)
        .map(|i| {
            let row = adw::EntryRow::new();
            row.set_title(&name_title(i, None));
            let (file, names, pick, filling) = (file.clone(), names.clone(), pick.clone(), filling.clone());
            row.connect_changed(move |row| {
                if file.updating() || filling.get() {
                    return;
                }
                names.borrow_mut()[i] = row.text().to_string();
                let (names, grid) = (names.borrow().clone(), pick.selected() as usize);
                file.change(move |text| subline_config::edit_cell_names(text, grid, &names));
            });
            group.add(&row);
            row
        })
        .collect();
    let fill: Rc<dyn Fn(&Settings, bool)> = {
        let (group, pick) = (group.clone(), pick.clone());
        Rc::new(move |settings: &Settings, switched: bool| {
            let grid = grid(settings);
            group.set_description(Some(match grid {
                Some(_) => "오버뷰의 워크스페이스 목록에 보인다. 왼쪽 위 칸부터 줄마다 차례로 붙고(Mod+숫자와 같은 차례), 비워 두면 \"워크스페이스 N\"이다.",
                None => "오버뷰의 워크스페이스 목록에 보인다. 위에서부터 자리마다 붙고, 비워 두면 \"워크스페이스 N\"이다.",
            }));
            let wanted = wanted(settings, pick.selected() as usize);
            let shown = match (settings.choice("workspaces.mode"), grid) {
                (_, Some((rows, columns))) => rows * columns,
                ("fixed", _) => settings.number("workspaces.count").round() as usize,
                _ => 9,
            };
            filling.set(true);
            for (i, (row, name)) in entries.iter().zip(&wanted).enumerate() {
                row.set_visible(i < shown);
                row.set_title(&name_title(i, grid));
                let typing = !switched && row.root().and_then(|w| w.focus()).is_some_and(|f| f.is_ancestor(row));
                if !typing && row.text().trim() != name.trim() {
                    row.set_text(name);
                }
            }
            filling.set(false);
            let mut names = names.borrow_mut();
            *names = entries.iter().map(|r| r.text().to_string()).collect();
            names.extend(wanted.into_iter().skip(NAMES));
        })
    };
    {
        let fill = fill.clone();
        file.listen(move |settings| fill(settings, false));
    }
    {
        let file = file.clone();
        pick.connect_selected_notify(move |_| fill(&file.settings(), true));
    }
    page.add(&group);
    for group in rest {
        page.add(&knobs::group(group, file, rows));
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_names_tell_the_cell() {
        assert_eq!(name_title(4, Some((3, 3))), "워크스페이스 5 · 2줄 2칸");
        assert_eq!(name_title(2, None), "워크스페이스 3");
    }

    #[test]
    fn each_grid_has_its_names() {
        let text = "[workspaces]\nnames = [\"메일\"]\nnames_3 = [\"\", \"음악\"]\n";
        let settings = Settings::parse(text).0;
        assert_eq!(wanted(&settings, 0)[..2], ["메일", ""]);
        assert_eq!(wanted(&settings, 2)[..2], ["", "음악"]);
        assert!(wanted(&settings, 8).iter().all(String::is_empty));
        assert_eq!(wanted(&settings, 8).len(), NAMES);
        let mut names = wanted(&settings, 2);
        names[0] = "문서".into();
        let out = subline_config::edit_cell_names(text, 2, &names).unwrap();
        let settings = Settings::parse(&out).0;
        assert_eq!(settings.cell_names(2), ["문서", "음악"]);
        assert_eq!(settings.cell_names(0), ["메일"]);
    }
}
