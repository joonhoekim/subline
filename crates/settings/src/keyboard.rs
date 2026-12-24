//! The keyboard page: the keyboard's backlight, then its knob groups.

use adw::prelude::*;

use crate::{keyboard_backlight, pages::PageCtx};

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&keyboard_backlight::group(&page));
    for group in ctx.page.groups {
        page.add(&ctx.group(group));
    }
    page
}
