//! What the look picked now has of its own, under the look's group: the knobs every look keeps
//! a value of (`PER_LOOK`: the system tab's style, the lock screen's), then the look's numbers,
//! each a slider. All are written as `[look.<name>] <tune>` in the file.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use subline_config::look_file;
use subline_i18n::tr;
use subline_look::{Look, Tune};

use crate::{
    file::Shared,
    knobs::{self, look_label},
    widgets::icon_button,
};

/// The look `name` is: a built-in one, or one's own file as it reads now.
fn look_of(name: &str) -> Option<Look> {
    subline_look::built_in(name).or_else(|| look_file::load(&look_file::FOLDER.path(name)?).ok())
}

fn title(tune: &str) -> String {
    match tune {
        "opacity" => tr!("tune-opacity"),
        "blur" => tr!("tune-blur"),
        "refraction" => tr!("tune-refraction"),
        "rim" => tr!("tune-rim"),
        other => other.to_owned(),
    }
}

fn about(tune: &str) -> String {
    match tune {
        "opacity" => tr!("tune-opacity-about"),
        "blur" => tr!("tune-blur-about"),
        "refraction" => tr!("tune-refraction-about"),
        "rim" => tr!("tune-rim-about"),
        _ => String::new(),
    }
}

/// A tune's value as the slider shows it: a share as a percentage, a length in pixels.
pub fn value_text(tune: &Tune, value: f64) -> String {
    match tune.max <= 1.0 {
        true => format!("{:.0}%", value * 100.0),
        false => format!("{value:.0} px"),
    }
}

struct TuneRow {
    tune: Tune,
    scale: gtk::Scale,
    reset: gtk::Button,
}

#[derive(Default)]
struct Shown {
    look: String,
    rows: Vec<TuneRow>,
}

pub fn group(file: &Shared) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    for (key, _) in subline_config::PER_LOOK {
        group.add(&knobs::row(
            subline_config::Knob::get(key).expect("PER_LOOK names knobs"),
            file,
        ));
    }
    let shown: Rc<RefCell<Shown>> = Rc::default();
    let rows: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    let (g, weak) = (group.clone(), Rc::downgrade(file));
    file.listen(move |settings| {
        let name = settings.text("appearance.look");
        let tunes = look_of(name).map(|l| l.tunes()).unwrap_or_default();
        let mut now = shown.borrow_mut();
        if now.look != name || !now.rows.iter().map(|r| r.tune).eq(tunes.iter().copied()) {
            for row in rows.borrow_mut().drain(..) {
                g.remove(&row);
            }
            g.set_title(&tr!("tunes-title", look = look_label(name)));
            now.look = name.to_owned();
            now.rows = tunes
                .iter()
                .map(|&tune| {
                    let (row, tune_row) = row(name, tune, &weak);
                    g.add(&row);
                    rows.borrow_mut().push(row);
                    tune_row
                })
                .collect();
        }
        for r in &now.rows {
            let turned = settings.look_number(name, r.tune.name);
            r.reset.set_visible(turned.is_some());
            r.scale.set_value(
                turned
                    .unwrap_or(r.tune.value as f64)
                    .clamp(0.0, r.tune.max as f64),
            );
        }
    });
    group
}

fn row(
    look: &str,
    tune: Tune,
    file: &std::rc::Weak<crate::file::File>,
) -> (adw::ActionRow, TuneRow) {
    let row = adw::ActionRow::new();
    row.set_title(&title(tune.name));
    row.set_subtitle(&about(tune.name));
    row.set_subtitle_lines(0);
    let reset = icon_button(
        "edit-undo-symbolic",
        &tr!("knob-reset", value = value_text(&tune, tune.value as f64)),
    );
    reset.set_valign(gtk::Align::Center);
    let scale = crate::widgets::no_scroll(gtk::Scale::with_range(
        gtk::Orientation::Horizontal,
        0.0,
        tune.max as f64,
        tune.step as f64,
    ));
    scale.set_width_request(200);
    scale.set_valign(gtk::Align::Center);
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Left);
    scale.set_format_value_func(move |_, v| value_text(&tune, v));
    row.add_suffix(&reset);
    row.add_suffix(&scale);
    let look = look.to_owned();
    {
        let (file, look) = (file.clone(), look.clone());
        scale.connect_value_changed(move |scale| {
            let Some(file) = file.upgrade() else { return };
            if file.updating() {
                return;
            }
            let (look, value) = (look.clone(), scale.value());
            file.change(move |text| {
                subline_config::edit_look_tune(
                    text,
                    &look,
                    tune.name,
                    Some(subline_config::Turned::Number(value)),
                )
            });
        });
    }
    {
        let file = file.clone();
        reset.connect_clicked(move |_| {
            let Some(file) = file.upgrade() else { return };
            let look = look.clone();
            file.change(move |text| subline_config::edit_look_tune(text, &look, tune.name, None));
        });
    }
    (row, TuneRow { tune, scale, reset })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tunes_value_reads_as_a_share_or_a_length() {
        let tunes = subline_look::built_in("glass").unwrap().tunes();
        assert_eq!(
            tunes
                .iter()
                .map(|t| value_text(t, t.value as f64))
                .collect::<Vec<_>>(),
            ["45%", "6 px", "18 px", "70%"]
        );
        for tune in &tunes {
            subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
                assert_ne!(title(tune.name), tune.name, "{} has words", tune.name)
            });
        }
    }
}
