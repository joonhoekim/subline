//! Pages of knob groups with more where their groups are: the way to the displays' scale at the
//! head of the size group, the backlight below the slider's end after automatic brightness, the look's own numbers after the look's
//! group, the background picture chosen from a file at the head of the background group, and
//! control center's tiles after its layout.

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;

use subline_ipc::{Request, Response};

use crate::{file::Shared, ipc, pages::PageCtx, ui::Ui, widgets};

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    for group in ctx.page.groups {
        let g = ctx.group(group);
        if group.keys.contains(&"background.fit") {
            let fit = &ctx.rows["background.fit"];
            g.remove(fit);
            g.add(&picture_row(ctx.ui, ctx.file));
            g.add(fit);
        }
        if group.keys.contains(&"display.auto_brightness") {
            g.add(&very_dim_row(ctx.ui, ctx.file));
        }
        if group.keys.contains(&"display.sharp_scaling") {
            let sharp = &ctx.rows["display.sharp_scaling"];
            g.remove(sharp);
            g.add(&scale_row(ctx.ui));
            g.add(sharp);
        }
        page.add(&g);
        if group.keys.contains(&"appearance.look") {
            page.add(&crate::tunes::group(ctx.file));
        }
        if group.keys.contains(&"control_center.layout") {
            page.add(&crate::tiles::group(ctx.file));
        }
    }
    page
}

/// The scale is set with the displays' other properties, where a change is kept only once
/// confirmed; this row leads there.
fn scale_row(ui: &Ui) -> adw::ActionRow {
    let row = widgets::nav_row(&tr!("display-scale-link"));
    row.set_subtitle(&tr!("display-scale-link-about"));
    row.set_subtitle_lines(0);
    let window = ui.window.clone();
    row.connect_activated(move |_| {
        if let Some(app) = window.application() {
            app.activate_action("show", Some(&"displays\tdisplay.scale".to_variant()));
        }
    });
    row
}

fn picture_row(ui: &Ui, file: &Shared) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&tr!("display-picture"));
    row.set_subtitle_lines(0);
    let clear = widgets::icon_button("edit-clear-symbolic", &tr!("display-picture-clear"));
    let choose = gtk::Button::with_label(&tr!("display-picture-choose"));
    choose.set_valign(gtk::Align::Center);
    row.add_suffix(&clear);
    row.add_suffix(&choose);
    row.set_activatable_widget(Some(&choose));
    {
        let file = file.clone();
        clear.connect_clicked(move |_| file.change(|text| subline_config::edit_background_image(text, "")));
    }
    {
        let (ui, file) = (ui.clone(), file.clone());
        choose.connect_clicked(move |_| pick(&ui, &file));
    }
    {
        let row = row.clone();
        file.listen(move |settings| {
            let path = settings.background_image.as_str();
            clear.set_visible(!path.is_empty());
            row.set_subtitle(&glib::markup_escape_text(&if path.is_empty() { tr!("display-no-picture") } else { path.to_owned() }));
        });
    }
    row
}

fn pick(ui: &Ui, file: &Shared) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(&tr!("display-pictures")));
    for mime in ["image/png", "image/jpeg", "image/webp"] {
        filter.add_mime_type(mime);
    }
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title(tr!("display-picture-dialog")).modal(true).filters(&filters).build();
    let current = file.settings().background_image;
    match std::path::Path::new(&current).parent().filter(|_| !current.is_empty()) {
        Some(dir) => dialog.set_initial_folder(Some(&gio::File::for_path(dir))),
        None => {
            if let Some(pictures) = glib::user_special_dir(glib::UserDirectory::Pictures) {
                dialog.set_initial_folder(Some(&gio::File::for_path(pictures)));
            }
        }
    }
    let (window, file) = (ui.window.clone(), file.clone());
    glib::spawn_future_local(async move {
        let Ok(chosen) = dialog.open_future(Some(&window)).await else { return };
        let Some(path) = chosen.path() else { return };
        let path = path.to_string_lossy().into_owned();
        file.change(move |text| subline_config::edit_background_image(text, &path));
    });
}

/// The backlight below the dimmest the slider and keys reach, down to 0, by its value: a screen
/// that dark may show nothing, so a value is kept only once confirmed. Not while automatic
/// brightness moves it; none without a backlight.
fn very_dim_row(ui: &Ui, file: &Shared) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&tr!("display-very-dim"));
    row.set_subtitle_lines(0);
    row.set_visible(false);
    let spin = widgets::no_scroll(gtk::SpinButton::with_range(0.0, 0.0, 1.0));
    spin.set_valign(gtk::Align::Center);
    crate::knobs::touch_spin(&spin);
    let apply = gtk::Button::with_label(&tr!("display-very-dim-apply"));
    apply.set_valign(gtk::Align::Center);
    row.add_suffix(&spin);
    row.add_suffix(&apply);
    let range = Rc::new(Cell::new((0u64, 0u64)));
    let about = {
        let (row, range) = (row.clone(), range.clone());
        move |auto: bool| {
            let (dimmest, max) = range.get();
            row.set_sensitive(!auto);
            row.set_subtitle(&if auto { tr!("display-very-dim-auto") } else { tr!("display-very-dim-about", dimmest = dimmest, max = max) });
        }
    };
    {
        let (row, spin, range, about, file) = (row.clone(), spin.clone(), range.clone(), about.clone(), file.clone());
        glib::spawn_future_local(async move {
            let Ok(Response::Backlight { value, dimmest, max }) = ipc::ask_async(Request::Backlight(None)).await else { return };
            range.set((dimmest, max));
            spin.set_range(0.0, dimmest.saturating_sub(1) as f64);
            spin.set_value(value.min(dimmest.saturating_sub(1)) as f64);
            about(file.settings().flag("display.auto_brightness"));
            row.set_visible(true);
        });
    }
    file.listen(move |settings| about(settings.flag("display.auto_brightness")));
    let ui = ui.clone();
    apply.connect_clicked(move |apply| {
        let (ui, apply, value) = (ui.clone(), apply.clone(), spin.value() as u64);
        apply.set_sensitive(false);
        glib::spawn_future_local(async move {
            let before = match ipc::ask_async(Request::Backlight(None)).await {
                Ok(Response::Backlight { value, .. }) => value,
                Ok(other) => return failed(&ui, &apply, ipc::unexpected(other)),
                Err(err) => return failed(&ui, &apply, err),
            };
            if let Err(err) = ipc::ask_async(Request::Backlight(Some(value))).await {
                return failed(&ui, &apply, err);
            }
            let back = move || {
                if let Err(err) = ipc::ask(&Request::Backlight(Some(before))) {
                    eprintln!("subline-settings: the backlight was not set back: {err}");
                }
            };
            let this = ui.clone();
            ui.keep_or_revert(&tr!("display-very-dim-keep"), back, move |keep, settled| {
                apply.set_sensitive(true);
                if keep {
                    return;
                }
                let ui = this.clone();
                glib::spawn_future_local(async move {
                    let result = ipc::ask_async(Request::Backlight(Some(before))).await;
                    settled();
                    if let Err(err) = result {
                        ui.report(&tr!("display-very-dim-revert-failed"), err);
                    }
                });
            });
        });
    });
    row
}

fn failed(ui: &Ui, apply: &gtk::Button, err: String) {
    apply.set_sensitive(true);
    ui.report(&tr!("display-very-dim-failed"), err);
}
