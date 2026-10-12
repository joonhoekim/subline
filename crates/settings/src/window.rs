//! The window: a sidebar of pages (or search results) beside the page shown. The selected
//! sidebar row decides the page, so the highlight always matches what is shown; activating a
//! row also brings the page forward when the view is collapsed. The page shown is remembered.

use std::{collections::HashMap, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::glib;

use crate::{
    about, apps, bluetooth, datetime, display, displays,
    file::{File, Shared, default_path},
    gestures,
    keys, knobs, locale,
    pages::{Extra, PAGES},
    power,
    search::{self, Hit},
    sound,
    state::State,
    ui::Ui,
    users, wifi, workspaces,
};

pub struct Window {
    file: Shared,
    split: adw::NavigationSplitView,
    sidebar: gtk::ListBox,
    rows: Vec<gtk::ListBoxRow>,
    knob_rows: HashMap<&'static str, adw::ActionRow>,
}

fn body(extra_page: &crate::pages::Page, ui: &Ui, file: &Shared, rows: &mut HashMap<&'static str, adw::ActionRow>) -> adw::PreferencesPage {
    match extra_page.extra {
        Extra::Display => display::page(ui, file, rows),
        Extra::Displays => displays::page(ui),
        Extra::Gestures => gestures::page(ui, file, rows),
        Extra::Keys => keys::page(ui, file, rows),
        Extra::Workspaces => workspaces::page(file, rows),
        Extra::Wifi => wifi::page(ui),
        Extra::Bluetooth => bluetooth::page(ui),
        Extra::Sound => sound::page(file, rows),
        Extra::DateTime => datetime::page(ui),
        Extra::Power => power::page(ui, file, rows),
        Extra::Apps => apps::page(ui, file),
        Extra::Locale => locale::page(ui),
        Extra::Users => users::page(ui),
        Extra::About => about::page(ui, file),
        Extra::None => {
            let page = adw::PreferencesPage::new();
            for group in extra_page.groups {
                page.add(&knobs::group(group, file, rows));
            }
            page
        }
    }
}

fn sidebar_row(title: &str, icon: &str) -> gtk::ListBoxRow {
    let bx = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    bx.append(&gtk::Image::from_icon_name(icon));
    let label = gtk::Label::new(Some(title));
    label.set_xalign(0.0);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    bx.append(&label);
    gtk::ListBoxRow::builder().child(&bx).build()
}

fn hit_row(hit: &Hit) -> gtk::ListBoxRow {
    let bx = gtk::Box::new(gtk::Orientation::Vertical, 2);
    bx.set_margin_top(6);
    bx.set_margin_bottom(6);
    let title = gtk::Label::new(Some(&hit.title));
    title.set_xalign(0.0);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let place = gtk::Label::new(Some(&hit.place));
    place.set_xalign(0.0);
    place.set_ellipsize(gtk::pango::EllipsizeMode::End);
    place.add_css_class("dim-label");
    place.add_css_class("caption");
    bx.append(&title);
    bx.append(&place);
    gtk::ListBoxRow::builder().child(&bx).build()
}

impl Window {
    pub fn build(app: &adw::Application, bus: Option<zbus::Connection>, start: Option<usize>) -> Rc<Self> {
        let window = adw::ApplicationWindow::new(app);
        let ui = Ui { window: window.clone(), toasts: adw::ToastOverlay::new(), bus };
        let file = File::open(default_path());
        {
            let ui = ui.clone();
            file.on_error(move |text| {
                ui.toast(text);
            });
        }

        let sidebar = gtk::ListBox::new();
        sidebar.add_css_class("navigation-sidebar");
        sidebar.set_selection_mode(gtk::SelectionMode::Single);
        let mut knob_rows = HashMap::new();
        let mut rows = Vec::new();
        let mut navs = Vec::new();
        let mut banners = Vec::new();
        for page in PAGES {
            let row = sidebar_row(page.title, page.icon);
            sidebar.append(&row);
            rows.push(row);
            let content = body(page, &ui, &file, &mut knob_rows);
            let banner = adw::Banner::new("설정 파일에 읽지 못한 값이 있어 그 자리는 기본값을 쓴다");
            banner.set_button_label(Some("자세히"));
            let view = adw::ToolbarView::new();
            view.add_top_bar(&adw::HeaderBar::new());
            view.add_top_bar(&banner);
            view.set_content(Some(&content));
            navs.push(adw::NavigationPage::builder().title(page.title).tag(page.id).child(&view).build());
            banners.push(banner);
        }

        let search_entry = gtk::SearchEntry::new();
        search_entry.set_placeholder_text(Some("설정 찾기"));
        search_entry.set_hexpand(true);
        let search_bar = gtk::SearchBar::new();
        search_bar.set_child(Some(&search_entry));
        search_bar.connect_entry(&search_entry);
        let search_button = gtk::ToggleButton::new();
        search_button.set_icon_name("system-search-symbolic");
        search_button.set_tooltip_text(Some("찾기 (Ctrl+F)"));
        search_button.bind_property("active", &search_bar, "search-mode-enabled").bidirectional().sync_create().build();
        let results = gtk::ListBox::new();
        results.add_css_class("navigation-sidebar");
        results.set_selection_mode(gtk::SelectionMode::None);
        let nothing = adw::StatusPage::builder().icon_name("system-search-symbolic").title("찾는 설정이 없다").build();
        nothing.add_css_class("compact");
        let side = gtk::Stack::new();
        let scroll = |child: &gtk::Widget| gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(child).vexpand(true).build();
        side.add_named(&scroll(sidebar.upcast_ref()), Some("pages"));
        side.add_named(&scroll(results.upcast_ref()), Some("results"));
        side.add_named(&nothing, Some("nothing"));

        let side_header = adw::HeaderBar::new();
        side_header.pack_start(&search_button);
        let side_view = adw::ToolbarView::new();
        side_view.add_top_bar(&side_header);
        side_view.add_top_bar(&search_bar);
        side_view.set_content(Some(&side));
        let side_page = adw::NavigationPage::builder().title("subline 설정").child(&side_view).build();

        let split = adw::NavigationSplitView::new();
        split.set_sidebar(Some(&side_page));
        split.set_content(Some(&navs[0]));
        split.set_min_sidebar_width(220.0);
        split.set_max_sidebar_width(280.0);

        {
            let file = file.clone();
            window.connect_close_request(move |_| {
                file.flush();
                glib::Propagation::Proceed
            });
        }
        window.set_title(Some("subline 설정"));
        window.set_default_size(960, 720);
        ui.toasts.set_child(Some(&split));
        window.set_content(Some(&ui.toasts));
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 640sp").unwrap());
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);

        let this = Rc::new(Window { file: file.clone(), split: split.clone(), sidebar: sidebar.clone(), rows, knob_rows });

        let navs = Rc::new(navs);
        {
            let (split, navs) = (split.clone(), navs.clone());
            sidebar.connect_row_selected(move |_, row| {
                let Some(row) = row else { return };
                let Some(i) = usize::try_from(row.index()).ok().filter(|&i| i < PAGES.len()) else { return };
                if split.content().as_ref() != Some(&navs[i]) {
                    split.set_content(Some(&navs[i]));
                }
                State { page: Some(PAGES[i].id.to_owned()) }.save();
            });
        }
        {
            let split = split.clone();
            sidebar.connect_row_activated(move |list, row| {
                if list.selected_row().as_ref() != Some(row) {
                    list.select_row(Some(row));
                }
                split.set_show_content(true);
            });
        }
        let about = crate::pages::find("about").expect("an about page");
        for banner in &banners {
            let this = this.clone();
            banner.connect_button_clicked(move |_| this.open(about, None));
        }
        {
            let file2 = file.clone();
            file.listen(move |_| {
                let bad = !file2.warnings().is_empty();
                for (banner, page) in banners.iter().zip(PAGES) {
                    banner.set_revealed(bad && page.extra != Extra::About);
                }
            });
        }

        let hits: Rc<std::cell::RefCell<Vec<Hit>>> = Rc::default();
        {
            let (results, side, hits) = (results.clone(), side.clone(), hits.clone());
            search_entry.connect_search_changed(move |entry| {
                while let Some(row) = results.row_at_index(0) {
                    results.remove(&row);
                }
                let query = entry.text();
                let found = search::search(&query);
                for hit in &found {
                    results.append(&hit_row(hit));
                }
                side.set_visible_child_name(match (query.trim().is_empty(), found.is_empty()) {
                    (true, _) => "pages",
                    (false, true) => "nothing",
                    (false, false) => "results",
                });
                hits.replace(found);
            });
        }
        {
            let this = this.clone();
            results.set_activate_on_single_click(true);
            results.connect_row_activated(move |_, row| {
                let hit = usize::try_from(row.index()).ok().and_then(|i| hits.borrow().get(i).cloned());
                if let Some(hit) = hit {
                    this.open(hit.page, hit.key);
                }
            });
        }
        {
            let entry = search_entry.clone();
            search_bar.connect_search_mode_enabled_notify(move |bar| {
                if !bar.is_search_mode() {
                    entry.set_text("");
                }
            });
        }
        let shortcuts = gtk::ShortcutController::new();
        shortcuts.set_scope(gtk::ShortcutScope::Managed);
        {
            let (bar, entry) = (search_bar.clone(), search_entry.clone());
            let split = split.clone();
            shortcuts.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string("<Control>f"),
                Some(gtk::CallbackAction::new(move |_, _| {
                    split.set_show_content(false);
                    bar.set_search_mode(true);
                    entry.grab_focus();
                    glib::Propagation::Stop
                })),
            ));
        }
        window.add_controller(shortcuts);

        let remembered = State::load().page.and_then(|id| crate::pages::find(&id));
        let first = start.or(remembered).unwrap_or(0);
        let forward = start.is_some() || remembered.is_some();
        this.select(first, forward);
        window.present();
        // The window's first focus selects the focused sidebar row, and the collapse breakpoint
        // applies after the first frames: put both on the page opened on once the window is up.
        let me = this.clone();
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            me.rows[first].grab_focus();
            me.select(first, forward);
        });
        this
    }

    /// Writes changes still waiting.
    pub fn flush(&self) {
        self.file.flush();
    }

    fn select(&self, page: usize, forward: bool) {
        let Some(row) = self.rows.get(page) else { return };
        if self.sidebar.selected_row().as_ref() != Some(row) {
            self.sidebar.select_row(Some(row));
        }
        if forward {
            self.split.set_show_content(true);
        }
    }

    /// Shows a page, and on it a knob's row, picked out for a moment.
    pub fn open(&self, page: usize, key: Option<&str>) {
        self.select(page, true);
        let Some(row) = key.and_then(|k| self.knob_rows.get(k)).cloned() else { return };
        glib::timeout_add_local_once(Duration::from_millis(150), move || {
            row.grab_focus();
            row.add_css_class("found");
            glib::timeout_add_local_once(Duration::from_millis(1600), move || row.remove_css_class("found"));
        });
    }
}
