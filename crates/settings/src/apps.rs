//! 앱: which app opens what (the default for a kind of file or link, kept by GIO in
//! mimeapps.list), the apps pinned to the dock (pinned.rs), and the apps started at login
//! (autostart.rs).

use std::{cell::Cell, rc::Rc};

use adw::prelude::*;
use gtk::gio;

use crate::{autostart, file::Shared, pinned, ui::Ui};

pub struct Kind {
    pub title: &'static str,
    /// The type whose apps are offered and whose default is shown.
    pub main: &'static str,
    /// Types set along with it, where the chosen app takes them.
    pub more: &'static [&'static str],
}

pub const KINDS: &[Kind] = &[
    Kind { title: "웹 브라우저", main: "x-scheme-handler/https", more: &["x-scheme-handler/http", "text/html", "application/xhtml+xml"] },
    Kind { title: "메일", main: "x-scheme-handler/mailto", more: &[] },
    Kind { title: "파일", main: "inode/directory", more: &[] },
    Kind { title: "텍스트", main: "text/plain", more: &[] },
    Kind { title: "PDF", main: "application/pdf", more: &[] },
    Kind { title: "사진", main: "image/png", more: &["image/jpeg", "image/gif", "image/webp", "image/bmp", "image/tiff", "image/svg+xml", "image/heif", "image/avif"] },
    Kind {
        title: "동영상",
        main: "video/mp4",
        more: &["video/x-matroska", "video/webm", "video/quicktime", "video/x-msvideo", "video/mpeg", "video/ogg"],
    },
    Kind { title: "음악", main: "audio/mpeg", more: &["audio/flac", "audio/ogg", "audio/x-vorbis+ogg", "audio/opus", "audio/x-wav", "audio/mp4", "audio/aac"] },
];

/// The types an app becomes the default for: the main one, and the others it says it takes
/// (exactly, or as `image/*`).
pub fn targets(kind: &Kind, supported: &[String]) -> Vec<&'static str> {
    let takes = |t: &str| supported.iter().any(|s| s == t || s.strip_suffix("/*").is_some_and(|p| t.split('/').next() == Some(p)));
    std::iter::once(kind.main).chain(kind.more.iter().copied().filter(|t| takes(t))).collect()
}

fn default_row(ui: &Ui, kind: &'static Kind) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(kind.title);
    let apps: Vec<gio::AppInfo> = gio::AppInfo::all_for_type(kind.main).into_iter().filter(|a| a.should_show() || gio::AppInfo::default_for_type(kind.main, false).is_some_and(|d| d.equal(a))).collect();
    let names: Vec<String> = apps.iter().map(|a| a.display_name().to_string()).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    row.set_model(Some(&gtk::StringList::new(&refs)));
    row.set_sensitive(!apps.is_empty());
    if apps.is_empty() {
        row.set_subtitle("열 수 있는 앱이 없다");
    }
    let filling = Rc::new(Cell::new(true));
    let show = {
        let (row, apps, filling) = (row.clone(), apps.clone(), filling.clone());
        move || {
            let current = gio::AppInfo::default_for_type(kind.main, false);
            let i = current.and_then(|c| apps.iter().position(|a| a.equal(&c)));
            filling.set(true);
            row.set_selected(i.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
            filling.set(false);
        }
    };
    show();
    {
        let ui = ui.clone();
        let show = show.clone();
        row.connect_selected_notify(move |row| {
            if filling.get() {
                return;
            }
            let Some(app) = apps.get(row.selected() as usize) else { return };
            let supported: Vec<String> = app.supported_types().iter().map(|s| s.to_string()).collect();
            for t in targets(kind, &supported) {
                if let Err(err) = app.set_as_default_for_type(t) {
                    ui.toast(&format!("{}: 기본 앱을 바꾸지 못했다 ({err})", kind.title));
                    show();
                    return;
                }
            }
        });
    }
    {
        let show = show.clone();
        row.connect_map(move |_| show());
    }
    row
}

pub fn page(ui: &Ui, file: &Shared) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let defaults = adw::PreferencesGroup::new();
    defaults.set_title("기본 앱");
    defaults.set_description(Some("파일이나 링크를 열 때 쓰는 앱"));
    for kind in KINDS {
        defaults.add(&default_row(ui, kind));
    }
    page.add(&defaults);
    page.add(&pinned::group(ui, file, &page));
    page.add(&autostart::group(ui, &page));
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn types_set_with_the_main_one() {
        let browser = &KINDS[0];
        assert_eq!(targets(browser, &s(&["text/html", "x-scheme-handler/http", "x-scheme-handler/https"])), ["x-scheme-handler/https", "x-scheme-handler/http", "text/html"]);
        let photos = KINDS.iter().find(|k| k.title == "사진").unwrap();
        assert_eq!(targets(photos, &s(&["image/png", "image/jpeg"])), ["image/png", "image/jpeg"]);
        assert_eq!(targets(photos, &s(&["image/*"])).len(), 1 + photos.more.len());
        assert_eq!(targets(photos, &s(&[])), ["image/png"], "the main type even when the app does not say");
    }
}
