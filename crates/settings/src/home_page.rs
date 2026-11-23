//! 홈: what home's grid shows (frequent apps, categories, apps left out), home over windows, and
//! one's own commands in its palette.

use adw::prelude::*;

use crate::{categories, commands, hidden, pages::PageCtx};

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let (ui, file) = (ctx.ui, ctx.file);
    let page = adw::PreferencesPage::new();
    let [frequent, categorize, window] = std::array::from_fn(|i| ctx.group(&ctx.page.groups[i]));
    page.add(&frequent);
    page.add(&categorize);
    page.add(&categories::group(ui, file, &page));
    page.add(&hidden::group(ui, file, &page));
    page.add(&window);
    for group in commands::groups(file) {
        page.add(&group);
    }
    page
}
