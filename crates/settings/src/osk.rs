//! The on-screen keyboard page: a field to try it in at the top, then its knob groups, and under
//! the skin's choice a way to make a skin and to change the one chosen. A skin is a file; every
//! change here is written to it whole, and the keyboard reads it again within a second.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use subline_config::{Value, osk_skin};
use subline_i18n::tr;
use subline_look::{
    Look, Role,
    skin::{self, KeyStyle, Skin},
};

use crate::{file::Shared, pages::PageCtx};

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

/// The look picked now, as the keyboard draws in it without a skin.
fn look_now(file: &Shared) -> Look {
    let settings = file.settings();
    let name = settings.text("appearance.look");
    subline_look::built_in(name)
        .or_else(|| {
            subline_config::look_file::load(&subline_config::look_file::FOLDER.path(name)?).ok()
        })
        .unwrap_or_else(subline_look::default)
}

/// A look keeps its colours premultiplied; a skin writes them straight.
fn straight(c: [u8; 4]) -> [u8; 4] {
    let a = u32::from(c[3]);
    let up = |v: u8| {
        if a == 0 {
            0
        } else {
            (u32::from(v) * 255 / a).min(255) as u8
        }
    };
    [up(c[0]), up(c[1]), up(c[2]), c[3]]
}

fn rgba(c: [u8; 4]) -> gtk::gdk::RGBA {
    gtk::gdk::RGBA::new(
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        c[3] as f32 / 255.0,
    )
}

fn bytes(c: &gtk::gdk::RGBA) -> [u8; 4] {
    [c.red(), c.green(), c.blue(), c.alpha()].map(|v| (v * 255.0).round() as u8)
}

fn role_title(name: &str) -> String {
    match name {
        "panel" => tr!("skin-panel"),
        "key" => tr!("skin-key"),
        "key_text" => tr!("skin-key-text"),
        "special" => tr!("skin-special"),
        "special_text" => tr!("skin-special-text"),
        "enter" => tr!("skin-enter"),
        "enter_text" => tr!("skin-enter-text"),
        "edge" => tr!("skin-edge"),
        "pressed" => tr!("skin-pressed"),
        "latched" => tr!("skin-latched"),
        "locked" => tr!("skin-locked"),
        "lock_mark" => tr!("skin-lock-mark"),
        "preview" => tr!("skin-preview"),
        "preview_picked" => tr!("skin-preview-picked"),
        "preview_text" => tr!("skin-preview-text"),
        "shadow" => tr!("skin-shadow"),
        "hint" => tr!("skin-hint"),
        _ => tr!("skin-language-dim"),
    }
}

/// Reads skin `name`, changes it with `f` and writes it back.
fn change(name: &str, f: impl FnOnce(&mut Skin)) {
    let Some(path) = osk_skin::FOLDER.path(name) else {
        return;
    };
    let Ok(mut skin) = osk_skin::load(&path) else {
        return;
    };
    f(&mut skin);
    if let Err(err) = osk_skin::save(name, &skin) {
        eprintln!("subline-settings: skin {name}: {err}");
    }
}

/// A new skin of the look's keyboard colours as they are now, chosen for this look.
fn make(file: &Shared) {
    let look = look_now(file);
    let name = osk_skin::fresh_name(&osk_skin::FOLDER.found());
    let skin = Skin {
        name: tr!("skin-new-name"),
        colors: skin::roles()
            .map(|(role, _)| (role, straight(look.role(role))))
            .collect(),
        ..Default::default()
    };
    if let Err(err) = osk_skin::save(&name, &skin) {
        eprintln!("subline-settings: a new skin: {err}");
        return;
    }
    file.set(
        "keyboard.skin",
        Some(Value::Text(subline_config::intern(&name))),
    );
}

/// The rows that change the skin chosen, made anew when another is chosen.
fn editor(file: &Shared) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let make_row = adw::ActionRow::new();
    make_row.set_title(&tr!("skin-make"));
    make_row.set_subtitle(&tr!("skin-make-about"));
    let make_button = gtk::Button::with_label(&tr!("skin-make-button"));
    make_button.set_valign(gtk::Align::Center);
    make_row.add_suffix(&make_button);
    group.add(&make_row);
    {
        let file = file.clone();
        make_button.connect_clicked(move |_| make(&file));
    }
    let shown: Rc<RefCell<(String, Vec<gtk::Widget>)>> = Rc::default();
    let (g, weak) = (group.clone(), Rc::downgrade(file));
    file.listen(move |settings| {
        let name = settings.text("keyboard.skin").to_owned();
        let mut now = shown.borrow_mut();
        if now.0 == name && !now.1.is_empty() {
            return;
        }
        for row in now.1.drain(..) {
            g.remove(&row);
        }
        now.0 = name.clone();
        let Some(skin) = osk_skin::FOLDER
            .path(&name)
            .and_then(|p| osk_skin::load(&p).ok())
        else {
            return;
        };
        let Some(file) = weak.upgrade() else { return };
        let look = look_now(&file);
        for (role, role_name) in skin::roles() {
            now.1.push(
                color_row(
                    &name,
                    role,
                    role_name,
                    skin.color(role)
                        .map(straight)
                        .unwrap_or_else(|| straight(look.role(role))),
                )
                .upcast(),
            );
        }
        now.1.extend(shape_rows(&name, &skin));
        for row in &now.1 {
            g.add(row);
        }
    });
    group
}

fn color_row(skin: &str, role: Role, name: &str, color: [u8; 4]) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&role_title(name));
    let button = gtk::ColorDialogButton::new(Some(
        gtk::ColorDialog::builder()
            .with_alpha(true)
            .title(role_title(name))
            .build(),
    ));
    button.set_rgba(&rgba(color));
    button.set_valign(gtk::Align::Center);
    row.add_suffix(&button);
    let skin = skin.to_owned();
    button.connect_rgba_notify(move |b| {
        let c = bytes(&b.rgba());
        change(&skin, |s| {
            s.colors.retain(|(r, _)| *r != role);
            s.colors.push((role, c));
        });
    });
    row
}

/// How the keys are drawn: their style, corners, spacing, outline, label size and space label.
fn shape_rows(name: &str, skin: &Skin) -> Vec<gtk::Widget> {
    let keys = skin.keys;
    let mut rows: Vec<gtk::Widget> = Vec::new();
    let styles = [
        (KeyStyle::Fill, tr!("skin-style-fill")),
        (KeyStyle::Outline, tr!("skin-style-outline")),
        (KeyStyle::Flat, tr!("skin-style-flat")),
    ];
    let style = adw::ComboRow::new();
    style.set_title(&tr!("skin-style"));
    style.set_model(Some(&gtk::StringList::new(
        &styles.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>(),
    )));
    style.set_selected(
        styles
            .iter()
            .position(|(s, _)| Some(*s) == keys.style.or(Some(KeyStyle::Fill)))
            .unwrap_or(0) as u32,
    );
    {
        let name = name.to_owned();
        style.connect_selected_notify(move |row| {
            let chosen = styles[row.selected() as usize].0;
            change(&name, |s| s.keys.style = Some(chosen));
        });
    }
    rows.push(style.upcast());
    type Get = fn(&skin::Keys) -> Option<f64>;
    type Set = fn(&mut skin::Keys, f64);
    let numbers: [(String, f64, f64, f64, f64, Get, Set); 4] = [
        (
            tr!("skin-radius"),
            0.0,
            0.5,
            0.01,
            0.14,
            |k| k.radius,
            |k, v| k.radius = Some(v),
        ),
        (
            tr!("skin-gap"),
            0.0,
            0.25,
            0.01,
            0.12,
            |k| k.gap,
            |k, v| k.gap = Some(v),
        ),
        (
            tr!("skin-outline"),
            1.0,
            4.0,
            1.0,
            1.0,
            |k| k.outline.map(f64::from),
            |k, v| k.outline = Some(v.round() as u8),
        ),
        (
            tr!("skin-text-scale"),
            0.8,
            1.3,
            0.05,
            1.0,
            |k| k.text_scale,
            |k, v| k.text_scale = Some(v),
        ),
    ];
    for (title, min, max, step, default, get, set) in numbers {
        let row = adw::SpinRow::with_range(min, max, step);
        row.set_title(&title);
        row.set_digits(if step < 1.0 { 2 } else { 0 });
        row.set_value(get(&keys).unwrap_or(default));
        let name = name.to_owned();
        row.connect_value_notify(move |row| {
            let v = row.value();
            change(&name, |s| set(&mut s.keys, v));
        });
        rows.push(row.upcast());
    }
    let label = adw::SwitchRow::new();
    label.set_title(&tr!("skin-space-label"));
    label.set_active(keys.space_label.unwrap_or(true));
    {
        let name = name.to_owned();
        label.connect_active_notify(move |row| {
            let on = row.is_active();
            change(&name, |s| s.keys.space_label = Some(on));
        });
    }
    rows.push(label.upcast());
    rows
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&try_it());
    ctx.add_groups(&page);
    page.add(&editor(ctx.file));
    page
}
