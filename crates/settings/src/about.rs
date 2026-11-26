//! 정보: the device, versions, the settings file and what in it could not be read, every knob
//! with its range and default, and taking everything back to the defaults.

use std::{cell::RefCell, process::Command, rc::Rc};

use adw::prelude::*;
use gtk::glib;
use subline_config::{KNOBS, Kind, Knob, Value};
use subline_i18n::tr;
use subline_ipc::{Request, Response};

use crate::{
    file::Shared,
    ipc, knobs,
    pages::{PAGES, PageCtx},
    ui::Ui,
    widgets,
};

fn value_row(title: &str, value: &str) -> (adw::ActionRow, gtk::Label) {
    let (row, label) = widgets::value_row(title);
    label.set_text(value);
    label.set_selectable(true);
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

async fn compositor_version() -> Result<String, String> {
    match ipc::ask_async(Request::Version).await? {
        Response::Version { compositor, .. } => Ok(compositor),
        other => Err(ipc::unexpected(other)),
    }
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let ui = ctx.ui;
    let file = ctx.file;
    let page = adw::PreferencesPage::new();
    page.add(&crate::about_device::group());

    let versions = adw::PreferencesGroup::new();
    versions.set_title(&tr!("window-title"));
    let (app, _) = value_row(&tr!("about-app-version"), env!("CARGO_PKG_VERSION"));
    versions.add(&app);
    let (shell, shell_label) = value_row("subline", "…");
    versions.add(&shell);
    page.add(&versions);
    page.connect_map(move |_| {
        let label = shell_label.clone();
        glib::spawn_future_local(async move {
            let text = compositor_version()
                .await
                .unwrap_or_else(|_| tr!("about-not-running"));
            label.set_text(&text);
        });
    });

    let files = adw::PreferencesGroup::new();
    files.set_title(&tr!("about-file"));
    files.set_description(Some(&tr!("about-file-about")));
    let path = file.path.clone();
    let open = link_row(
        &path.display().to_string(),
        &tr!("about-file-open"),
        "document-edit-symbolic",
    );
    {
        let path = path.clone();
        let ui = ui.clone();
        open.connect_activated(move |_| {
            if !path.exists() {
                ui.toast(&tr!("about-file-none"));
                return;
            }
            if Command::new("xdg-open").arg(&path).spawn().is_err() {
                ui.toast(&tr!("about-file-no-opener"));
            }
        });
    }
    files.add(&open);
    let folder = link_row(&tr!("about-folder-open"), "", "folder-open-symbolic");
    {
        let dir = path.parent().map(|p| p.to_owned()).unwrap_or_default();
        let ui = ui.clone();
        folder.connect_activated(move |_| {
            if Command::new("xdg-open").arg(&dir).spawn().is_err() {
                ui.toast(&tr!("about-folder-no-opener"));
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
            problems.set_title(&tr!("about-unreadable", n = warnings.len()));
            problems.set_subtitle(&tr!("about-unreadable-about"));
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
    let all = widgets::nav_row(&tr!("about-schema"));
    all.set_subtitle(&tr!("about-schema-about"));
    {
        let ui = ui.clone();
        all.connect_activated(move |_| schema_dialog(&ui));
    }
    schema.add(&all);
    page.add(&schema);

    let reset = adw::PreferencesGroup::new();
    let row = adw::ActionRow::new();
    row.set_title(&tr!("about-reset-all"));
    row.set_subtitle(&tr!("about-reset-all-about"));
    let button = gtk::Button::with_label(&tr!("about-reset-button"));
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
    let before: Vec<(&'static str, Value)> = KNOBS
        .iter()
        .filter_map(|k| {
            settings
                .value(k.key)
                .filter(|v| *v != k.default || k.key == "display.scale" && settings.is_set(k.key))
                .map(|v| (k.key, v))
        })
        .collect();
    if before.is_empty() {
        ui.toast(&tr!("about-reset-nothing"));
        return;
    }
    let (ui, file) = (ui.clone(), file.clone());
    glib::spawn_future_local(async move {
        let body = tr!("about-reset-body", n = before.len());
        if !ui
            .confirm(&tr!("about-reset-all"), &body, &tr!("about-reset-verb"))
            .await
        {
            return;
        }
        file.change(subline_config::reset_knobs);
        let before = Rc::new(before);
        let undo_file = file.clone();
        ui.toast_undo(&tr!("about-reset-done", n = before.len()), move || {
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

fn range_text(knob: &Knob) -> String {
    match knob.kind {
        Kind::Number { min, max } => format!(
            "{} ~ {}",
            knobs::value_text(knob, Value::Number(min)),
            knobs::value_text(knob, Value::Number(max))
        ),
        Kind::Bool => format!("{}, {}", tr!("value-on"), tr!("value-off")),
        Kind::Choice(choices) => choices.join(", "),
        Kind::Color => "#rrggbb".to_owned(),
        Kind::Text => tr!("about-range-text"),
    }
}

/// Every knob by page: its key in the file, range and default.
fn schema_dialog(ui: &Ui) {
    let dialog = adw::Dialog::new();
    dialog.set_title(&tr!("about-schema"));
    dialog.set_content_width(640);
    dialog.set_content_height(720);
    let page = adw::PreferencesPage::new();
    for p in PAGES {
        for group in p.groups {
            let g = adw::PreferencesGroup::new();
            let title = (group.title)();
            g.set_title(&if title.is_empty() {
                (p.title)()
            } else {
                format!("{} › {}", (p.title)(), title)
            });
            for key in group.keys {
                let Some(knob) = Knob::get(key) else { continue };
                let row = adw::ActionRow::new();
                row.set_title(&knob.title());
                row.set_subtitle(&glib::markup_escape_text(&format!(
                    "{}\n{}\n{}",
                    knob.key,
                    knob.about(),
                    tr!(
                        "about-schema-range",
                        range = range_text(knob),
                        default = knobs::value_text(knob, knob.default)
                    )
                )));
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
