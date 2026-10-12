//! The display page: its knob groups, with the background picture chosen from a file at the head
//! of the background group.

use std::collections::HashMap;

use adw::prelude::*;
use gtk::{gio, glib};

use crate::{file::Shared, knobs, pages::PAGES, ui::Ui};

const NO_PICTURE: &str = "없음. 빈 칸과 오버뷰 뒤가 단색이다";

pub fn page(ui: &Ui, file: &Shared, rows: &mut HashMap<&'static str, adw::ActionRow>) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let index = crate::pages::find("display").expect("a display page");
    for group in PAGES[index].groups {
        let g = knobs::group(group, file, rows);
        if group.title == "배경" {
            let picture = picture_row(ui, file);
            g.remove(&rows["background.fit"]);
            g.add(&picture);
            g.add(&rows["background.fit"]);
        }
        page.add(&g);
    }
    page
}

fn picture_row(ui: &Ui, file: &Shared) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title("배경 그림");
    row.set_subtitle_lines(0);
    let clear = gtk::Button::from_icon_name("edit-clear-symbolic");
    clear.set_valign(gtk::Align::Center);
    clear.add_css_class("flat");
    clear.add_css_class("circular");
    clear.add_css_class("touch");
    clear.set_tooltip_text(Some("그림 빼기(단색으로)"));
    let choose = gtk::Button::with_label("고르기");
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
            row.set_subtitle(&glib::markup_escape_text(if path.is_empty() { NO_PICTURE } else { path }));
        });
    }
    row
}

fn pick(ui: &Ui, file: &Shared) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("그림"));
    for mime in ["image/png", "image/jpeg", "image/webp"] {
        filter.add_mime_type(mime);
    }
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title("배경 그림 고르기").modal(true).filters(&filters).build();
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
