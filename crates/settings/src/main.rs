//! subline-settings (12장): the settings file as screens. Every knob in subline_config's schema
//! gets a row of its kind, grouped by section; a change is written into the file at once, keeping
//! the rest of it, and the compositor picks it up within a second. Wi-Fi and Bluetooth have
//! pages of their own; system settings without one yet open GNOME's for now.

mod bluetooth;
mod bus;
mod ui;
mod wifi;

use std::{
    cell::RefCell,
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib;
use subline_config::{KNOBS, Kind, Knob, Settings, Value};
use ui::Ui;

const APP_ID: &str = "io.github.joonhoekim.SublineSettings";

/// Sections in the order shown, with their titles.
const SECTIONS: &[(&str, &str, &str)] = &[
    ("gesture", "제스처", "input-tablet-symbolic"),
    ("haptics", "진동", "phone-symbolic"),
    ("display", "화면", "video-display-symbolic"),
    ("hints", "힌트", "dialog-information-symbolic"),
    ("strip", "스트립", "view-continuous-symbolic"),
    ("keyboard", "키보드", "input-keyboard-symbolic"),
    ("keys", "단축키", "preferences-desktop-keyboard-shortcuts-symbolic"),
    ("session", "세션", "view-restore-symbolic"),
];

/// Words for choice values, where the value itself says little.
fn choice_label(value: &str) -> &str {
    match value {
        "none" => "없음",
        "turn" => "함께 돌기",
        "default" => "기본",
        "ijkl" => "IJKL",
        "super" => "Super",
        "alt" => "Alt",
        other => other,
    }
}

/// System panels borrowed from GNOME until subline has its own (12장) [잠정].
const SYSTEM: &[(&str, &str, &str)] = &[
    ("사운드", "sound", "audio-speakers-symbolic"),
    ("전원", "power", "battery-symbolic"),
    ("날짜와 시간", "datetime", "preferences-system-time-symbolic"),
    ("사용자", "users", "system-users-symbolic"),
];

fn config_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".config")
    });
    base.join("subline/config.toml")
}

/// The file as text, kept in step with what is on screen and written a moment after the last
/// change, so a slider's run of values makes one write.
struct File {
    path: PathBuf,
    text: String,
    pending: bool,
}

impl File {
    fn load() -> Self {
        let path = config_path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        Self { path, text, pending: false }
    }

    fn settings(&self) -> Settings {
        Settings::parse(&self.text).0
    }
}

type Shared = Rc<RefCell<File>>;

fn set(file: &Shared, key: &'static str, value: Option<Value>) {
    change(file, |text| subline_config::edit(text, key, value));
}

fn change(file: &Shared, edit: impl FnOnce(&str) -> Result<String, String>) {
    let mut f = file.borrow_mut();
    match edit(&f.text) {
        Ok(text) => f.text = text,
        Err(err) => {
            eprintln!("subline-settings: {err}");
            return;
        }
    }
    if f.pending {
        return;
    }
    f.pending = true;
    let file = file.clone();
    glib::timeout_add_local_once(Duration::from_millis(250), move || {
        let mut f = file.borrow_mut();
        f.pending = false;
        if let Some(dir) = f.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(err) = std::fs::write(&f.path, &f.text) {
            eprintln!("subline-settings: {}: {err}", f.path.display());
        }
    });
}

/// A reset button that shows while the knob is off its default.
fn reset_button(knob: &Knob, current: Value) -> gtk::Button {
    let button = gtk::Button::from_icon_name("edit-undo-symbolic");
    button.set_valign(gtk::Align::Center);
    button.add_css_class("flat");
    button.set_tooltip_text(Some("기본값으로"));
    button.set_visible(current != knob.default);
    button
}

fn knob_row(knob: &'static Knob, file: &Shared) -> gtk::Widget {
    let current = file.borrow().settings().value(knob.key).unwrap_or(knob.default);
    let subtitle = glib::markup_escape_text(knob.about).to_string();
    match knob.kind {
        Kind::Number { min, max } => {
            let span = max - min;
            let (step, digits) = if span <= 2.0 { (0.05, 2) } else if span <= 20.0 { (0.5, 1) } else if span <= 200.0 { (1.0, 0) } else { (10.0, 0) };
            let row = adw::SpinRow::with_range(min, max, step);
            row.set_digits(digits);
            row.set_title(&if knob.unit.is_empty() { knob.title.to_owned() } else { format!("{} ({})", knob.title, knob.unit) });
            row.set_subtitle(&subtitle);
            row.set_subtitle_lines(3);
            if let Value::Number(v) = current {
                row.set_value(v);
            }
            let reset = reset_button(knob, current);
            row.add_suffix(&reset);
            let default = knob.default;
            {
                let file = file.clone();
                let reset = reset.clone();
                row.connect_notify_local(Some("value"), move |row, _| {
                    let v = Value::Number(row.value());
                    reset.set_visible(v != default);
                    set(&file, knob.key, Some(v));
                });
            }
            let r = row.clone();
            reset.connect_clicked(move |_| {
                if let Value::Number(v) = default {
                    r.set_value(v);
                }
            });
            row.upcast()
        }
        Kind::Bool => {
            let row = adw::SwitchRow::new();
            row.set_title(knob.title);
            row.set_subtitle(&subtitle);
            row.set_subtitle_lines(3);
            if let Value::Bool(v) = current {
                row.set_active(v);
            }
            let file = file.clone();
            row.connect_notify_local(Some("active"), move |row, _| set(&file, knob.key, Some(Value::Bool(row.is_active()))));
            row.upcast()
        }
        Kind::Choice(choices) => {
            let labels: Vec<&str> = choices.iter().map(|c| choice_label(c)).collect();
            let row = adw::ComboRow::new();
            row.set_title(knob.title);
            row.set_subtitle(&subtitle);
            row.set_subtitle_lines(3);
            row.set_model(Some(&gtk::StringList::new(&labels)));
            if let Value::Choice(v) = current
                && let Some(i) = choices.iter().position(|c| *c == v)
            {
                row.set_selected(i as u32);
            }
            let file = file.clone();
            row.connect_notify_local(Some("selected"), move |row, _| {
                if let Some(c) = choices.get(row.selected() as usize) {
                    set(&file, knob.key, Some(Value::Choice(c)));
                }
            });
            row.upcast()
        }
    }
}

/// The bindings in effect, read from the running compositor (9장's cheatsheet).
fn bindings_group() -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    group.set_title("지금 쓰는 단축키");
    group.set_description(Some("바꾸려면 설정 파일의 [keys.bind]에 \"조합\" = \"동작\"을 적는다. 키를 눌러 기록하는 편집은 다음 단계다."));
    let out = Command::new("subline").args(["msg", "bindings"]).output();
    let lines: Vec<(String, String)> = match out {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| l.split_once('\t').map(|(c, a)| (c.to_owned(), a.to_owned())))
            .collect(),
        _ => Vec::new(),
    };
    if lines.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title("subline이 돌고 있지 않아 목록을 읽지 못했다");
        group.add(&row);
    }
    for (combo, action) in lines {
        let row = adw::ActionRow::new();
        row.set_title(&glib::markup_escape_text(&action));
        let label = gtk::Label::new(Some(&combo));
        label.add_css_class("dim-label");
        label.add_css_class("monospace");
        row.add_suffix(&label);
        group.add(&row);
    }
    group
}

fn section_page(section: &str, file: &Shared) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    for knob in KNOBS.iter().filter(|k| k.key.split('.').next() == Some(section)) {
        group.add(&knob_row(knob, file));
    }
    page.add(&group);
    if section == "keys" {
        page.add(&bindings_group());
    }
    page
}

/// Names for the first workspaces, shown in the overview's list (7장).
fn workspaces_page(file: &Shared) -> adw::PreferencesPage {
    const ROWS: usize = 9;
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    group.set_title("워크스페이스 이름");
    group.set_description(Some("오버뷰의 워크스페이스 목록에 보인다. 비워 두면 \"워크스페이스 N\"이다. 위에서부터 차례대로 붙는다."));
    let names = Rc::new(RefCell::new({
        let mut n = file.borrow().settings().workspace_names;
        n.resize(ROWS, String::new());
        n
    }));
    for i in 0..ROWS {
        let row = adw::EntryRow::new();
        row.set_title(&format!("워크스페이스 {}", i + 1));
        row.set_text(&names.borrow()[i]);
        let (file, names) = (file.clone(), names.clone());
        row.connect_changed(move |row| {
            names.borrow_mut()[i] = row.text().to_string();
            let names = names.borrow().clone();
            change(&file, |text| subline_config::edit_workspace_names(text, &names));
        });
        group.add(&row);
    }
    page.add(&group);
    page
}

fn system_page(file: &Shared) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    group.set_title("시스템");
    group.set_description(Some("subline의 화면이 생길 때까지 GNOME 설정의 해당 화면을 연다."));
    let have = Command::new("sh").args(["-c", "command -v gnome-control-center"]).output().is_ok_and(|o| o.status.success());
    for &(title, panel, icon) in SYSTEM {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.add_prefix(&gtk::Image::from_icon_name(icon));
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        row.set_activatable(have);
        row.set_sensitive(have);
        row.connect_activated(move |_| {
            // GNOME's panels refuse to start outside a GNOME session.
            let _ = Command::new("gnome-control-center").arg(panel).env("XDG_CURRENT_DESKTOP", "GNOME").spawn();
        });
        group.add(&row);
    }
    page.add(&group);
    let about = adw::PreferencesGroup::new();
    about.set_title("설정 파일");
    let row = adw::ActionRow::new();
    row.set_title(&file.borrow().path.display().to_string());
    row.set_subtitle("여기서 바꾼 값만 적힌다. 저장하면 바로 적용된다.");
    row.add_suffix(&gtk::Image::from_icon_name("document-open-symbolic"));
    row.set_activatable(true);
    let path = file.borrow().path.clone();
    row.connect_activated(move |_| {
        let _ = Command::new("xdg-open").arg(&path).spawn();
    });
    about.add(&row);
    page.add(&about);
    page
}

fn build(app: &adw::Application, bus: Option<zbus::Connection>) {
    let window = adw::ApplicationWindow::new(app);
    let ui = Ui { window: window.clone(), toasts: adw::ToastOverlay::new(), bus };
    let file: Shared = Rc::new(RefCell::new(File::load()));
    let mut pages: Vec<(String, &str, adw::PreferencesPage)> =
        SECTIONS.iter().map(|&(key, title, icon)| (title.to_owned(), icon, section_page(key, &file))).collect();
    pages.push(("워크스페이스".to_owned(), "view-grid-symbolic", workspaces_page(&file)));
    pages.push(("Wi-Fi".to_owned(), "network-wireless-symbolic", wifi::page(&ui)));
    pages.push(("블루투스".to_owned(), "bluetooth-symbolic", bluetooth::page(&ui)));
    pages.push(("시스템".to_owned(), "preferences-system-symbolic", system_page(&file)));

    let content_view = adw::ToolbarView::new();
    content_view.add_top_bar(&adw::HeaderBar::new());
    let content = adw::NavigationPage::new(&content_view, &pages[0].0);

    let list = gtk::ListBox::new();
    list.add_css_class("navigation-sidebar");
    for (title, icon, _) in &pages {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.set_margin_top(10);
        row.set_margin_bottom(10);
        row.set_margin_start(6);
        row.append(&gtk::Image::from_icon_name(icon));
        row.append(&gtk::Label::new(Some(title)));
        list.append(&row);
    }
    let sidebar_view = adw::ToolbarView::new();
    sidebar_view.add_top_bar(&adw::HeaderBar::new());
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&list));
    sidebar_view.set_content(Some(&scroll));
    let sidebar = adw::NavigationPage::new(&sidebar_view, "subline 설정");

    let split = adw::NavigationSplitView::new();
    split.set_sidebar(Some(&sidebar));
    split.set_content(Some(&content));

    let pages = Rc::new(pages);
    {
        let (content, content_view, split, pages) = (content.clone(), content_view.clone(), split.clone(), pages.clone());
        list.connect_row_selected(move |_, row| {
            let Some(row) = row else { return };
            let (title, _, page) = &pages[row.index() as usize];
            content.set_title(title);
            content_view.set_content(Some(page));
            split.set_show_content(true);
        });
    }
    list.select_row(list.row_at_index(0).as_ref());

    window.set_title(Some("subline 설정"));
    window.set_default_size(960, 720);
    ui.toasts.set_child(Some(&split));
    window.set_content(Some(&ui.toasts));
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 640sp").unwrap());
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(narrow);
    window.present();
}

fn main() -> glib::ExitCode {
    let context = glib::MainContext::default();
    let bus = context.block_on(zbus::Connection::system()).inspect_err(|err| eprintln!("subline-settings: system bus: {err}")).ok();
    let app = adw::Application::builder().application_id(APP_ID).build();
    {
        let bus = bus.clone();
        app.connect_activate(move |app| build(app, bus.clone()));
    }
    let code = app.run();
    if let Some(bus) = &bus {
        context.block_on(bluetooth::shutdown(bus));
    }
    code
}
