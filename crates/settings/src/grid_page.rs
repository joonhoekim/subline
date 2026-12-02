//! The grid page: the grid's size, a size of each grid's own and the presets kept.

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use subline_config::Settings;
use subline_i18n::tr;

use crate::{
    pages::PageCtx,
    widgets::{combo_list, combo_row},
};

/// Grids are numbered 1 to 9, and each can have a size of its own whether it exists now or not.
const GRIDS: usize = 9;

/// The sizes a grid can have of its own, as (rows, columns): odd, by columns then rows.
fn sizes() -> Vec<(usize, usize)> {
    let odd = || (1..=9).step_by(2);
    odd()
        .flat_map(|columns| odd().map(move |rows| (rows, columns)))
        .collect()
}

fn size_label((rows, columns): (usize, usize)) -> String {
    tr!("grid-page-size", columns = columns, rows = rows)
}

/// The size row's choices: the shared size first, then `sizes()`.
fn size_labels(settings: &Settings) -> Vec<String> {
    std::iter::once(tr!(
        "grid-page-size-default",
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

/// The grid page: its knobs, then a grid picked and the size of its own, then the presets.
pub fn grid(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    ctx.add_groups(&page);
    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("grid-each"));
    let pick = grid_pick(&tr!("grid-each-about"));
    group.add(&pick);
    let size = combo_row(&tr!("grid-page-grid-size"), &[] as &[&str], None);
    size.set_subtitle(&tr!("grid-page-grid-size-about"));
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
        .map(|g| tr!("grid-page-grid-n", n = g))
        .collect();
    let pick = combo_row(&tr!("grid-page-grid"), &labels, None);
    pick.set_subtitle(about);
    pick
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
