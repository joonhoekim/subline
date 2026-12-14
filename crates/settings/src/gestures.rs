//! The gesture page: what each three- and four-finger gesture does, as a table with a row for
//! each gesture and a column for each hand, a tap on one picking its action from a list, and a
//! button that puts them all back to their defaults; then the page's knobs.

use adw::prelude::*;
use gtk::glib;
use subline_config::{Kind, Knob, Value};
use subline_i18n::tr;

use crate::{
    file::Shared,
    knobs::choice_label,
    pages::{Group, PageCtx},
    ui::{Choice, Ui},
    widgets,
};

/// The knobs of a group that are off their defaults, with their values.
pub fn changed(
    settings: &subline_config::Settings,
    keys: &[&'static str],
) -> Vec<(&'static str, Value)> {
    keys.iter()
        .filter_map(|key| {
            let knob = Knob::get(key)?;
            settings
                .value(key)
                .filter(|v| *v != knob.default)
                .map(|v| (knob.key, v))
        })
        .collect()
}

fn reset_button(
    ui: &Ui,
    file: &Shared,
    title: fn() -> String,
    keys: &'static [&'static str],
) -> gtk::Button {
    let button = gtk::Button::with_label(&tr!("gesture-reset"));
    button.add_css_class("flat");
    button.set_valign(gtk::Align::Center);
    {
        let (ui, file) = (ui.clone(), file.clone());
        button.connect_clicked(move |_| {
            let before = changed(&file.settings(), keys);
            file.change(move |text| {
                keys.iter().try_fold(text.to_owned(), |text, key| {
                    subline_config::edit(&text, key, None)
                })
            });
            let undo_file = file.clone();
            ui.toast_undo(&tr!("gesture-reset-done", group = title()), move || {
                let before = before.clone();
                undo_file.change(move |text| {
                    before
                        .iter()
                        .try_fold(text.to_owned(), |text, (key, value)| {
                            subline_config::edit(&text, key, Some(*value))
                        })
                });
            });
        });
    }
    {
        let button = button.clone();
        file.listen(move |settings| button.set_visible(!changed(settings, keys).is_empty()));
    }
    button
}

/// The gestures a hand makes, as their knobs' keys end, each with the icon that draws it.
struct Move {
    ending: &'static str,
    title: fn() -> String,
    icon: &'static str,
}

const MOVES: [Move; 6] = [
    Move {
        ending: "left",
        title: || tr!("gesture-swipe-left"),
        icon: "go-previous-symbolic",
    },
    Move {
        ending: "right",
        title: || tr!("gesture-swipe-right"),
        icon: "go-next-symbolic",
    },
    Move {
        ending: "up",
        title: || tr!("gesture-swipe-up"),
        icon: "go-up-symbolic",
    },
    Move {
        ending: "down",
        title: || tr!("gesture-swipe-down"),
        icon: "go-down-symbolic",
    },
    Move {
        ending: "pinch_in",
        title: || tr!("gesture-pinch"),
        icon: "view-restore-symbolic",
    },
    Move {
        ending: "pinch_out",
        title: || tr!("gesture-spread"),
        icon: "view-fullscreen-symbolic",
    },
];

/// The hands, as their knobs' keys say them, each a column of the table.
struct Hand {
    name: &'static str,
    title: fn() -> String,
}

const HANDS: [Hand; 2] = [
    Hand {
        name: "three",
        title: || tr!("gesture-three-fingers"),
    },
    Hand {
        name: "four",
        title: || tr!("gesture-four-fingers"),
    },
];

/// How many letters of an action's name a column shows before cutting it.
const COLUMN_CHARS: i32 = 16;

/// Asks what the gesture of `knob` is to do and writes it.
async fn pick(ui: Ui, file: Shared, knob: &'static Knob) {
    let Kind::Choice(actions) = knob.kind else {
        return;
    };
    let now = file.settings().choice(knob.key);
    let (rows, names): (Vec<adw::ActionRow>, Vec<String>) = actions
        .iter()
        .map(|action| {
            let row = adw::ActionRow::new();
            row.set_use_markup(false);
            let name = choice_label(knob.key, action);
            row.set_title(&name);
            if Value::Choice(action) == knob.default {
                row.set_subtitle(&tr!("gesture-default"));
            }
            (row, name.to_lowercase())
        })
        .unzip();
    let choice = Choice {
        title: knob.title(),
        placeholder: tr!("gesture-find"),
        rows,
        filter: widgets::words_filter(names),
        current: actions.iter().position(|a| *a == now),
        sections: Vec::new(),
        found_only_from: None,
    };
    let Some(&action) = ui.choose(choice).await.and_then(|i| actions.get(i)) else {
        return;
    };
    if action != now {
        file.set(knob.key, Some(Value::Choice(action)));
    }
}

/// One gesture of one hand: what it does now, and a tap to pick something else.
fn cell(ui: &Ui, file: &Shared, knob: &'static Knob, column: &gtk::SizeGroup) -> gtk::Button {
    let label = gtk::Label::new(None);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(COLUMN_CHARS);
    label.set_xalign(0.0);
    label.set_hexpand(true);
    let inside = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    inside.append(&label);
    inside.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
    let button = gtk::Button::new();
    button.set_child(Some(&inside));
    button.set_valign(gtk::Align::Center);
    // The label fills its button; the button keeps to its column.
    button.set_hexpand(false);
    button.set_tooltip_text(Some(&knob.title()));
    column.add_widget(&button);
    {
        let (ui, file) = (ui.clone(), file.clone());
        button.connect_clicked(move |_| {
            glib::spawn_future_local(pick(ui.clone(), file.clone(), knob));
        });
    }
    file.listen(move |settings| label.set_text(&choice_label(knob.key, settings.choice(knob.key))));
    button
}

/// The three- and four-finger gestures as one table: a row a gesture, a column a hand.
fn table(ctx: &mut PageCtx, group: &Group) -> adw::PreferencesGroup {
    let keys = group.keys;
    let g = adw::PreferencesGroup::new();
    g.set_title(&(group.title)());
    g.set_description(Some(&tr!("gesture-about")));
    g.set_header_suffix(Some(&reset_button(ctx.ui, ctx.file, group.title, keys)));
    let columns = HANDS.map(|_| gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal));
    let head = adw::ActionRow::new();
    head.set_activatable(false);
    head.add_css_class("dim-label");
    for (Hand { title, .. }, column) in HANDS.iter().zip(&columns) {
        let label = gtk::Label::new(Some(&title()));
        label.set_xalign(0.0);
        label.add_css_class("caption-heading");
        column.add_widget(&label);
        head.add_suffix(&label);
    }
    g.add(&head);
    for Move {
        ending,
        title,
        icon,
    } in MOVES
    {
        let row = adw::ActionRow::new();
        row.set_title(&title());
        row.add_prefix(&gtk::Image::from_icon_name(icon));
        for (Hand { name: hand, .. }, column) in HANDS.iter().zip(&columns) {
            let Some(knob) = keys
                .iter()
                .find(|key| **key == format!("gestures.{hand}.{ending}"))
                .and_then(|key| Knob::get(key))
            else {
                continue;
            };
            row.add_suffix(&cell(ctx.ui, ctx.file, knob, column));
            ctx.rows.insert(knob.key, row.clone());
        }
        g.add(&row);
    }
    g
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    for group in ctx.page.groups {
        match group.keys.iter().all(|k| k.starts_with("gestures.")) {
            true => page.add(&table(ctx, group)),
            false => page.add(&ctx.group(group)),
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_every_gesture_of_the_page() {
        let page = crate::pages::PAGES
            .iter()
            .find(|p| p.id == "gesture")
            .unwrap();
        let listed: Vec<&str> = page
            .groups
            .iter()
            .flat_map(|g| g.keys)
            .copied()
            .filter(|k| k.starts_with("gestures."))
            .collect();
        let mut drawn: Vec<String> = HANDS
            .iter()
            .flat_map(|hand| {
                MOVES
                    .iter()
                    .map(move |m| format!("gestures.{}.{}", hand.name, m.ending))
            })
            .collect();
        assert_eq!(drawn.len(), listed.len());
        drawn.retain(|key| !listed.contains(&key.as_str()));
        assert!(drawn.is_empty(), "{drawn:?}");
    }

    #[test]
    fn changed_lists_what_is_off_its_default() {
        let (s, _) = subline_config::Settings::parse(
            "[gestures]\nthree.up = \"home\"\nthree.left = \"focus-right\"\n",
        );
        let keys = &[
            "gestures.three.up",
            "gestures.three.left",
            "gestures.three.down",
        ];
        assert_eq!(
            changed(&s, keys),
            [("gestures.three.up", Value::Choice("home"))]
        );
    }
}
