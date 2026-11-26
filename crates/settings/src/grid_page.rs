//! The grid and the cell pages: the grid's size, a size of each grid's own and the presets kept;
//! the cells' names in the overview's list, what an empty one shows, where a login starts and how
//! moving between them looks.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use subline_config::Settings;
use subline_i18n::tr;

use crate::{
    pages::PageCtx,
    widgets::{combo_list, combo_row, is_editing},
};

/// Every cell of the largest grid can have a name.
const NAMES: usize = 81;

/// Grids are numbered 1 to 9, and each can have its cells' names whether it exists now or not.
const GRIDS: usize = 9;

/// The sizes a grid can have of its own, as (rows, columns): odd, by columns then rows.
fn sizes() -> Vec<(usize, usize)> {
    let odd = || (1..=9).step_by(2);
    odd()
        .flat_map(|columns| odd().map(move |rows| (rows, columns)))
        .collect()
}

fn size_label((rows, columns): (usize, usize)) -> String {
    tr!("workspaces-size", columns = columns, rows = rows)
}

/// The size row's choices: the shared size first, then `sizes()`.
fn size_labels(settings: &Settings) -> Vec<String> {
    std::iter::once(tr!(
        "workspaces-size-default",
        size = size_label(settings.default_grid_size())
    ))
    .chain(sizes().into_iter().map(size_label))
    .collect()
}

/// Which of the size row's choices grid `g` has.
fn size_choice(settings: &Settings, g: usize) -> u32 {
    settings
        .grid_sizes
        .get(&(g + 1))
        .and_then(|s| sizes().iter().position(|t| t == s))
        .map_or(0, |i| i as u32 + 1)
}

/// A name row's title: the cell's number and place, counted the way Mod+number counts.
fn name_title(i: usize, (_, columns): (usize, usize)) -> String {
    tr!(
        "workspaces-name-cell",
        n = i + 1,
        row = i / columns + 1,
        column = i % columns + 1
    )
}

/// Grid `grid`'s cell names (counted from 0), one for every name row and the rest after.
fn wanted(settings: &Settings, grid: usize) -> Vec<String> {
    let mut wanted = settings.cell_names(grid).to_vec();
    wanted.resize(NAMES.max(wanted.len()), String::new());
    wanted
}

/// The grid page: its knobs, then a grid picked and the size of its own, then the presets.
pub fn grid(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    ctx.add_groups(&page);
    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("grid-each"));
    let pick = grid_pick(&tr!("grid-each-about"));
    group.add(&pick);
    let size = combo_row(&tr!("workspaces-grid-size"), &[] as &[&str], None);
    size.set_subtitle(&tr!("workspaces-grid-size-about"));
    let size_list = combo_list(&size);
    group.add(&size);
    let filling = Rc::new(Cell::new(false));
    let file = ctx.file;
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
    let fill: Rc<dyn Fn(&Settings)> = {
        let pick = pick.clone();
        Rc::new(move |settings: &Settings| {
            let g = pick.selected() as usize;
            filling.set(true);
            let labels = size_labels(settings);
            if size_list.string(0).is_none_or(|first| first != labels[0]) {
                size_list.splice(
                    0,
                    size_list.n_items(),
                    &labels.iter().map(String::as_str).collect::<Vec<_>>(),
                );
            }
            size.set_selected(size_choice(settings, g));
            filling.set(false);
        })
    };
    {
        let fill = fill.clone();
        file.listen(move |settings| fill(settings));
    }
    {
        let file = file.clone();
        pick.connect_selected_notify(move |_| fill(&file.settings()));
    }
    page.add(&group);
    page.add(&crate::presets::group(ctx.ui));
    page
}

/// Grids 1 to 9 to pick one from, whether it exists now or not.
fn grid_pick(about: &str) -> adw::ComboRow {
    let labels: Vec<String> = (1..=GRIDS)
        .map(|g| tr!("workspaces-grid-n", n = g))
        .collect();
    let pick = combo_row(&tr!("workspaces-grid"), &labels, None);
    pick.set_subtitle(about);
    pick
}

/// The cell page: a grid picked and its cells' names, then the page's knobs.
pub fn cell(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let file = ctx.file;
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("workspaces-names"));
    group.set_description(Some(&tr!("workspaces-names-about-grid")));
    let pick = grid_pick(&tr!("workspaces-grid-about"));
    group.add(&pick);
    let names: Rc<RefCell<Vec<String>>> = Rc::default();
    let filling = Rc::new(Cell::new(false));
    let first_size = file.settings().grid_size(0);
    let entries: Vec<adw::EntryRow> = (0..NAMES)
        .map(|i| {
            let row = adw::EntryRow::new();
            row.set_title(&name_title(i, first_size));
            let (file, names, pick, filling) =
                (file.clone(), names.clone(), pick.clone(), filling.clone());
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
        let pick = pick.clone();
        Rc::new(move |settings: &Settings, switched: bool| {
            let g = pick.selected() as usize;
            let grid = settings.grid_size(g);
            let wanted = wanted(settings, g);
            let shown = grid.0 * grid.1;
            filling.set(true);
            for (i, (row, name)) in entries.iter().zip(&wanted).enumerate() {
                row.set_visible(i < shown);
                row.set_title(&name_title(i, grid));
                let typing = !switched && is_editing(row);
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
    ctx.add_groups(&page);
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_names_tell_the_cell() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(name_title(4, (3, 3)), "칸 5 · 2줄 2번째");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(name_title(4, (3, 3)), "Cell 5 · row 2, column 2")
        });
    }

    #[test]
    fn each_grid_picks_its_size() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, sizes_by_grid);
    }

    fn sizes_by_grid() {
        let text = "[grid]\ncolumns = 5\nsize_2 = \"3x5\"\nsize_3 = \"4x4\"\n";
        let settings = Settings::parse(text).0;
        assert_eq!(size_labels(&settings)[0], "기본 (5열 × 3줄)");
        assert_eq!(size_labels(&settings).len(), 26);
        assert_eq!(size_choice(&settings, 0), 0);
        let choice = size_choice(&settings, 1) as usize;
        assert_eq!(sizes()[choice - 1], (5, 3));
        assert_eq!(size_labels(&settings)[choice], "3열 × 5줄");
        assert_eq!(
            sizes()[size_choice(&settings, 2) as usize - 1],
            (5, 5),
            "even rounds up"
        );
        assert_eq!(settings.grid_size(1), (5, 3));
    }

    #[test]
    fn each_grid_has_its_names() {
        let text = "[grid]\nnames = [\"메일\"]\nnames_3 = [\"\", \"음악\"]\n";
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
