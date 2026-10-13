//! The gesture page: what each three- and four-finger gesture does, a list of actions per row,
//! with a button per group that puts its gestures back to their defaults, then the tuning knobs.

use adw::prelude::*;
use subline_config::{Knob, Value};
use subline_i18n::tr;

use crate::{file::Shared, pages::PageCtx, ui::Ui};

/// The knobs of a group that are off their defaults, with their values.
pub fn changed(settings: &subline_config::Settings, keys: &[&'static str]) -> Vec<(&'static str, Value)> {
    keys.iter()
        .filter_map(|key| {
            let knob = Knob::get(key)?;
            settings.value(key).filter(|v| *v != knob.default).map(|v| (knob.key, v))
        })
        .collect()
}

fn reset_button(ui: &Ui, file: &Shared, title: fn() -> String, keys: &'static [&'static str]) -> gtk::Button {
    let button = gtk::Button::with_label(&tr!("gesture-reset"));
    button.add_css_class("flat");
    button.set_valign(gtk::Align::Center);
    {
        let (ui, file) = (ui.clone(), file.clone());
        button.connect_clicked(move |_| {
            let before = changed(&file.settings(), keys);
            file.change(move |text| keys.iter().try_fold(text.to_owned(), |text, key| subline_config::edit(&text, key, None)));
            let undo_file = file.clone();
            ui.toast_undo(&tr!("gesture-reset-done", group = title()), move || {
                let before = before.clone();
                undo_file.change(move |text| before.iter().try_fold(text.to_owned(), |text, (key, value)| subline_config::edit(&text, key, Some(*value))));
            });
        });
    }
    {
        let button = button.clone();
        file.listen(move |settings| button.set_visible(!changed(settings, keys).is_empty()));
    }
    button
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let mut first = true;
    for group in ctx.page.groups {
        let g = ctx.group(group);
        if group.keys.iter().all(|k| k.starts_with("gestures.")) {
            if std::mem::take(&mut first) {
                g.set_description(Some(&tr!("gesture-about")));
            }
            g.set_header_suffix(Some(&reset_button(ctx.ui, ctx.file, group.title, group.keys)));
        }
        page.add(&g);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_lists_what_is_off_its_default() {
        let (s, _) = subline_config::Settings::parse("[gestures]\nthree.up = \"home\"\nthree.left = \"focus-column-right\"\n");
        let keys = &["gestures.three.up", "gestures.three.left", "gestures.three.down"];
        assert_eq!(changed(&s, keys), [("gestures.three.up", Value::Choice("home"))]);
    }
}
