//! The window: a sidebar of pages under their sections' headings (or search results) beside the
//! page shown. The selected sidebar row decides the page, so the highlight always matches what
//! is shown; activating a row also brings the page forward when the view is collapsed. The page
//! shown is remembered.

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::glib;
use subline_i18n::tr;

use crate::{
    file::{File, Shared, default_path},
    pages::{PAGES, PageCtx},
    search::{self, Hit},
    state::State,
    ui::Ui,
};

/// The window open now; built again when the language changes.
pub type Slot = Rc<RefCell<Option<Rc<Window>>>>;

pub struct Window {
    file: Shared,
    split: adw::NavigationSplitView,
    sidebar: gtk::ListBox,
    rows: Vec<gtk::ListBoxRow>,
    knob_rows: HashMap<&'static str, adw::ActionRow>,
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

/// The section's heading over the first page of each.
fn section_header(row: &gtk::ListBoxRow, before: Option<&gtk::ListBoxRow>) {
    let section = |row: &gtk::ListBoxRow| {
        usize::try_from(row.index())
            .ok()
            .and_then(|i| PAGES.get(i))
            .map(|p| p.section)
    };
    let Some(this) = section(row) else { return };
    if before.and_then(section) == Some(this) {
        row.set_header(None::<&gtk::Widget>);
        return;
    }
    if row.header().is_some() || this.title().is_empty() {
        return;
    }
    let label = gtk::Label::new(Some(&this.title()));
    label.set_xalign(0.0);
    label.add_css_class("heading");
    label.add_css_class("dim-label");
    label.set_margin_start(12);
    label.set_margin_top(if before.is_some() { 18 } else { 6 });
    label.set_margin_bottom(6);
    row.set_header(Some(&label));
}

/// Every page, built: the sidebar's rows and the pages they show, each with the banner about
/// unreadable values.
struct Stack {
    rows: Vec<gtk::ListBoxRow>,
    navs: Vec<adw::NavigationPage>,
    banners: Vec<adw::Banner>,
    knob_rows: HashMap<&'static str, adw::ActionRow>,
}

fn stack(ui: &Ui, file: &Shared) -> Stack {
    let mut stack = Stack {
        rows: Vec::new(),
        navs: Vec::new(),
        banners: Vec::new(),
        knob_rows: HashMap::new(),
    };
    for page in PAGES {
        stack.rows.push(sidebar_row(&(page.title)(), page.icon));
        let content = (page.build)(&mut PageCtx {
            ui,
            file,
            page,
            rows: &mut stack.knob_rows,
        });
        let banner = adw::Banner::new(&tr!("window-unreadable"));
        banner.set_button_label(Some(&tr!("window-details")));
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.add_top_bar(&banner);
        view.set_content(Some(&content));
        stack.navs.push(
            adw::NavigationPage::builder()
                .title((page.title)())
                .tag(page.id)
                .child(&view)
                .build(),
        );
        stack.banners.push(banner);
    }
    stack
}

/// The sidebar's side: the pages, or the search's results in their place.
struct Side {
    page: adw::NavigationPage,
    entry: gtk::SearchEntry,
    bar: gtk::SearchBar,
    results: gtk::ListBox,
    stack: gtk::Stack,
}

fn side(sidebar: &gtk::ListBox) -> Side {
    let entry = gtk::SearchEntry::new();
    entry.set_placeholder_text(Some(&tr!("window-search-placeholder")));
    entry.set_hexpand(true);
    let bar = gtk::SearchBar::new();
    bar.set_child(Some(&entry));
    bar.connect_entry(&entry);
    let button = gtk::ToggleButton::new();
    button.set_icon_name("system-search-symbolic");
    button.set_tooltip_text(Some(&tr!("window-search-tooltip")));
    button
        .bind_property("active", &bar, "search-mode-enabled")
        .bidirectional()
        .sync_create()
        .build();
    let results = gtk::ListBox::new();
    results.add_css_class("navigation-sidebar");
    results.set_selection_mode(gtk::SelectionMode::None);
    let nothing = adw::StatusPage::builder()
        .icon_name("system-search-symbolic")
        .title(tr!("window-nothing-found"))
        .build();
    nothing.add_css_class("compact");
    let stack = gtk::Stack::new();
    let scroll = |child: &gtk::Widget| {
        gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(child)
            .vexpand(true)
            .build()
    };
    stack.add_named(&scroll(sidebar.upcast_ref()), Some("pages"));
    stack.add_named(&scroll(results.upcast_ref()), Some("results"));
    stack.add_named(&nothing, Some("nothing"));

    let header = adw::HeaderBar::new();
    header.pack_start(&button);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.add_top_bar(&bar);
    view.set_content(Some(&stack));
    let page = adw::NavigationPage::builder()
        .title(tr!("window-title"))
        .child(&view)
        .build();
    Side {
        page,
        entry,
        bar,
        results,
        stack,
    }
}

impl Window {
    /// `start`: the page to open on, and on it `key`'s row to pick out.
    pub fn build(
        app: &adw::Application,
        bus: Option<zbus::Connection>,
        start: Option<usize>,
        key: Option<&'static str>,
        slot: &Slot,
    ) {
        let window = adw::ApplicationWindow::new(app);
        let ui = Ui {
            window: window.clone(),
            toasts: adw::ToastOverlay::new(),
            bus,
        };
        let file = File::open(default_path());
        subline_i18n::choose(file.settings().language());
        {
            let ui = ui.clone();
            file.on_error(move |text| {
                ui.toast(text);
            });
        }

        let sidebar = gtk::ListBox::new();
        sidebar.add_css_class("navigation-sidebar");
        sidebar.set_selection_mode(gtk::SelectionMode::Single);
        sidebar.set_header_func(section_header);
        let Stack {
            rows,
            navs,
            banners,
            knob_rows,
        } = stack(&ui, &file);
        for row in &rows {
            sidebar.append(row);
        }
        let side = side(&sidebar);

        let split = adw::NavigationSplitView::new();
        split.set_sidebar(Some(&side.page));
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
        window.set_title(Some(&tr!("window-title")));
        window.set_default_size(960, 720);
        ui.toasts.set_child(Some(&split));
        window.set_content(Some(&ui.toasts));
        let narrow =
            adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 640sp").unwrap());
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);

        let this = Rc::new(Window {
            file: file.clone(),
            split: split.clone(),
            sidebar: sidebar.clone(),
            rows,
            knob_rows,
        });
        this.follow_sidebar(navs);
        this.follow_warnings(banners);
        this.follow_search(&side);
        this.follow_language(app, ui.bus.clone(), &window, slot);
        window.add_controller(this.shortcuts(&side));

        let remembered = State::load().page.and_then(|id| crate::pages::find(&id));
        let first = start.or(remembered).unwrap_or(0);
        let forward = start.is_some() || remembered.is_some();
        this.select(first, forward);
        window.present();
        // The window's first focus selects the focused sidebar row, and the collapse breakpoint
        // applies after the first frames: put both on the page opened on once the window is up.
        {
            let this = this.clone();
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                this.rows[first].grab_focus();
                this.select(first, forward);
                if key.is_some() {
                    this.open(first, key);
                }
            });
        }
        slot.replace(Some(this));
    }

    /// The selected sidebar row decides the page shown, which is remembered.
    fn follow_sidebar(&self, navs: Vec<adw::NavigationPage>) {
        {
            let split = self.split.clone();
            self.sidebar.connect_row_selected(move |_, row| {
                let Some(row) = row else { return };
                let Some(i) = usize::try_from(row.index())
                    .ok()
                    .filter(|&i| i < PAGES.len())
                else {
                    return;
                };
                if split.content().as_ref() != Some(&navs[i]) {
                    split.set_content(Some(&navs[i]));
                }
                State {
                    page: Some(PAGES[i].id.to_owned()),
                }
                .save();
            });
        }
        let split = self.split.clone();
        self.sidebar.connect_row_activated(move |list, row| {
            if list.selected_row().as_ref() != Some(row) {
                list.select_row(Some(row));
            }
            split.set_show_content(true);
        });
    }

    /// Every page but 정보 shows a banner while the file has values that could not be read;
    /// its button opens 정보, which lists them.
    fn follow_warnings(self: &Rc<Self>, banners: Vec<adw::Banner>) {
        let about = crate::pages::find("about").unwrap_or(0);
        for banner in &banners {
            let this = self.clone();
            banner.connect_button_clicked(move |_| this.open(about, None));
        }
        let file = self.file.clone();
        self.file.listen(move |_| {
            let bad = !file.warnings().is_empty();
            for (banner, page) in banners.iter().zip(PAGES) {
                banner.set_revealed(bad && page.id != "about");
            }
        });
    }

    /// Another language chosen: the window is built again in it, on the same page.
    fn follow_language(
        &self,
        app: &adw::Application,
        bus: Option<zbus::Connection>,
        window: &adw::ApplicationWindow,
        slot: &Slot,
    ) {
        let (app, window, file, slot) =
            (app.clone(), window.clone(), self.file.clone(), slot.clone());
        let built = subline_i18n::lang();
        let gone = std::cell::Cell::new(false);
        self.file.listen(move |settings| {
            subline_i18n::choose(settings.language());
            if gone.get() || subline_i18n::lang() == built {
                return;
            }
            gone.set(true);
            let (app, window, file, bus, slot) = (
                app.clone(),
                window.clone(),
                file.clone(),
                bus.clone(),
                slot.clone(),
            );
            glib::idle_add_local_once(move || {
                file.close();
                let page = State::load().page.and_then(|id| crate::pages::find(&id));
                Window::build(&app, bus, page, None, &slot);
                window.destroy();
            });
        });
    }

    fn follow_search(self: &Rc<Self>, side: &Side) {
        let hits: Rc<RefCell<Vec<Hit>>> = Rc::default();
        {
            let (results, stack, hits) = (side.results.clone(), side.stack.clone(), hits.clone());
            side.entry.connect_search_changed(move |entry| {
                while let Some(row) = results.row_at_index(0) {
                    results.remove(&row);
                }
                let query = entry.text();
                let found = search::search(&query);
                for hit in &found {
                    results.append(&hit_row(hit));
                }
                stack.set_visible_child_name(match (query.trim().is_empty(), found.is_empty()) {
                    (true, _) => "pages",
                    (false, true) => "nothing",
                    (false, false) => "results",
                });
                hits.replace(found);
            });
        }
        {
            let this = self.clone();
            side.results.set_activate_on_single_click(true);
            side.results.connect_row_activated(move |_, row| {
                let hit = usize::try_from(row.index())
                    .ok()
                    .and_then(|i| hits.borrow().get(i).cloned());
                if let Some(hit) = hit {
                    this.open(hit.page, hit.key);
                }
            });
        }
        let entry = side.entry.clone();
        side.bar.connect_search_mode_enabled_notify(move |bar| {
            if !bar.is_search_mode() {
                entry.set_text("");
            }
        });
    }

    /// Ctrl+F opens the search, over the sidebar when the view is collapsed.
    fn shortcuts(&self, side: &Side) -> gtk::ShortcutController {
        let shortcuts = gtk::ShortcutController::new();
        shortcuts.set_scope(gtk::ShortcutScope::Managed);
        let (bar, entry, split) = (side.bar.clone(), side.entry.clone(), self.split.clone());
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>f"),
            Some(gtk::CallbackAction::new(move |_, _| {
                split.set_show_content(false);
                bar.set_search_mode(true);
                entry.grab_focus();
                glib::Propagation::Stop
            })),
        ));
        shortcuts
    }

    /// Writes changes still waiting.
    pub fn flush(&self) {
        self.file.flush();
    }

    fn select(&self, page: usize, forward: bool) {
        let Some(row) = self.rows.get(page) else {
            return;
        };
        if self.sidebar.selected_row().as_ref() != Some(row) {
            self.sidebar.select_row(Some(row));
        }
        if let Some(viewport) = self.sidebar.parent().and_downcast::<gtk::Viewport>() {
            viewport.scroll_to(row, None);
        }
        if forward {
            self.split.set_show_content(true);
        }
    }

    /// Shows a page, and on it a knob's row, picked out for a moment.
    pub fn open(&self, page: usize, key: Option<&str>) {
        self.select(page, true);
        let Some(row) = key.and_then(|k| self.knob_rows.get(k)).cloned() else {
            return;
        };
        // A row folded away is opened to first, and taken once it has slid open.
        let (mut up, mut wait) = (row.parent(), 150);
        while let Some(widget) = up {
            if let Some(folded) = widget
                .downcast_ref::<adw::ExpanderRow>()
                .filter(|f| !f.is_expanded())
            {
                folded.set_expanded(true);
                wait = 500;
            }
            up = widget.parent();
        }
        glib::timeout_add_local_once(Duration::from_millis(wait), move || {
            row.grab_focus();
            row.add_css_class("found");
            glib::timeout_add_local_once(Duration::from_millis(1600), move || {
                row.remove_css_class("found")
            });
        });
    }
}
