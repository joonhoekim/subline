//! The gesture page: what each three- and four-finger gesture does, a list of actions per row,
//! with a button per group that puts its gestures back to their defaults, then the tuning knobs.

use std::collections::HashMap;

use adw::prelude::*;
use subline_config::{Knob, Value};

use crate::{file::Shared, knobs, pages::PAGES, ui::Ui};

const ABOUT: &str = "창·워크스페이스 이동과 오버뷰는 손가락을 따라 움직이고, 그 밖의 동작은 손을 뗄 때 한 번 한다. \
오버뷰에 묶인 제스처의 반대 방향은 오버뷰 안에서 오버뷰를 나간다. \
네 손가락은 지금 할 수 없는 동작(오버뷰 안에서 다시 오버뷰 등)이면 세 손가락과 같다.";

/// The knobs of a group that are off their defaults, with their values.
pub fn changed(settings: &subline_config::Settings, keys: &[&'static str]) -> Vec<(&'static str, Value)> {
    keys.iter()
        .filter_map(|key| {
            let knob = Knob::get(key)?;
            settings.value(key).filter(|v| *v != knob.default).map(|v| (knob.key, v))
        })
        .collect()
}

fn reset_button(ui: &Ui, file: &Shared, title: &'static str, keys: &'static [&'static str]) -> gtk::Button {
    let button = gtk::Button::with_label("기본값으로");
    button.add_css_class("flat");
    button.set_valign(gtk::Align::Center);
    {
        let (ui, file) = (ui.clone(), file.clone());
        button.connect_clicked(move |_| {
            let before = changed(&file.settings(), keys);
            file.change(move |text| keys.iter().try_fold(text.to_owned(), |text, key| subline_config::edit(&text, key, None)));
            let undo_file = file.clone();
            ui.toast_undo(&format!("{title} 제스처를 기본값으로 되돌렸다"), move || {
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

pub fn page(ui: &Ui, file: &Shared, rows: &mut HashMap<&'static str, adw::ActionRow>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let index = crate::pages::find("gesture").expect("a gesture page");
    let mut first = true;
    for group in PAGES[index].groups {
        let g = knobs::group(group, file, rows);
        if group.keys.iter().all(|k| k.starts_with("gestures.")) {
            if std::mem::take(&mut first) {
                g.set_description(Some(ABOUT));
            }
            g.set_header_suffix(Some(&reset_button(ui, file, group.title, group.keys)));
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
