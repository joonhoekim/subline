//! The on-screen keyboard page: a field to try it in at the top, then its knob groups.

use adw::prelude::*;
use subline_i18n::tr;

use crate::pages::PageCtx;

/// A field to tap: the keyboard comes up over it, to feel and hear what the settings below do.
fn try_it() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("osk-try"));
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(&tr!("osk-try-here")));
    entry.set_hexpand(true);
    group.add(&entry);
    group
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&try_it());
    ctx.add_groups(&page);
    page
}
