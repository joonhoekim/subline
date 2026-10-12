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
    (settings.choice("workspaces.mode") == "grid").then(|| settings.default_grid_size())
}

/// Grid `g`'s (counted from 0) rows and columns, in grid mode.
fn grid_of(settings: &Settings, g: usize) -> Option<(usize, usize)> {
    (settings.choice("workspaces.mode") == "grid").then(|| settings.grid_size(g))
}

/// The sizes a grid can have of its own, as (rows, columns): odd, by columns then rows.
fn sizes() -> Vec<(usize, usize)> {
    let odd = || (1..=9).step_by(2);
    odd().flat_map(|columns| odd().map(move |rows| (rows, columns))).collect()
}

fn size_label((rows, columns): (usize, usize)) -> String {
    format!("{columns}칸 × {rows}줄")
}

/// The size row's choices: the shared size first, then `sizes()`.
fn size_labels(settings: &Settings) -> Vec<String> {
    std::iter::once(format!("기본 ({})", size_label(settings.default_grid_size()))).chain(sizes().into_iter().map(size_label)).collect()
}

/// Which of the size row's choices grid `g` has.
fn size_choice(settings: &Settings, g: usize) -> u32 {
    settings.grid_sizes.get(&(g + 1)).and_then(|s| sizes().iter().position(|t| t == s)).map_or(0, |i| i as u32 + 1)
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
    let size = adw::ComboRow::new();
    size.set_title("크기");
    size.set_subtitle("이 격자만의 칸 수와 줄 수. 기본은 위의 줄 수와 칸 수다. 줄이면 없어지는 칸의 창은 가장 가까운 칸으로 간다");
    let size_list = gtk::StringList::new(&[]);
    size.set_model(Some(&size_list));
    group.add(&size);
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
    {
        let (file, pick, filling) = (file.clone(), pick.clone(), filling.clone());
        size.connect_selected_notify(move |size| {
            if file.updating() || filling.get() {
                return;
            }
            let (grid, choice) = (pick.selected() as usize, size.selected() as usize);
            let size = choice.checked_sub(1).and_then(|i| sizes().get(i).copied());
            file.change(move |text| subline_config::edit_grid_size(text, grid, size));
        });
    }
    let fill: Rc<dyn Fn(&Settings, bool)> = {
        let (group, pick) = (group.clone(), pick.clone());
        Rc::new(move |settings: &Settings, switched: bool| {
            let g = pick.selected() as usize;
            let grid = grid_of(settings, g);
            filling.set(true);
            let labels = size_labels(settings);
            if size_list.string(0).is_none_or(|first| first != labels[0]) {
                size_list.splice(0, size_list.n_items(), &labels.iter().map(String::as_str).collect::<Vec<_>>());
            }
            size.set_selected(size_choice(settings, g));
            size.set_visible(grid.is_some());
            filling.set(false);
            group.set_description(Some(match grid {
                Some(_) => "오버뷰의 워크스페이스 목록에 보인다. 왼쪽 위 칸부터 줄마다 차례로 붙고(Mod+숫자와 같은 차례), 비워 두면 \"워크스페이스 N\"이다.",
                None => "오버뷰의 워크스페이스 목록에 보인다. 위에서부터 자리마다 붙고, 비워 두면 \"워크스페이스 N\"이다.",
            }));
            let wanted = wanted(settings, g);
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
    fn each_grid_picks_its_size() {
        let text = "[workspaces]\ncolumns = 5\nsize_2 = \"3x5\"\nsize_3 = \"4x4\"\n";
        let settings = Settings::parse(text).0;
        assert_eq!(size_labels(&settings)[0], "기본 (5칸 × 3줄)");
        assert_eq!(size_labels(&settings).len(), 26);
        assert_eq!(size_choice(&settings, 0), 0);
        let choice = size_choice(&settings, 1) as usize;
        assert_eq!(sizes()[choice - 1], (5, 3));
        assert_eq!(size_labels(&settings)[choice], "3칸 × 5줄");
        assert_eq!(sizes()[size_choice(&settings, 2) as usize - 1], (5, 5), "even rounds up");
        assert_eq!(grid_of(&settings, 1), Some((5, 3)));
        assert_eq!(grid_of(&Settings::parse("[workspaces]\nmode = \"fixed\"\nsize_2 = \"3x5\"\n").0, 1), None);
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
