//! The keyboard page: the keyboard's backlight, then its knob groups, the layout group led by a
//! list of the layouts xkb knows to pick one from (writing the layout and variant knobs).

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use subline_config::{Settings, Value};
use subline_desktop::xkb::Layout;
use subline_i18n::tr;

use crate::{file::Shared, keyboard_backlight, pages::PageCtx};

/// Where the layout and variant set now lie in `layouts`; None for a set the list has no line
/// for (several layouts, or one it does not know).
pub fn position(layouts: &[Layout], settings: &Settings) -> Option<usize> {
    let (layout, variant) = (
        settings.text("keyboard.xkb_layout"),
        settings.text("keyboard.xkb_variant"),
    );
    let layout = if layout.is_empty() { "us" } else { layout };
    layouts
        .iter()
        .position(|l| l.name == layout && l.variant == variant)
}

fn label(l: &Layout) -> String {
    match l.variant.as_str() {
        "" => format!("{} · {}", l.description, l.name),
        v => format!("{} · {}({v})", l.description, l.name),
    }
}

fn chooser(file: &Shared) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&tr!("keyboard-layout-choose"));
    let layouts = Rc::new(subline_desktop::xkb::layouts());
    if layouts.is_empty() {
        row.set_subtitle(&tr!("keyboard-layout-none"));
        return row;
    }
    let mut labels = vec![tr!("keyboard-layout-as-written")];
    labels.extend(layouts.iter().map(label));
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let drop = gtk::DropDown::from_strings(&labels);
    drop.set_enable_search(true);
    drop.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    drop.set_expression(Some(gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<gtk::Expression>,
        "string",
    )));
    drop.set_valign(gtk::Align::Center);
    row.add_suffix(&drop);
    let filling = Rc::new(Cell::new(false));
    {
        let (file, layouts, filling) = (file.clone(), layouts.clone(), filling.clone());
        drop.connect_selected_notify(move |drop| {
            let Some(l) = drop
                .selected()
                .checked_sub(1)
                .and_then(|i| layouts.get(i as usize))
            else {
                return;
            };
            if filling.get() || file.updating() {
                return;
            }
            let (name, variant) = (
                subline_config::intern(&l.name),
                subline_config::intern(&l.variant),
            );
            file.change(move |text| {
                let text =
                    subline_config::edit(text, "keyboard.xkb_layout", Some(Value::Text(name)))?;
                subline_config::edit(&text, "keyboard.xkb_variant", Some(Value::Text(variant)))
            });
        });
    }
    file.listen(move |settings| {
        let at = position(&layouts, settings).map_or(0, |i| i as u32 + 1);
        if drop.selected() != at {
            filling.set(true);
            drop.set_selected(at);
            filling.set(false);
        }
    });
    row
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&keyboard_backlight::group(&page));
    for group in ctx.page.groups {
        let g = ctx.group(group);
        if group.keys.contains(&"keyboard.xkb_layout") {
            let rows: Vec<gtk::Widget> = group
                .keys
                .iter()
                .filter_map(|k| ctx.rows.get(k))
                .map(|r| r.clone().upcast())
                .collect();
            for r in &rows {
                g.remove(r);
            }
            g.add(&chooser(ctx.file));
            for r in &rows {
                g.add(r);
            }
        }
        page.add(&g);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_finds_a_single_layout_and_variant() {
        let l = |name: &str, variant: &str| Layout {
            name: name.into(),
            variant: variant.into(),
            description: String::new(),
        };
        let layouts = [l("de", ""), l("us", ""), l("us", "dvorak")];
        let at = |text: &str| position(&layouts, &Settings::parse(text).0);
        assert_eq!(at("version = 1\n"), Some(1), "empty is xkb's us");
        assert_eq!(
            at("[keyboard]\nxkb_layout = \"us\"\nxkb_variant = \"dvorak\"\n"),
            Some(2)
        );
        assert_eq!(at("[keyboard]\nxkb_layout = \"us,de\"\n"), None, "several");
    }
}
