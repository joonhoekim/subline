//! The cursor page: every theme there is with its pictures, which move under the pointer and
//! come to rest as the shell's do, tapped to choose one; the folder for one's own.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::{cairo, gio, glib};
use subline_config::{Settings, Value};
use subline_cursor::{Colours, Cursors, FOLDER, Icon, Image, Listed, Origin, Play};
use subline_i18n::tr;

use crate::{file::Shared, pages::PageCtx, ui::Ui, widgets::icon_button};

const KEY: &str = "appearance.cursor_theme";

/// The shapes a card shows.
const SHAPES: [Icon; 4] = [Icon::Default, Icon::Pointer, Icon::Text, Icon::Wait];
/// A shape's cursor size and the room it has, in logical pixels.
const SIZE: i32 = 48;
const ROOM: i32 = 62;

/// The theme's name for people; the empty name is the system's.
pub fn title_of(name: &str, themes: &[Listed]) -> String {
    if name.is_empty() {
        return tr!("cursor-system");
    }
    themes
        .iter()
        .find(|t| t.name == name)
        .map_or_else(|| name.to_owned(), title)
}

/// A built-in theme's in the language spoken, another's as it says itself.
pub fn title(theme: &Listed) -> String {
    match (theme.origin, theme.name.as_str()) {
        (Origin::BuiltIn, "pixel") => tr!("cursor-theme-pixel"),
        (Origin::BuiltIn, "cat") => tr!("cursor-theme-cat"),
        (Origin::BuiltIn, "space") => tr!("cursor-theme-space"),
        (Origin::BuiltIn, "dungeon") => tr!("cursor-theme-dungeon"),
        (Origin::BuiltIn, "pizza") => tr!("cursor-theme-pizza"),
        (Origin::BuiltIn, "sprout") => tr!("cursor-theme-sprout"),
        (Origin::BuiltIn, "reef") => tr!("cursor-theme-reef"),
        (Origin::BuiltIn, "jelly") => tr!("cursor-theme-jelly"),
        _ => theme.title.clone(),
    }
}

fn origin_text(origin: Origin) -> String {
    match origin {
        Origin::BuiltIn => tr!("cursor-built-in"),
        Origin::Own => tr!("cursor-own"),
        Origin::Installed => tr!("cursor-installed"),
    }
}

fn now() -> Duration {
    Duration::from_micros(glib::monotonic_time().max(0) as u64)
}

/// A theme's shapes in a row.
struct Preview {
    area: gtk::DrawingArea,
    cursors: RefCell<Cursors>,
    colours: Cell<Colours>,
    plays: RefCell<[Play; SHAPES.len()]>,
    due: RefCell<Option<glib::SourceId>>,
}

impl Preview {
    fn new(cursors: Cursors) -> Rc<Self> {
        let area = gtk::DrawingArea::new();
        area.set_content_width(ROOM * SHAPES.len() as i32);
        area.set_content_height(ROOM);
        let preview = Rc::new(Self {
            area: area.clone(),
            cursors: RefCell::new(cursors),
            colours: Cell::new(Colours::default()),
            plays: RefCell::default(),
            due: RefCell::default(),
        });
        let weak = Rc::downgrade(&preview);
        area.set_draw_func(move |area, cr, _, _| {
            if let Some(preview) = weak.upgrade() {
                preview.draw(cr, area.scale_factor());
            }
        });
        let weak = Rc::downgrade(&preview);
        area.connect_unmap(move |_| {
            if let Some(due) = weak.upgrade().and_then(|p| p.due.take()) {
                due.remove();
            }
        });
        preview
    }

    /// The pointer is over the card, or it was tapped.
    fn moved(self: &Rc<Self>) {
        let now = now();
        let mut cursors = self.cursors.borrow_mut();
        for (play, icon) in self.plays.borrow_mut().iter_mut().zip(SHAPES) {
            play.moved(now, &cursors.timing(icon, SIZE as u32));
        }
        drop(cursors);
        self.area.queue_draw();
    }

    fn draw(self: &Rc<Self>, cr: &cairo::Context, scale: i32) {
        let (now, px) = (now(), (SIZE * scale) as u32);
        let moves = self.area.settings().is_gtk_enable_animations();
        let mut cursors = self.cursors.borrow_mut();
        let mut next: Option<Duration> = None;
        for (i, icon) in SHAPES.into_iter().enumerate() {
            let timing = cursors.timing(icon, px);
            let play = self.plays.borrow()[i];
            // Still until the pointer has been here.
            let shown = if moves && play != Play::default() {
                play.at(now, &timing)
            } else {
                Play::still()
            };
            next = next.into_iter().chain(shown.next).min();
            let image = cursors.image(icon, shown.part, shown.index, px, &self.colours.get());
            // Its place does not change as the frames do.
            let first = cursors.image(
                icon,
                subline_cursor::Part::Frames,
                0,
                px,
                &self.colours.get(),
            );
            if let (Some(image), Some(first)) = (image, first) {
                let left = |side: u32| ((ROOM * scale) as f64 - side as f64).max(0.0) / 2.0;
                let at = (
                    (i as i32 * ROOM * scale) as f64 + left(first.width).floor(),
                    left(first.height).floor(),
                );
                paint(cr, &image, at, scale);
            }
        }
        if let Some(due) = self.due.take() {
            due.remove();
        }
        if let Some(next) = next {
            let weak = Rc::downgrade(self);
            let id = glib::timeout_add_local_once(next, move || {
                if let Some(preview) = weak.upgrade() {
                    preview.due.take();
                    preview.area.queue_draw();
                }
            });
            self.due.replace(Some(id));
        }
    }
}

/// `image` with its corner at `at`, both in the display's own pixels.
fn paint(cr: &cairo::Context, image: &Image, at: (f64, f64), scale: i32) {
    let bgra: Vec<u8> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]]).to_ne_bytes())
        .collect();
    let (w, h) = (image.width as i32, image.height as i32);
    let Ok(surface) =
        cairo::ImageSurface::create_for_data(bgra, cairo::Format::ARgb32, w, h, w * 4)
    else {
        return;
    };
    surface.set_device_scale(scale as f64, scale as f64);
    let k = 1.0 / scale as f64;
    if cr.set_source_surface(&surface, at.0 * k, at.1 * k).is_ok() {
        cr.source().set_filter(cairo::Filter::Nearest);
        let _ = cr.paint();
    }
}

/// A theme's card; the empty name is the system's.
fn card(name: &str, title: &str, about: &str) -> (gtk::FlowBoxChild, Rc<Preview>) {
    let cursors = if name.is_empty() {
        Cursors::installed(&subline_cursor::system_theme())
    } else {
        subline_cursor::load(name)
            .unwrap_or_else(|_| Cursors::installed(&subline_cursor::system_theme()))
    };
    let preview = Preview::new(cursors);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
    column.add_css_class("cursor-card");
    preview.area.set_halign(gtk::Align::Center);
    column.append(&preview.area);
    let label = |text: &str, class: &str| {
        let label = gtk::Label::new(Some(text));
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars(24);
        label.add_css_class(class);
        column.append(&label);
    };
    label(title, "heading");
    label(about, "dim-label");
    let child = gtk::FlowBoxChild::new();
    child.set_widget_name(name);
    child.add_css_class("card");
    child.set_child(Some(&column));
    child.update_property(&[gtk::accessible::Property::Label(title)]);
    let motion = gtk::EventControllerMotion::new();
    {
        let preview = preview.clone();
        motion.connect_motion(move |_, _, _| preview.moved());
    }
    child.add_controller(motion);
    (child, preview)
}

/// The cards of every theme there is.
struct Gallery {
    flow: gtk::FlowBox,
    /// The name of the one chosen.
    chosen: gtk::Label,
    themes: RefCell<Vec<Listed>>,
    previews: RefCell<Vec<Rc<Preview>>>,
}

impl Gallery {
    fn fill(&self, themes: Vec<Listed>) {
        self.flow.remove_all();
        let system = (
            String::new(),
            tr!("cursor-system"),
            tr!("cursor-system-about"),
        );
        let listed = themes
            .iter()
            .map(|t| (t.name.clone(), title(t), origin_text(t.origin)));
        let previews = std::iter::once(system)
            .chain(listed)
            .map(|(name, title, about)| {
                let (child, preview) = card(&name, &title, &about);
                self.flow.append(&child);
                preview
            })
            .collect();
        self.previews.replace(previews);
        self.themes.replace(themes);
    }

    fn show(&self, settings: &Settings) {
        let name = settings.text(KEY);
        self.chosen.set_text(&title_of(name, &self.themes.borrow()));
        for preview in self.previews.borrow().iter() {
            preview.colours.set(Colours {
                accent: settings.accent(),
                ..Colours::default()
            });
            preview.area.queue_draw();
        }
        let chosen = (0..)
            .map_while(|at| self.flow.child_at_index(at))
            .find(|child| child.widget_name() == name);
        match chosen {
            Some(child) => self.flow.select_child(&child),
            None => self.flow.unselect_all(),
        }
    }
}

pub fn page(ctx: &mut PageCtx) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    group.set_title(&tr!("cursor-themes"));
    group.set_description(Some(&tr!("cursor-themes-about")));
    let row = adw::ActionRow::new();
    row.set_title(&tr!("cursor-chosen"));
    let chosen = gtk::Label::new(None);
    chosen.add_css_class("dim-label");
    row.add_suffix(&chosen);
    group.add(&row);
    ctx.rows.insert(KEY, row);

    let flow = gtk::FlowBox::new();
    flow.set_homogeneous(true);
    flow.set_min_children_per_line(1);
    flow.set_max_children_per_line(3);
    flow.set_row_spacing(10);
    flow.set_column_spacing(10);
    flow.set_margin_top(12);
    flow.set_selection_mode(gtk::SelectionMode::Single);
    let gallery = adw::PreferencesGroup::new();
    gallery.add(&flow);
    page.add(&group);
    page.add(&gallery);

    let shelf = Rc::new(Gallery {
        flow,
        chosen,
        themes: RefCell::default(),
        previews: RefCell::default(),
    });
    shelf.fill(subline_cursor::listed());
    {
        let (file, shelf) = (ctx.file.clone(), shelf.clone());
        let flow = shelf.flow.clone();
        flow.connect_child_activated(move |_, child| {
            let at = usize::try_from(child.index()).ok();
            if let Some(preview) = at.and_then(|i| shelf.previews.borrow().get(i).cloned()) {
                preview.moved();
            }
            choose(&file, &child.widget_name());
        });
    }
    // Looked for again whenever the page comes up or the window is come back to: a theme may have
    // been put in the folder since.
    let again = {
        let (file, shelf) = (ctx.file.clone(), shelf.clone());
        move || {
            let themes = subline_cursor::listed();
            if *shelf.themes.borrow() != themes {
                shelf.fill(themes);
                let settings = file.settings();
                file.quietly(|| shelf.show(&settings));
            }
        }
    };
    let again = Rc::new(again);
    {
        let again = again.clone();
        page.connect_map(move |_| again());
    }
    let shown = page.downgrade();
    ctx.ui.window.connect_is_active_notify(move |window| {
        if window.is_active() && shown.upgrade().is_some_and(|page| page.is_mapped()) {
            again();
        }
    });
    ctx.file.listen(move |settings| shelf.show(settings));

    let own = adw::PreferencesGroup::new();
    own.add(&folder_row(ctx.ui));
    page.add(&own);
    page
}

fn choose(file: &Shared, name: &str) {
    if file.updating() || file.settings().text(KEY) == name {
        return;
    }
    let value = (!name.is_empty()).then(|| Value::Text(subline_config::intern(name)));
    file.set(KEY, value);
}

fn folder_row(ui: &Ui) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(&tr!("cursor-folder"));
    row.set_subtitle(&glib::markup_escape_text(&FOLDER.dir().to_string_lossy()));
    let open = icon_button("folder-open-symbolic", &tr!("cursor-folder-open"));
    row.add_suffix(&open);
    row.set_activatable_widget(Some(&open));
    let ui = ui.clone();
    open.connect_clicked(move |_| {
        let dir = FOLDER.dir();
        if let Err(err) = std::fs::create_dir_all(&dir) {
            ui.report(&tr!("cursor-folder"), err);
            return;
        }
        gtk::FileLauncher::new(Some(&gio::File::for_path(&dir))).launch(
            Some(&ui.window),
            None::<&gio::Cancellable>,
            |_| {},
        );
    });
    row
}
