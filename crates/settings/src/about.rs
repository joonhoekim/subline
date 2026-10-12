//! 정보: the device, versions, the settings file and what in it could not be read, every knob
//! with its range and default, and taking everything back to the defaults.

use std::{cell::RefCell, process::Command, rc::Rc};

use adw::prelude::*;
use gtk::{gio, glib};
use subline_config::{KNOBS, Kind, Knob, Value};
use subline_ipc::{Request, Response, Socket};

use crate::{file::Shared, knobs, pages::PAGES, ui::Ui};

fn value_row(title: &str, value: &str) -> (adw::ActionRow, gtk::Label) {
    let row = adw::ActionRow::new();
    row.set_title(title);
    let label = gtk::Label::new(Some(value));
    label.add_css_class("dim-label");
    label.set_selectable(true);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row.add_suffix(&label);
    (row, label)
}

fn link_row(title: &str, subtitle: &str, icon: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    if !subtitle.is_empty() {
        row.set_subtitle(&glib::markup_escape_text(subtitle));
    }
    row.add_suffix(&gtk::Image::from_icon_name(icon));
    row.set_activatable(true);
    row
}

fn compositor_version() -> Result<String, String> {
    let mut socket = Socket::connect().map_err(|e| e.to_string())?;
    match socket.send(&Request::Version).map_err(|e| e.to_string())? {
        Ok(Response::Version { compositor, .. }) => Ok(compositor),
        Ok(other) => Err(format!("{other:?}")),
        Err(err) => Err(err),
    }
}

pub fn page(ui: &Ui, file: &Shared) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&crate::device::group());

    let versions = adw::PreferencesGroup::new();
    versions.set_title("subline 설정");
    let (app, _) = value_row("앱 버전", env!("CARGO_PKG_VERSION"));
    versions.add(&app);
    let (shell, shell_label) = value_row("subline", "…");
    versions.add(&shell);
    page.add(&versions);
    page.connect_map(move |_| {
        let label = shell_label.clone();
        glib::spawn_future_local(async move {
            let text = match gio::spawn_blocking(compositor_version).await {
                Ok(Ok(v)) => v,
                _ => "돌고 있지 않다".to_owned(),
            };
            label.set_text(&text);
        });
    });

    let files = adw::PreferencesGroup::new();
    files.set_title("설정 파일");
    files.set_description(Some("여기서 바꾼 값만 파일에 적힌다. 파일을 직접 고쳐도 저장하면 subline과 이 화면에 바로 반영된다."));
    let path = file.path.clone();
    let open = link_row(&path.display().to_string(), "텍스트 편집기로 연다", "document-edit-symbolic");
    {
        let path = path.clone();
        let ui = ui.clone();
        open.connect_activated(move |_| {
            if !path.exists() {
                ui.toast("아직 바꾼 값이 없어 파일이 없다");
                return;
            }
            if Command::new("xdg-open").arg(&path).spawn().is_err() {
                ui.toast("파일을 열 프로그램을 찾지 못했다");
            }
        });
    }
    files.add(&open);
    let folder = link_row("폴더 열기", "", "folder-open-symbolic");
    {
        let dir = path.parent().map(|p| p.to_owned()).unwrap_or_default();
        let ui = ui.clone();
        folder.connect_activated(move |_| {
            if Command::new("xdg-open").arg(&dir).spawn().is_err() {
                ui.toast("폴더를 열 프로그램을 찾지 못했다");
            }
        });
    }
    files.add(&folder);
    let problems = adw::ExpanderRow::new();
    problems.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    files.add(&problems);
    let problem_rows: RefCell<Vec<adw::ActionRow>> = RefCell::default();
    {
        let file2 = file.clone();
        file.listen(move |_| {
            let warnings = file2.warnings();
            problems.set_visible(!warnings.is_empty());
            problems.set_title(&format!("읽지 못한 값 {}개", warnings.len()));
            problems.set_subtitle("그 값 대신 기본값을 쓴다");
            for row in problem_rows.borrow_mut().drain(..) {
                problems.remove(&row);
            }
            for warning in warnings {
                let row = adw::ActionRow::new();
                row.set_title(&glib::markup_escape_text(&warning));
                row.set_title_lines(4);
                problems.add_row(&row);
                problem_rows.borrow_mut().push(row);
            }
        });
    }
    page.add(&files);

    let schema = adw::PreferencesGroup::new();
    let all = link_row("모든 설정 항목", "파일에 적는 키와 범위, 기본값", "go-next-symbolic");
    {
        let ui = ui.clone();
        all.connect_activated(move |_| schema_dialog(&ui));
    }
    schema.add(&all);
    page.add(&schema);

    let reset = adw::PreferencesGroup::new();
    let row = adw::ActionRow::new();
    row.set_title("모두 기본값으로");
    row.set_subtitle("모든 페이지의 값을 기본값으로 되돌린다. 단축키와 워크스페이스 이름은 그대로 둔다.");
    let button = gtk::Button::with_label("되돌리기…");
    button.add_css_class("destructive-action");
    button.set_valign(gtk::Align::Center);
    row.add_suffix(&button);
    row.set_activatable_widget(Some(&button));
    {
        let (ui, file) = (ui.clone(), file.clone());
        button.connect_clicked(move |_| reset_all(&ui, &file));
    }
    reset.add(&row);
    page.add(&reset);
    page
}

fn reset_all(ui: &Ui, file: &Shared) {
    let settings = file.settings();
    let before: Vec<(&'static str, Value)> =
        KNOBS.iter().filter_map(|k| settings.value(k.key).filter(|v| *v != k.default).map(|v| (k.key, v))).collect();
    if before.is_empty() {
        ui.toast("이미 모두 기본값이다");
        return;
    }
    let (ui, file) = (ui.clone(), file.clone());
    glib::spawn_future_local(async move {
        let body = format!("기본값과 다른 값 {}개를 되돌린다.", before.len());
        if !ui.confirm("모두 기본값으로", &body, "되돌리기").await {
            return;
        }
        file.change(subline_config::reset_knobs);
        let before = Rc::new(before);
        let undo_file = file.clone();
        ui.toast_undo(&format!("값 {}개를 기본값으로 되돌렸다", before.len()), move || {
            let before = before.clone();
            undo_file.change(move |text| before.iter().try_fold(text.to_owned(), |text, (key, value)| subline_config::edit(&text, key, Some(*value))));
        });
    });
}

fn range_text(knob: &Knob) -> String {
    match knob.kind {
        Kind::Number { min, max } => format!("{} ~ {}", knobs::value_text(knob, Value::Number(min)), knobs::value_text(knob, Value::Number(max))),
        Kind::Bool => "켬, 끔".to_owned(),
        Kind::Choice(choices) => choices.join(", "),
        Kind::Color => "#rrggbb".to_owned(),
    }
}

/// Every knob by page: its key in the file, range and default.
fn schema_dialog(ui: &Ui) {
    let dialog = adw::Dialog::new();
    dialog.set_title("모든 설정 항목");
    dialog.set_content_width(640);
    dialog.set_content_height(720);
    let page = adw::PreferencesPage::new();
    for p in PAGES {
        for group in p.groups {
            let g = adw::PreferencesGroup::new();
            g.set_title(&if group.title.is_empty() { p.title.to_owned() } else { format!("{} › {}", p.title, group.title) });
            for key in group.keys {
                let Some(knob) = Knob::get(key) else { continue };
                let row = adw::ActionRow::new();
                row.set_title(knob.title);
                row.set_subtitle(&glib::markup_escape_text(&format!("{}\n{}\n범위 {} · 기본값 {}", knob.key, knob.about, range_text(knob), knobs::value_text(knob, knob.default))));
                row.set_subtitle_lines(6);
                row.set_subtitle_selectable(true);
                g.add(&row);
            }
            page.add(&g);
        }
    }
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&page));
    dialog.set_child(Some(&view));
    dialog.present(Some(&ui.window));
}
