//! The keyboard page: the keyboard's backlight, the input languages, then its knob groups.

use adw::prelude::*;

use crate::{keyboard_backlight, languages, pages::PageCtx};

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&keyboard_backlight::group(&page));
    for group in ctx.page.groups {
        if group.keys.contains(&languages::KEY) {
            page.add(&languages::group(ctx, &page));
            continue;
        }
        let shown = ctx.group(group);
        if group.keys.contains(&"keyboard.learn") {
            shown.add(&languages::forget_row(ctx.ui));
        }
        page.add(&shown);
    }
    page
}
