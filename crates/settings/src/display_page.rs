//! Pages of knob groups with more where their groups are: the way to the displays' scale at the
//! head of the size group, the look's own numbers after the look's
//! group, the background picture chosen from a file at the head of the background group, and
//! control center's tiles after its layout.

use adw::prelude::*;
use gtk::{gio, glib};
use subline_i18n::tr;

use crate::{file::Shared, pages::PageCtx, ui::Ui, widgets};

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
