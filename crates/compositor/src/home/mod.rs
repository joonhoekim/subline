//! Home: a clock over a searchable grid of the installed apps.

mod touch;

use std::{collections::HashMap, time::Instant};

use smithay::{
    backend::renderer::element::{
        Kind,
        solid::{SolidColorBuffer, SolidColorRenderElement},
    },
    desktop::Window,
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle, Scale, Size},
};
use subline_i18n::tr;
use subline_ipc::View;

use crate::look::{Role, role};
use crate::{
    bake::{Bake, Baked, Textures, bake_into},
    desktop::{self, Entry},
    motion::{Camera, Motion, SETTLED_PX, Scroller},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Here},
    tile::Layout,
};
use crate::{
    look::pal,
    theme::{FONT_BODY, FONT_CLOCK, FONT_DATE, FONT_LABEL},
};

const SLOT: (i32, i32) = (108, 116);
const ICON: i32 = 60;
const TILE_FONT: f32 = 28.0;
const WIDGET_H: i32 = 168;
const SEARCH: (i32, i32) = (480, 44);
const SEARCH_TOP: i32 = 106;
/// Between a clock in dots and the date under it.
const CLOCK_GAP: i32 = 12;
/// The date's top under the clock's.
pub const DATE_TOP: i32 = 70;
const PAD: i32 = 16;
/// How far home sits below its place while it fades in, rising as it comes.
const RISE: f64 = 40.0;
/// A found row, its icon, a title over rows.
const ROW_H: i32 = 52;
const ROW_ICON: i32 = 32;
const HEAD_H: i32 = 32;
/// Between the frequent apps and every app, a rule in the middle.
const RULE_GAP: i32 = 12;
/// A category on the grid: the row its name takes (the box's top line through its middle), the
/// box's corners and the room under its apps and between boxes.
const GROUP_TITLE: i32 = 30;
const GROUP_RADIUS: i32 = 14;
const GROUP_END: i32 = 6;
const GROUP_GAP: i32 = 12;
/// Between the box's line and its name, each side.
const GROUP_NAME_GAP: i32 = 6;
/// How far a box reaches past its slots each side; the grid leaves `PAD` on either side.
const GROUP_OUT: i32 = 8;
/// Home as a panel over windows: its corners, and how dark the windows around it go.
const PANEL_RADIUS: i32 = 20;
const PANEL_DIM: f64 = 0.5;

pub struct App {
    /// The desktop file id.
    pub id: String,
    id_lower: String,
    wm_class: Option<String>,
    pub name: String,
    lower: String,
    terms: String,
    pub icon: Option<String>,
    exec: String,
    terminal: bool,
    /// SingleMainWindow: opening it again goes to the window it has.
    single: bool,
    /// Its desktop actions ("New Window"), by name, with their commands.
    actions: Vec<(String, String)>,
}

#[derive(Default)]
pub struct Home {
    apps: Option<Vec<App>>,
    /// Logical px, 0 or less.
    scroll: Scroller,
    /// Names cut to fit under their icons; shaping text is not cheap.
    fitted: HashMap<usize, String>,
    found: HashMap<String, Option<usize>>,
    /// `home.hidden`, lowercased: apps the grid and the search leave out, the dock still finds.
    hidden: Vec<String>,
    /// Counts the changes to `hidden`, for the pictures to follow.
    hidden_changes: u64,
    /// `[[home.categories]]`: each name with its apps' ids, lowercased, without `.desktop`.
    categories: Vec<(String, Vec<String>)>,
    categories_changes: u64,
    /// The groups as worked out last, and what from.
    groups: Option<((u64, u64, u64), Vec<Group>)>,
    /// The slot picked with the arrow keys, by its place among those shown, and the search it was
    /// picked in: typing more picks again. While a search has none picked, its first is.
    chosen: Option<(String, usize)>,
    menu: Option<HomeMenu>,
    menu_fade: crate::draw::MenuFade<(smithay::output::Output, usize)>,
    /// When each app was opened, read once, and how many times since.
    launches: Option<crate::launches::Launches>,
    opened: u64,
    /// The frequent row as worked out last, for how many, what it was worked out from.
    frequent: Option<((usize, u64, u64, u64), Vec<usize>)>,
    /// The search whose answer was copied.
    copied: Option<String>,
    /// How many times home has been drawn into its texture.
    pub bakes: u64,
    /// Counts the times the apps are read again, for the pictures to follow.
    listed: u64,
    dirs: AppDirs,
    /// The finger on home.
    touch: Option<touch::HomeTouch>,
}

/// The folders desktop entries are read from: an app installed or removed changes one.
struct AppDirs(Vec<subline_config::file::Watch>);

impl Default for AppDirs {
    fn default() -> Self {
        Self(
            desktop::data_dirs()
                .into_iter()
                .map(|d| subline_config::file::Watch::new(d.join("applications")))
                .collect(),
        )
    }
}

impl Home {
    pub fn is_moving(&self) -> bool {
        self.scroll.slide.motion.is_moving() || self.menu_fade.is_moving()
    }

    /// The grid is at rest at its top.
    pub fn at_top(&self) -> bool {
        self.scroll.slide.target == 0.0 && !self.is_moving()
    }

    pub fn tick(&mut self, now: Instant, omega: f64) -> bool {
        if self.menu.is_none() {
            self.menu_fade.close(now, omega);
        }
        self.menu_fade.tick(now);
        !self.scroll.slide.settled(now, SETTLED_PX)
    }

    /// Read the apps again: names in another language, or apps installed or removed.
    pub fn forget_apps(&mut self) {
        self.apps = None;
        self.fitted.clear();
        self.found.clear();
        self.listed += 1;
    }

    /// Whether an app was installed, removed or changed since last asked.
    pub fn apps_changed(&mut self) -> bool {
        self.dirs
            .0
            .iter_mut()
            .fold(false, |any, w| w.changed() | any)
    }

    /// Whether the apps left out changed.
    pub fn set_hidden(&mut self, ids: &[String]) -> bool {
        let hidden: Vec<String> = ids.iter().map(|id| id.to_lowercase()).collect();
        if hidden == self.hidden {
            return false;
        }
        self.hidden = hidden;
        self.hidden_changes += 1;
        true
    }

    /// Whether the categories changed.
    pub fn set_categories(&mut self, categories: &[subline_config::categories::Category]) -> bool {
        let key = |id: &String| {
            let id = id.to_lowercase();
            id.strip_suffix(".desktop").map(str::to_owned).unwrap_or(id)
        };
        let categories: Vec<(String, Vec<String>)> = categories
            .iter()
            .map(|c| (c.name.clone(), c.apps.iter().map(key).collect()))
            .collect();
        if categories == self.categories {
            return false;
        }
        self.categories = categories;
        self.categories_changes += 1;
        true
    }

    pub fn has_categories(&self) -> bool {
        !self.categories.is_empty()
    }

    /// Every app shown without a search under the categories it is written in, in the order
    /// written, then those in none under "other" by name; none when no category has an app shown.
    fn groups(&mut self) -> Vec<Group> {
        let from = (self.listed, self.hidden_changes, self.categories_changes);
        if let Some((f, groups)) = &self.groups
            && *f == from
        {
            return groups.clone();
        }
        let shown = self.shown("");
        let apps = self.apps.as_deref().unwrap_or_default();
        let by_id: HashMap<&str, usize> = shown
            .iter()
            .map(|&i| (apps[i].id_lower.as_str(), i))
            .collect();
        let mut placed = vec![false; apps.len()];
        let mut groups: Vec<Group> = Vec::new();
        for (name, ids) in &self.categories {
            let mut members: Vec<usize> = Vec::new();
            for &i in ids.iter().filter_map(|id| by_id.get(id.as_str())) {
                if !members.contains(&i) {
                    members.push(i);
                    placed[i] = true;
                }
            }
            if !members.is_empty() {
                groups.push(Group {
                    name: name.clone(),
                    apps: members,
                });
            }
        }
        let rest: Vec<usize> = shown.iter().copied().filter(|&i| !placed[i]).collect();
        if !groups.is_empty() && !rest.is_empty() {
            groups.push(Group {
                name: tr!("home-category-other"),
                apps: rest,
            });
        }
        self.groups = Some((from, groups.clone()));
        groups
    }

    fn apps(&mut self) -> &[App] {
        self.apps.get_or_insert_with(load_apps)
    }

    pub fn app(&mut self, index: usize) -> Option<&App> {
        self.apps().get(index)
    }

    /// The app a window's app_id (or a desktop file id) belongs to: by desktop file id, then
    /// StartupWMClass, then the ids' last segments, as icons are found.
    pub fn find(&mut self, app_id: &str) -> Option<usize> {
        if let Some(found) = self.found.get(app_id) {
            return *found;
        }
        let lower = app_id.to_lowercase();
        let last = |id: &str| id.rsplit('.').next().unwrap_or(id).to_owned();
        let found = {
            let apps = self.apps();
            let by = |f: &dyn Fn(&App) -> bool| apps.iter().position(f);
            by(&|a| a.id_lower == lower)
                .or_else(|| by(&|a| a.wm_class.as_deref() == Some(lower.as_str())))
                .or_else(|| by(&|a| last(&a.id_lower) == lower || a.id_lower == last(&lower)))
                .or_else(|| by(&|a| last(&a.id_lower) == last(&lower)))
        };
        self.found.insert(app_id.to_owned(), found);
        found
    }

    fn chosen(&self, query: &str) -> Option<usize> {
        match &self.chosen {
            Some((q, at)) if q == query => Some(*at),
            // The palette alone picks nothing, for Enter not to do what happens to be first.
            _ => (!query.trim().is_empty() && query.trim() != ">").then_some(0),
        }
    }

    pub fn forget_chosen(&mut self) {
        self.chosen = None;
    }

    pub fn copy(&mut self, query: &str) {
        self.copied = Some(query.to_owned());
    }

    pub fn copied(&self, query: &str) -> bool {
        self.copied.as_deref() == Some(query)
    }

    fn launches(&mut self) -> &mut crate::launches::Launches {
        self.launches
            .get_or_insert_with(crate::launches::Launches::load)
    }

    /// App `index` was opened, for the frequent row.
    fn record(&mut self, index: usize) {
        let Some(id) = self.app(index).map(|a| a.id.clone()) else {
            return;
        };
        self.launches().record(&id, crate::launches::now());
        self.opened += 1;
    }

    /// Up to `n` of the apps shown, opened most lately and often.
    fn frequent(&mut self, n: usize) -> Vec<usize> {
        let from = (n, self.opened, self.listed, self.hidden_changes);
        if let Some((f, row)) = &self.frequent
            && *f == from
        {
            return row.clone();
        }
        let shown = self.shown("");
        self.launches();
        let apps = self.apps.as_deref().unwrap_or_default();
        let ids = shown.iter().map(|&i| apps[i].id.as_str());
        let top = self
            .launches
            .as_ref()
            .map_or_else(Vec::new, |l| l.top(ids, n, crate::launches::now()));
        let row: Vec<usize> = top
            .into_iter()
            .filter_map(|id| shown.iter().copied().find(|&i| apps[i].id == id))
            .collect();
        self.frequent = Some((from, row.clone()));
        row
    }

    /// The apps matching `query` (every one when it is empty): names that start with it first,
    /// then names with it inside, then generic names and keywords, each by name.
    fn shown(&mut self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.apps();
        if query.starts_with('>') {
            return Vec::new();
        }
        let hidden = &self.hidden;
        let mut found: Vec<(u8, usize)> = self
            .apps
            .as_deref()
            .unwrap_or_default()
            .iter()
            .enumerate()
            .filter(|(_, a)| !hidden.contains(&a.id_lower))
            .filter_map(|(i, a)| {
                let name = &a.lower;
                let rank =
                    if query.is_empty() || name.split_whitespace().any(|w| w.starts_with(&query)) {
                        0
                    } else if name.contains(&query) {
                        1
                    } else if a.terms.contains(&query) {
                        2
                    } else {
                        return None;
                    };
                Some((rank, i))
            })
            .collect();
        found.sort();
        found.into_iter().map(|(_, i)| i).collect()
    }
}

/// An app's menu, opened by a long press or a right click on its icon, on the display it was
/// opened on; it closes if the search changes under it.
struct HomeMenu {
    app: usize,
    output: smithay::output::Output,
    query: String,
    /// The app's icon as it was then.
    icon: Rectangle<i32, Logical>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HomeChoice {
    /// One of the app's desktop actions.
    Action(usize),
    Pin,
    Unpin,
    Hide,
}

/// A category on home's grid: its name over its apps.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub apps: Vec<usize>,
}

/// Home as drawn in one cell's place: how far across and down the screen and how strongly.
#[derive(Debug, Clone, Copy)]
pub struct HomeSlot {
    pub dx: i32,
    pub dy: i32,
    pub alpha: f64,
    pub active: bool,
    /// The cell it is in.
    pub index: usize,
    /// Nothing is open there, so what empty cells show stands in for home.
    pub rest: bool,
}

struct Slot {
    icon: Rectangle<i32, Logical>,
    label: Point<i32, Logical>,
    app: usize,
}

/// A category's box on the grid: its name, starting at `name_x` on the box's top line.
struct GroupBox {
    name: String,
    rect: Rectangle<i32, Logical>,
    name_x: i32,
}

/// A found row: where, and which of `HomeFacts::found`.
struct Line {
    rect: Rectangle<i32, Logical>,
    found: usize,
}

/// What the keys pick: a slot or a row, by its place in the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pick {
    Slot(usize),
    Line(usize),
}

/// Home's scrolling part laid out at an offset: the apps' slots (the frequent ones first), the
/// rows found, the titles over them, the rule under the frequent apps, and in the keys' order
/// what can be picked with the line of the sheet it is on.
struct Sheet {
    slots: Vec<Slot>,
    /// The categories' boxes and names.
    boxes: Vec<GroupBox>,
    lines: Vec<Line>,
    heads: Vec<(String, Point<i32, Logical>)>,
    rule: Option<Rectangle<i32, Logical>>,
    picks: Vec<(Pick, usize)>,
    /// What it scrolls in.
    area: Rectangle<i32, Logical>,
    /// How far up it scrolls at most.
    min: f64,
    height: i32,
}

impl Sheet {
    fn slot_hit(slot: &Slot) -> Rectangle<i32, Logical> {
        Rectangle::new(
            slot.icon.loc - Point::from(((SLOT.0 - ICON) / 2, 8)),
            SLOT.into(),
        )
    }

    /// Where pick `at` is, on the screen.
    fn rect(&self, at: usize) -> Option<Rectangle<i32, Logical>> {
        match self.picks.get(at)?.0 {
            Pick::Slot(i) => Some(Self::slot_hit(self.slots.get(i)?)),
            Pick::Line(i) => Some(self.lines.get(i)?.rect),
        }
    }

    /// The plate behind pick `at`.
    fn plate(&self, at: usize) -> Option<Rectangle<i32, Logical>> {
        match self.picks.get(at)?.0 {
            Pick::Slot(i) => {
                let icon = self.slots.get(i)?.icon;
                Some(Rectangle::new(
                    icon.loc - Point::from(((SLOT.0 - ICON) / 2 - 6, 6)),
                    (SLOT.0 - 12, SLOT.1 - 18).into(),
                ))
            }
            Pick::Line(i) => Some(self.lines.get(i)?.rect),
        }
    }

    fn pick_at(&self, pos: Point<f64, Logical>) -> Option<usize> {
        if !self.area.to_f64().contains(pos) {
            return None;
        }
        (0..self.picks.len()).find(|&at| self.rect(at).is_some_and(|r| r.to_f64().contains(pos)))
    }

    /// From the content's top, the span of everything that shows in the area at `offset` (the
    /// sheet laid out at none): what of the grid's bands is drawn.
    fn showing(&self, offset: i32) -> Option<(i32, i32)> {
        let top = self.area.loc.y;
        let spans = self
            .slots
            .iter()
            .map(|c| {
                let r = Self::slot_hit(c);
                (r.loc.y, r.loc.y + r.size.h)
            })
            .chain(
                self.lines
                    .iter()
                    .map(|l| (l.rect.loc.y, l.rect.loc.y + l.rect.size.h)),
            )
            .chain(self.heads.iter().map(|(_, p)| (p.y, p.y + HEAD_H)))
            .chain(self.boxes.iter().map(|b| {
                (
                    b.rect.loc.y - GROUP_TITLE / 2,
                    b.rect.loc.y + b.rect.size.h + 1,
                )
            }))
            .chain(
                self.rule
                    .iter()
                    .map(|r| (r.loc.y - RULE_GAP, r.loc.y + RULE_GAP)),
            )
            .map(|(a, b)| (a - top, b - top))
            .filter(|(a, b)| a + offset < self.area.size.h && b + offset > 0);
        spans.fold(None, |span, (a, b)| {
            Some(span.map_or((a, b), |(x, y): (i32, i32)| (x.min(a), y.max(b))))
        })
    }

    /// The pick on the next line up (`down` false) or down, as near across as that line goes.
    fn step(&self, at: usize, down: bool) -> usize {
        let Some(&(_, line)) = self.picks.get(at) else {
            return at;
        };
        let col = self.picks[..at]
            .iter()
            .rev()
            .take_while(|(_, l)| *l == line)
            .count();
        let to = if down {
            line + 1
        } else {
            match line.checked_sub(1) {
                Some(l) => l,
                None => return at,
            }
        };
        let on: Vec<usize> = (0..self.picks.len())
            .filter(|&i| self.picks[i].1 == to)
            .collect();
        on.get(col).or(on.last()).copied().unwrap_or(at)
    }

    fn put_slots(&mut self, apps: &[usize], left: i32, top: i32, columns: i32, line: usize) {
        for (i, &app) in apps.iter().enumerate() {
            let (col, row) = (i as i32 % columns, i as i32 / columns);
            let x = left + col * SLOT.0 + (SLOT.0 - ICON) / 2;
            let y = top + row * SLOT.1 + 8;
            self.picks
                .push((Pick::Slot(self.slots.len()), line + row as usize));
            self.slots.push(Slot {
                icon: Rectangle::new((x, y).into(), (ICON, ICON).into()),
                label: (x + ICON / 2, y + ICON + 6).into(),
                app,
            });
        }
    }
}

/// What home shows that is not its own: the search typed, the field's state, and where the
/// on-screen keyboard's top is while it is up.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeFacts {
    pub query: String,
    /// The search field is focused, and whether its text is selected.
    pub field: Option<bool>,
    pub keys: Option<i32>,
    /// `appearance.text_scale`.
    pub text: f64,
    /// What the keys picked, by its place in the keys' order.
    pub chosen: Option<usize>,
    /// What the search found besides apps.
    pub found: Vec<crate::found::Found>,
    /// The frequent apps' row, without a search.
    pub frequent: Vec<usize>,
    /// The apps under their categories, shown without a search; none for one grid by name.
    pub groups: Vec<Group>,
    /// Whether the categories are on, when there are any to turn on: the button by the search.
    pub categorize: Option<bool>,
    /// Shown as a panel over windows, this part of the display wide and high.
    pub panel: Option<(f64, f64)>,
}

/// Where home's parts sit under its top at a text size: the date, the search field and the
/// grid, moved down as the text above them grows; never closer than at size 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Widget {
    pub date: i32,
    pub search_top: i32,
    pub search_h: i32,
    pub grid: i32,
}

pub fn widget(text: f64) -> Widget {
    let px = |v: i32| (v as f64 * text.max(1.0)).round() as i32;
    Widget {
        date: px(DATE_TOP),
        search_top: px(SEARCH_TOP),
        search_h: px(SEARCH.1),
        grid: px(WIDGET_H),
    }
}

/// Home as a panel this part of the display wide and high, when it is set to be one and comes
/// over the windows of the cell at hand in `layout`; an empty cell's home is the cell's.
pub fn panel(settings: &subline_config::Settings, layout: &Layout) -> Option<(f64, f64)> {
    if settings.choice("home.style") != "window" {
        return None;
    }
    (!layout.cells()[layout.current_cell()].windows().is_empty()).then(|| {
        (
            settings.number("home.window_width"),
            settings.number("home.window_height"),
        )
    })
}

/// Where home lays itself out on a display: the whole of it, under the top bar and over the dock,
/// or a panel in its middle over the windows, without the clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// What home is drawn in.
    pub view: Rectangle<i32, Logical>,
    /// Where its parts start under `view`'s top.
    top: i32,
    /// Where the grid ends, the keyboard aside.
    end: i32,
    pub panel: bool,
}

/// Home on a display showing `view`; `panel`: as a panel this part of the display wide and high.
pub fn frame(
    view: Rectangle<i32, Logical>,
    insets: crate::state::Insets,
    band: i32,
    panel: Option<(f64, f64)>,
) -> Frame {
    let dock = crate::dock::height(band);
    let Some((w, h)) = panel else {
        return Frame {
            view,
            top: insets.top,
            end: view.loc.y + view.size.h - dock - 8,
            panel: false,
        };
    };
    let area = Rectangle::<i32, Logical>::new(
        (view.loc.x, view.loc.y + insets.top).into(),
        (view.size.w, (view.size.h - insets.top - dock).max(0)).into(),
    );
    let w = ((view.size.w as f64 * w).round() as i32)
        .max(3 * SLOT.0 + 2 * PAD)
        .min(area.size.w);
    let h = ((view.size.h as f64 * h).round() as i32).min(area.size.h);
    let rect = Rectangle::new(
        (
            area.loc.x + (area.size.w - w) / 2,
            area.loc.y + (area.size.h - h) / 2,
        )
            .into(),
        (w, h).into(),
    );
    Frame {
        view: rect,
        top: 0,
        end: rect.loc.y + rect.size.h - PAD,
        panel: true,
    }
}

impl Frame {
    /// Where the search field and the grid start under the top: under the clock and the date,
    /// or at the panel's top.
    fn parts(&self, text: f64) -> Widget {
        let widget = widget(text);
        match self.panel {
            true => Widget {
                date: 0,
                search_top: 0,
                search_h: widget.search_h,
                grid: widget.search_h + PAD,
            },
            false => widget,
        }
    }

    /// Where the grid ends: above the dock or the panel's end, or the keyboard.
    fn bottom(&self, keys: Option<i32>) -> i32 {
        keys.map_or(self.end, |top| top.min(self.end))
    }

    fn columns(&self) -> i32 {
        ((self.view.size.w - 2 * PAD) / SLOT.0).max(3)
    }
}

fn search_box(frame: &Frame, text: f64) -> Rectangle<i32, Logical> {
    let view = frame.view;
    let w = SEARCH.0.min(view.size.w - 2 * PAD);
    let widget = frame.parts(text);
    Rectangle::new(
        (
            view.loc.x + (view.size.w - w) / 2,
            view.loc.y + frame.top + PAD + widget.search_top,
        )
            .into(),
        (w, widget.search_h).into(),
    )
}

/// The button at the search field's right end that turns the categories on and off.
fn categories_button(frame: &Frame, text: f64) -> Rectangle<i32, Logical> {
    let field = search_box(frame, text);
    let side = field.size.h - 8;
    Rectangle::new(
        (field.loc.x + field.size.w - 4 - side, field.loc.y + 4).into(),
        (side, side).into(),
    )
}

impl Home {
    /// Home's scrolling part on a display showing `view`, scrolled by `offset`: what was found
    /// first (an answer, a command), the frequent apps over a rule, the apps, then the windows and
    /// settings found under their titles.
    fn sheet(&mut self, frame: &Frame, facts: &HomeFacts, offset: f64) -> Sheet {
        let view = frame.view;
        let shown = self.shown(&facts.query);
        let columns = frame.columns();
        let width = columns * SLOT.0;
        let left = view.loc.x + (view.size.w - width) / 2;
        let top = view.loc.y + frame.top + PAD + frame.parts(facts.text).grid;
        let bottom = frame.bottom(facts.keys);
        // A short display (800x600 at scale 2) leaves the apps no room under the clock.
        let area = Rectangle::new(
            (view.loc.x, top).into(),
            (view.size.w, (bottom - top).max(0)).into(),
        );
        let mut sheet = Sheet {
            slots: Vec::new(),
            boxes: Vec::new(),
            lines: Vec::new(),
            heads: Vec::new(),
            rule: None,
            picks: Vec::new(),
            area,
            min: 0.0,
            height: 0,
        };
        let top = top + offset.round() as i32;
        let (mut y, mut line) = (0, 0);
        let row = |y: i32| {
            Rectangle::<i32, Logical>::new((left + 8, top + y).into(), (width - 16, ROW_H).into())
        };
        let found = |first: bool| {
            facts
                .found
                .iter()
                .enumerate()
                .filter(move |(_, f)| f.kind.first() == first)
        };
        for (i, _) in found(true) {
            sheet.picks.push((Pick::Line(sheet.lines.len()), line));
            sheet.lines.push(Line {
                rect: row(y),
                found: i,
            });
            (y, line) = (y + ROW_H, line + 1);
        }
        if y > 0 {
            y += PAD / 2;
        }
        if facts.query.is_empty() && !facts.frequent.is_empty() {
            let frequent = &facts.frequent[..facts.frequent.len().min(columns as usize)];
            sheet.put_slots(frequent, left, top + y, columns, line);
            (y, line) = (y + SLOT.1, line + 1);
            sheet.rule = Some(Rectangle::new(
                (left + 8, top + y + RULE_GAP / 2).into(),
                (width - 16, 1).into(),
            ));
            y += RULE_GAP;
        }
        let rows = |n: usize| (n as i32 + columns - 1) / columns;
        if facts.query.is_empty() && !facts.groups.is_empty() {
            for group in &facts.groups {
                let line_y = top + y + GROUP_TITLE / 2;
                y += GROUP_TITLE;
                sheet.put_slots(&group.apps, left, top + y, columns, line);
                let rows = rows(group.apps.len());
                (y, line) = (y + rows * SLOT.1 + GROUP_END, line + rows as usize);
                // A little wider than the slots, whose names reach their edges.
                let rect = Rectangle::new(
                    (left - GROUP_OUT, line_y).into(),
                    (width + 2 * GROUP_OUT, top + y - line_y).into(),
                );
                sheet.boxes.push(GroupBox {
                    name: group.name.clone(),
                    rect,
                    name_x: rect.loc.x + GROUP_RADIUS + GROUP_NAME_GAP,
                });
                y += GROUP_GAP;
            }
        } else {
            sheet.put_slots(&shown, left, top + y, columns, line);
            let rows = rows(shown.len());
            (y, line) = (y + rows * SLOT.1, line + rows as usize);
        }
        let mut heading = None;
        for (i, f) in found(false) {
            let head = f.kind.heading();
            if head.is_some() && head != heading {
                sheet.heads.push((
                    head.clone().unwrap_or_default(),
                    Point::from((left + 16, top + y + 10)),
                ));
                y += HEAD_H;
                heading = head;
            }
            sheet.picks.push((Pick::Line(sheet.lines.len()), line));
            sheet.lines.push(Line {
                rect: row(y),
                found: i,
            });
            (y, line) = (y + ROW_H, line + 1);
        }
        sheet.height = y;
        sheet.min = (area.size.h - y).min(0) as f64;
        sheet
    }

    fn key(
        &self,
        cx: &Cx,
        frame: &Frame,
        facts: &HomeFacts,
        icons: &crate::icons::Icons,
        scale: f64,
    ) -> BakeKey {
        let view = frame.view;
        BakeKey {
            layers: LayerKey {
                view,
                insets: cx.insets,
                scale: scale.to_bits(),
                clock: if frame.panel {
                    String::new()
                } else {
                    crate::time::clock()
                },
                date: if frame.panel {
                    String::new()
                } else {
                    crate::time::date()
                },
                query: facts.query.clone(),
                field: facts.field,
                apps: self.apps.as_ref().map_or(0, Vec::len),
                listed: self.listed,
                hidden: self.hidden_changes,
                found: facts.found.clone(),
                frequent: facts.frequent.clone(),
                groups: facts.groups.clone(),
                categorize: facts.categorize,
                icons: icons.generation,
                text: cx.settings.number("appearance.text_scale").to_bits(),
                look: crate::look::generation(),
                shadow: cx.settings.number("home.label_shadow").to_bits(),
            },
            offset: self.scroll.value(cx.frame).round() as i32,
            bottom: frame.bottom(facts.keys),
        }
    }

    /// Home is drawn once into a texture, again only when what it shows changes; each slot is
    /// that texture moved and faded, however many there are and however they move. Home's layers
    /// are drawn once (`Bands`): a slot shown fully is the layers, so that scrolling only moves
    /// the grid's, and the texture a fading slot shows is put together from them.
    /// `slots`: where it is drawn and how much of it shows over what an empty cell shows instead.
    /// `dim`: how much the background is dimmed behind it where it shows fully.
    pub fn render<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        baked: &mut HomeBaked,
        facts: &HomeFacts,
        slots: Vec<(HomeSlot, f64)>,
        dim: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        if slots.is_empty() {
            return Vec::new();
        }
        let (screen, frame) = (
            cx.viewport,
            frame(cx.viewport, cx.insets, cx.band, facts.panel),
        );
        let view = frame.view;
        let scale = draw.scale;
        let key = self.key(cx, &frame, facts, draw.icons, scale);
        let start = Instant::now();
        let context = draw.renderer.context_id();
        let sheet = self.sheet(&frame, facts, 0.0);
        let area = sheet.area;
        // As tall as every app shown, so that a search does not make a new texture at each key.
        let all = match facts.query.is_empty() {
            true => sheet.height,
            false => {
                self.sheet(
                    &frame,
                    &HomeFacts {
                        query: String::new(),
                        found: Vec::new(),
                        ..facts.clone()
                    },
                    0.0,
                )
                .height
            }
        };
        let icons = !facts.found.is_empty()
            || self
                .apps
                .as_deref()
                .unwrap_or_default()
                .iter()
                .any(|a| a.icon.is_some());
        let bands = Bands::new(area.loc.y - view.loc.y, all.max(sheet.height), icons);
        let layered = bands.height as f64 * scale <= MAX_BANDS;
        let opaque = |slot: &HomeSlot| layered && slot.alpha >= 1.0;
        let mut baked_now = false;

        if layered
            && !(R::kept(&mut baked.bands)
                .as_ref()
                .is_some_and(|b| b.shows(&key.layers, &context))
                && baked.layout == Some(bands))
        {
            draw.paint.hold_begin(crate::text::Hold::Home);
            // Each layer at its band, laid out once.
            let mut at = [Point::from((-view.loc.x, 0)); 4];
            for (layer, y) in bands.layers() {
                let from = if layer == 0 || layer == 2 {
                    area.loc.y
                } else {
                    view.loc.y
                };
                at[layer] = Point::from((-view.loc.x, y - from));
            }
            let mut layers = self.content(cx, draw, &frame, facts, at, 0.0, false);
            let mut content = Vec::new();
            for (layer, _) in bands.layers() {
                content.append(&mut layers[layer]);
            }
            if !facts.query.is_empty() {
                // Every app's name and mark stay ready for when the search is cleared.
                let all = HomeFacts {
                    query: String::new(),
                    ..facts.clone()
                };
                self.content(cx, draw, &frame, &all, [Point::from((0, 0)); 4], 0.0, false);
            }
            draw.paint.hold_end();
            let size = Size::<i32, Logical>::from((view.size.w, bands.height))
                .to_f64()
                .to_physical(scale)
                .to_i32_round();
            baked_now |= bake_into(
                &mut *draw.renderer,
                R::kept(&mut baked.bands),
                key.layers.clone(),
                size,
                scale,
                &content,
            );
            baked.layout = Some(bands);
        }

        // The grid's part in sight at this offset, as the whole picture leaves out what is
        // wholly outside the grid's area.
        let showing = sheet.showing(key.offset);
        // The layers with the display's corner at `origin`, as the `n`th place they are drawn.
        let layers_at = |layers: &mut Baked<R::TextureId, LayerKey>,
                         n: usize,
                         origin: Point<i32, Logical>,
                         alpha: f64|
         -> Vec<ShellElement<R>> {
            let mut elements = Vec::new();
            for (layer, y) in bands.layers() {
                let n = 4 * n + layer;
                if layer == 0 || layer == 2 {
                    let Some((first, last)) = showing else {
                        continue;
                    };
                    // In a panel nothing may reach past its end; on the screen rows go under the dock.
                    let last = if frame.panel {
                        last.min(area.size.h - key.offset)
                    } else {
                        last
                    };
                    let first = if frame.panel {
                        first.max(-key.offset)
                    } else {
                        first
                    }
                    .max(0);
                    if last <= first {
                        continue;
                    }
                    let part = Rectangle::new(
                        (0, y + first).into(),
                        (view.size.w, last.min(bands.grid) - first).into(),
                    );
                    let at =
                        origin + Point::from((0, area.loc.y - view.loc.y + key.offset + first));
                    elements.push(layers.element_part(n, part, at, scale, alpha));
                } else {
                    let part = Rectangle::new((0, y).into(), (view.size.w, bands.top).into());
                    elements.push(layers.element_part(n, part, origin, scale, alpha));
                }
            }
            elements
        };

        if slots.iter().any(|(s, _)| !opaque(s)) {
            if !R::kept(&mut baked.whole)
                .as_ref()
                .is_some_and(|b| b.shows(&key, &context))
            {
                let content = match R::kept(&mut baked.bands).as_mut().filter(|_| layered) {
                    Some(layers) => layers_at(layers, 0, Point::from((0, 0)), 1.0),
                    None => {
                        draw.paint.hold_begin(crate::text::Hold::Home);
                        let content = self.content(
                            cx,
                            draw,
                            &frame,
                            facts,
                            [Point::from((-view.loc.x, -view.loc.y)); 4],
                            key.offset as f64,
                            true,
                        );
                        draw.paint.hold_end();
                        content.into_iter().flatten().collect()
                    }
                };
                let size = view.size.to_f64().to_physical(scale).to_i32_round();
                baked_now |= bake_into(
                    &mut *draw.renderer,
                    R::kept(&mut baked.whole),
                    key.clone(),
                    size,
                    scale,
                    &content,
                );
            }
        }
        if baked_now {
            self.bakes += 1;
        }

        // The picked slot's plate goes behind the picture, never drawn into it.
        let plate = facts
            .chosen
            .and_then(|at| sheet.plate(at))
            .map(|p| Rectangle::new(p.loc + Point::from((0, key.offset)), p.size))
            .filter(|p| area.contains_rect(*p));
        let mut elements = Vec::new();
        for (i, (slot, share)) in slots.iter().enumerate() {
            let lift =
                ((1.0 - slot.alpha) * RISE + (1.0 - share) * screen.size.h as f64).round() as i32;
            let origin = view.loc + Point::from((slot.dx, slot.dy + lift));
            if opaque(slot) {
                if let Some(layers) = R::kept(&mut baked.bands).as_mut() {
                    elements.extend(layers_at(layers, i + 1, origin, 1.0));
                }
            } else if let Some(whole) = R::kept(&mut baked.whole).as_mut() {
                elements.push(whole.element(i, origin, view.size, scale, slot.alpha));
            }
            if let Some(plate) = plate.filter(|_| slot.active) {
                let at = plate.loc - view.loc + origin;
                elements.extend(
                    draw.paint
                        .rounded(
                            plate.size,
                            crate::parts::radius(14),
                            role(Role::HomeSelection),
                            scale,
                        )
                        .shell(&mut *draw.renderer, at, scale, 0.6 * slot.alpha as f32),
                );
            }
            if frame.panel {
                let card = Rectangle::new(origin, view.size);
                let [r, g, b, _] = pal().osd_bg;
                elements.extend(crate::parts::card(
                    draw.paint,
                    &mut *draw.renderer,
                    card,
                    crate::parts::radius(PANEL_RADIUS),
                    [r, g, b, 255],
                    scale,
                    (slot.alpha * share) as f32,
                ));
            }
        }
        // Behind the picture, the background dimmed as much as home shows, where it shows; around
        // a panel, the windows.
        let dim = if frame.panel { dim.max(PANEL_DIM) } else { dim };
        if dim > 0.0 {
            let color = role(Role::HomeScrim).map(|c| c as f32 / 255.0);
            baked
                .scrims
                .resize_with(slots.len(), SolidColorBuffer::default);
            for ((slot, share), buffer) in slots.iter().zip(&mut baked.scrims) {
                buffer.update(screen.size, color);
                let at = (screen.loc + Point::from((slot.dx, slot.dy)))
                    .to_physical_precise_round(Scale::from(scale));
                elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(
                    buffer,
                    at,
                    scale,
                    (dim * slot.alpha * share) as f32,
                    Kind::Unspecified,
                )));
            }
        }
        tracing::debug!(
            slots = slots.len(),
            baked = baked_now,
            us = start.elapsed().as_micros() as u64,
            "home frame"
        );
        elements
    }

    /// Everything home shows, fully opaque, as layers front to back: the grid's icons, the text
    /// above the grid, the rest of the grid, the search field; each layer moved by its `at`.
    /// `cull`: without the rows wholly outside the grid's area.
    #[allow(clippy::too_many_arguments)]
    fn content<R>(
        &mut self,
        cx: &Cx,
        draw: &mut Draw<R>,
        frame: &Frame,
        facts: &HomeFacts,
        at: [Point<i32, Logical>; 4],
        offset: f64,
        cull: bool,
    ) -> [Vec<ShellElement<R>>; 4]
    where
        R: crate::bake::Bake,
    {
        let alpha = 1.0;
        let view = frame.view;
        let sheet = self.sheet(frame, facts, offset);
        let (slots, area) = (&sheet.slots, sheet.area);
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, paint, icons, scale) = (&mut **renderer, &mut **paint, &mut **icons, *scale);
        let [at_icons, at_above, at_grid, at_search] = at;
        let mut elements = Vec::new();

        let mut texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>)> = Vec::new();
        let mut grid_texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>)> = Vec::new();
        let mut initials: Vec<(String, f32, [u8; 4], Point<i32, Logical>)> = Vec::new();
        let halo = role(Role::HomeLabelShadow)
            .map(|c| (c as f64 * cx.settings.number("home.label_shadow")).round() as u8);
        let center_x = view.loc.x + view.size.w / 2 + at_above.x;
        let widget_top = view.loc.y + frame.top + PAD + at_above.y;
        let mut numerals = Vec::new();
        // A panel has no room for the clock.
        if !frame.panel {
            if crate::parts::figured() {
                let clock = crate::time::clock();
                let pitch = (widget(facts.text).date - CLOCK_GAP) as f64 / 7.0;
                let size = crate::parts::numeral_size(&clock, pitch);
                numerals.extend(crate::parts::numeral(
                    paint,
                    renderer,
                    &clock,
                    pitch,
                    pal().lit,
                    Point::from((center_x - size.w / 2, widget_top)),
                    scale,
                    alpha,
                ));
            } else {
                texts.push((
                    crate::time::clock(),
                    FONT_CLOCK,
                    pal().white,
                    (center_x, widget_top).into(),
                ));
            }
            texts.push((
                crate::time::date(),
                FONT_DATE,
                pal().dim,
                (center_x, widget_top + widget(facts.text).date).into(),
            ));
        }
        let query = facts.query.clone();
        let mut search = Vec::new();
        {
            let field = search_box(frame, facts.text);
            let line = (FONT_BODY as f64 * facts.text * 1.25).round() as i32;
            // The field's text is with the text above the grid, its plate and mark with the field.
            let (text_y, field) = (
                field.loc.y + at_above.y,
                Rectangle::new(field.loc + at_search, field.size),
            );
            let selected = facts.field == Some(true);
            let (text, color) = match (facts.field, query.is_empty()) {
                (Some(_), false) if selected => (query.clone(), pal().white),
                (Some(_), false) => (format!("{query}|"), pal().white),
                (Some(_), true) => ("|".to_owned(), pal().white),
                (None, _) => (tr!("home-search"), pal().dim),
            };
            let top = text_y + (field.size.h - line) / 2;
            if selected {
                let w = paint.width(&text, FONT_BODY) + 8;
                let mark_top = field.loc.y + (field.size.h - line) / 2;
                let mark = Rectangle::new(
                    (
                        view.loc.x + view.size.w / 2 + at_search.x - w / 2,
                        mark_top - 2,
                    )
                        .into(),
                    (w, line + 4).into(),
                );
                search.extend(
                    paint
                        .rounded(mark.size, 4, role(Role::HomeSelection), scale)
                        .shell(renderer, mark.loc, scale, alpha),
                );
            }
            texts.push((text, FONT_BODY, color, Point::from((center_x, top))));
            if crate::parts::outlined() {
                let e = crate::parts::edge();
                let line = Rectangle::new(
                    (field.loc.x, field.loc.y + field.size.h - e).into(),
                    (field.size.w, e).into(),
                );
                search.extend(
                    paint
                        .rounded(line.size, 0, pal().edge, scale)
                        .shell(renderer, line.loc, scale, alpha),
                );
            } else {
                search.extend(
                    paint
                        .rounded(
                            field.size,
                            crate::parts::radius(field.size.h / 2),
                            pal().field_bg,
                            scale,
                        )
                        .shell(renderer, field.loc, scale, alpha),
                );
            }
            if let Some(on) = facts.categorize {
                // In front of the field: first.
                let button = categories_button(frame, facts.text);
                let button = Rectangle::new(button.loc + at_search, button.size);
                let mut front = Vec::new();
                let side = 20;
                if let Some(icon) = icons
                    .named("view-list-symbolic", (side as f64 * scale).round() as u32)
                    .ready()
                {
                    let at = button.loc
                        + Point::from(((button.size.w - side) / 2, (button.size.h - side) / 2));
                    front.extend(icon.shell(
                        renderer,
                        Rectangle::new(at, (side, side).into()),
                        scale,
                        if on { 1.0 } else { 0.5 },
                    ));
                }
                if on {
                    front.extend(
                        paint
                            .rounded(
                                button.size,
                                crate::parts::radius(button.size.h / 2),
                                role(Role::HomeSelection),
                                scale,
                            )
                            .shell(renderer, button.loc, scale, alpha),
                    );
                }
                front.append(&mut search);
                search = front;
            }
        }
        if sheet.picks.is_empty() && !query.is_empty() {
            texts.push((
                tr!("home-no-apps"),
                FONT_LABEL + 2.0,
                pal().dim,
                (center_x, area.loc.y + at_above.y + 24).into(),
            ));
        }

        let px = (ICON as f64 * scale).round() as u32;
        let mut tiles = Vec::new();
        for slot in slots {
            let place = slot.icon;
            if cull && (place.loc.y + ICON < area.loc.y || place.loc.y > area.loc.y + area.size.h) {
                continue;
            }
            let icon = Rectangle::new(place.loc + at_icons, place.size);
            let tile = Rectangle::new(place.loc + at_grid, place.size);
            let Some(app) = self.apps.as_ref().and_then(|a| a.get(slot.app)) else {
                continue;
            };
            let name = &app.name;
            let lookup = match app.icon.as_deref() {
                Some(n) => icons.named(n, px),
                None => crate::icons::Lookup::Missing,
            };
            if let crate::icons::Lookup::Ready(i) = lookup {
                elements.extend(i.shell(renderer, icon, scale, alpha));
            } else if let crate::icons::Lookup::Missing = lookup {
                // Set with home's other text, by its top centre.
                initials.push((
                    crate::draw::initial_of(name),
                    TILE_FONT,
                    crate::theme::WHITE,
                    tile.loc + Point::from((ICON / 2, (ICON - TILE_FONT as i32 * 5 / 4) / 2)),
                ));
                tiles.push((tile, crate::draw::app_tile_color(Some(name))));
            }
            let label = self
                .fitted
                .entry(slot.app)
                .or_insert_with(|| paint.fit(name, FONT_LABEL, SLOT.0 - 8))
                .clone();
            grid_texts.push((label, FONT_LABEL, pal().white, slot.label + at_grid));
        }

        // Rows and titles, by their left or right end and their middle.
        let mut aligned: Vec<(String, f32, [u8; 4], Point<i32, Logical>, bool)> = Vec::new();
        let row_px = (ROW_ICON as f64 * scale).round() as u32;
        for line in &sheet.lines {
            if cull && !line.rect.overlaps(area) {
                continue;
            }
            let rect = Rectangle::new(line.rect.loc + at_grid, line.rect.size);
            let Some(found) = facts.found.get(line.found) else {
                continue;
            };
            let middle = rect.loc.y + rect.size.h / 2;
            let icon = Rectangle::<i32, Logical>::new(
                (rect.loc.x + 8, middle - ROW_ICON / 2).into(),
                (ROW_ICON, ROW_ICON).into(),
            );
            let lookup = found
                .icon
                .as_deref()
                .map_or(crate::icons::Lookup::Missing, |n| icons.named(n, row_px));
            if let crate::icons::Lookup::Ready(i) = lookup {
                elements.extend(i.shell(
                    renderer,
                    Rectangle::new(icon.loc - at_grid + at_icons, icon.size),
                    scale,
                    alpha,
                ));
            } else if let crate::icons::Lookup::Missing = lookup {
                initials.push((
                    crate::draw::initial_of(&found.title),
                    FONT_BODY,
                    crate::theme::WHITE,
                    icon.loc
                        + Point::from((ROW_ICON / 2, (ROW_ICON - FONT_BODY as i32 * 5 / 4) / 2)),
                ));
                tiles.push((icon, crate::draw::app_tile_color(Some(&found.title))));
            }
            let note_w = paint.width(&found.note, FONT_LABEL).min(rect.size.w / 3);
            let note = paint.fit(&found.note, FONT_LABEL, note_w + 1);
            let title_x = icon.loc.x + ROW_ICON + 12;
            let title = paint.fit(
                &found.title,
                FONT_BODY,
                rect.loc.x + rect.size.w - 12 - note_w - 16 - title_x,
            );
            aligned.push((
                title,
                FONT_BODY,
                pal().white,
                Point::from((title_x, middle)),
                false,
            ));
            aligned.push((
                note,
                FONT_LABEL,
                pal().dim,
                Point::from((rect.loc.x + rect.size.w - 12, middle)),
                true,
            ));
        }
        for (head, loc) in &sheet.heads {
            let loc = *loc + at_grid;
            aligned.push((
                head.clone(),
                FONT_LABEL,
                pal().dim,
                Point::from((loc.x, loc.y + HEAD_H / 2 - 4)),
                false,
            ));
        }
        let mut rule = Vec::new();
        for b in &sheet.boxes {
            let rect = Rectangle::new(b.rect.loc + at_grid, b.rect.size);
            if cull && !rect.overlaps(Rectangle::new(area.loc + at_grid, area.size)) {
                continue;
            }
            let name = paint.fit(
                &b.name,
                FONT_BODY,
                rect.size.w - 2 * (GROUP_RADIUS + 2 * GROUP_NAME_GAP),
            );
            let w = paint.width(&name, FONT_BODY);
            let x = b.name_x + at_grid.x;
            aligned.push((
                name,
                FONT_BODY,
                pal().white,
                Point::from((x, rect.loc.y)),
                false,
            ));
            rule.extend(group_box(
                paint,
                renderer,
                rect,
                (x - GROUP_NAME_GAP, x + w + GROUP_NAME_GAP),
                pal().edge,
                scale,
            ));
        }
        if let Some(mut line) = sheet.rule {
            line.loc += at_grid;
            rule.extend(
                paint
                    .rounded(line.size, 0, pal().edge, scale)
                    .shell(renderer, line.loc, scale, alpha),
            );
        }

        let tile_elements: Vec<_> = tiles
            .into_iter()
            .filter_map(|(rect, color)| {
                paint
                    .rounded(rect.size, rect.size.w / 4, color, scale)
                    .element(renderer, rect.loc, scale, alpha)
            })
            .map(ShellElement::Memory)
            .collect();
        let mut set = |texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>)>,
                       halo: [u8; 4]|
         -> Vec<ShellElement<R>> {
            let mut out = Vec::new();
            for (text, font, color, top_center) in texts {
                let label = paint.haloed(&text, font, color, scale, crate::text::LINE, halo);
                let loc = top_center - Point::from((label.size.w / 2, 0));
                out.extend(label.shell(renderer, loc, scale, alpha));
            }
            out
        };
        let mut above = set(texts, halo);
        above.extend(numerals);
        let mut grid = set(initials, [0; 4]);
        grid.extend(set(grid_texts, halo));
        for (text, font, color, at, right) in aligned {
            let label = paint.haloed(&text, font, color, scale, crate::text::LINE, halo);
            let x = if right { at.x - label.size.w } else { at.x };
            grid.extend(label.shell(
                renderer,
                Point::from((x, at.y - label.size.h / 2)),
                scale,
                alpha,
            ));
        }
        grid.extend(tile_elements);
        grid.extend(rule);
        [elements, above, grid, search]
    }
}

/// A box's rounded outline, its top line left out between `gap`'s two x.
fn group_box<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    rect: Rectangle<i32, Logical>,
    gap: (i32, i32),
    color: [u8; 4],
    scale: f64,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    use crate::text::Corner::*;
    let r = GROUP_RADIUS.min(rect.size.w / 2).min(rect.size.h / 2);
    let (x0, y0, x1, y1) = (
        rect.loc.x,
        rect.loc.y,
        rect.loc.x + rect.size.w,
        rect.loc.y + rect.size.h,
    );
    let mut out = Vec::new();
    for (corner, at) in [
        (TopLeft, (x0, y0)),
        (TopRight, (x1 - r, y0)),
        (BottomLeft, (x0, y1 - r)),
        (BottomRight, (x1 - r, y1 - r)),
    ] {
        out.extend(paint.ring_corner(corner, r, 1, color, scale).shell(
            renderer,
            at.into(),
            scale,
            1.0,
        ));
    }
    let mut line = |from: (i32, i32), size: (i32, i32)| {
        if size.0 > 0 && size.1 > 0 {
            out.extend(paint.rounded(size.into(), 0, color, scale).shell(
                renderer,
                from.into(),
                scale,
                1.0,
            ));
        }
    };
    line((x0 + r, y0), (gap.0 - x0 - r, 1));
    line((gap.1, y0), (x1 - r - gap.1, 1));
    line((x0 + r, y1 - 1), (x1 - x0 - 2 * r, 1));
    line((x0, y0 + r), (1, y1 - y0 - 2 * r));
    line((x1 - 1, y0 + r), (1, y1 - y0 - 2 * r));
    out
}

/// Home's layers in one texture, top to bottom in their order front to back: the grid's icons
/// (when it has any), the text above the grid, the rest of the grid, the search field. The grid's
/// bands hold all its rows; the other two reach from the display's top past the grid's top, as
/// far as the line that says a search found nothing. A gap keeps one band from bleeding into the
/// next where the scale is not whole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bands {
    top: i32,
    grid: i32,
    icons: bool,
    height: i32,
}

const GAP: i32 = 2;
/// The most texture height (px) the layers take; a longer grid is drawn whole at every offset.
const MAX_BANDS: f64 = 8192.0;

impl Bands {
    /// `grid`: how tall the grid's content is.
    fn new(grid_top: i32, grid: i32, icons: bool) -> Self {
        let top = grid_top + 64;
        let height = if icons { grid + GAP } else { 0 } + 2 * (top + GAP) + grid;
        Self {
            top,
            grid,
            icons,
            height,
        }
    }

    /// The layers there are, with where each band starts.
    fn layers(self) -> Vec<(usize, i32)> {
        let mut y = 0;
        let mut out = Vec::new();
        for (layer, h) in [(0, self.grid), (1, self.top), (2, self.grid), (3, self.top)] {
            if layer == 0 && !self.icons {
                continue;
            }
            out.push((layer, y));
            y += h + GAP;
        }
        out
    }
}

/// Home's pictures on one display.
#[derive(Default)]
pub struct HomeBaked {
    whole: Textures<BakeKey>,
    bands: Textures<LayerKey>,
    layout: Option<Bands>,
    /// The dimming behind each slot.
    scrims: Vec<SolidColorBuffer>,
}

impl Subline {
    /// What home shows that is not its own, now.
    pub fn home_facts(&mut self) -> HomeFacts {
        let query = self.home_query();
        let chosen = self.home.chosen(&query);
        let found = self.home_found(&query);
        let panel = self.home_panel();
        let frequent = match query.is_empty() && self.settings.flag("home.frequent") {
            true => {
                let n = self.viewport().map_or(0, |v| {
                    frame(v, self.insets(), self.band(), panel).columns() as usize
                });
                self.home.frequent(n)
            }
            false => Vec::new(),
        };
        let (field, keys, text) = (
            self.home_search().map(|f| f.selected),
            self.osk_rect().map(|(_, r)| r.loc.y),
            self.settings.number("appearance.text_scale"),
        );
        let categorize = self
            .home
            .has_categories()
            .then(|| self.settings.flag("home.categorize"));
        let groups = match categorize {
            Some(true) => self.home.groups(),
            _ => Vec::new(),
        };
        HomeFacts {
            query,
            field,
            keys,
            text,
            chosen,
            found,
            frequent,
            groups,
            categorize,
            panel,
        }
    }

    pub fn home_panel(&self) -> Option<(f64, f64)> {
        panel(&self.settings, self.layout())
    }

    /// Where home lays itself out on the display at hand.
    fn home_frame(&self, facts: &HomeFacts) -> Option<Frame> {
        Some(frame(
            self.viewport()?,
            self.insets(),
            self.band(),
            facts.panel,
        ))
    }

    /// Home's scrolling part on the display at hand, with what it was laid out from.
    fn home_sheet(&mut self, offset: f64) -> Option<(Sheet, HomeFacts)> {
        let facts = self.home_facts();
        let frame = self.home_frame(&facts)?;
        Some((self.home.sheet(&frame, &facts, offset), facts))
    }

    pub fn home_at_top(&self) -> bool {
        self.home.at_top()
    }

    /// The icons home shows wholly on the display at hand, from its corner: where a tap opens
    /// each app.
    pub fn home_targets(&mut self) -> Vec<subline_ipc::HomeApp> {
        if self.desk().shell.view != View::Home || self.empty_state().is_some_and(|e| e != "home") {
            return Vec::new();
        }
        let Some(view) = self.viewport() else {
            return Vec::new();
        };
        let Some((sheet, facts)) = self.home_sheet(self.home_offset(self.frame)) else {
            return Vec::new();
        };
        let apps = self.home.apps.as_deref().unwrap_or_default();
        let columns = frame(view, self.insets(), self.band(), facts.panel).columns() as usize;
        let frequent = if facts.query.is_empty() {
            facts.frequent.len().min(columns)
        } else {
            0
        };
        sheet
            .picks
            .iter()
            .enumerate()
            .filter_map(|(at, (pick, _))| match pick {
                Pick::Slot(i) => Some((at, *i, &sheet.slots[*i])),
                Pick::Line(_) => None,
            })
            .filter(|(.., c)| sheet.area.contains_rect(c.icon))
            .filter_map(|(at, i, c)| {
                let app = apps.get(c.app)?;
                let r = c.icon.loc - view.loc;
                Some(subline_ipc::HomeApp {
                    id: app.id.clone(),
                    name: app.name.clone(),
                    rect: [r.x, r.y, c.icon.size.w, c.icon.size.h],
                    chosen: facts.chosen == Some(at),
                    frequent: i < frequent,
                })
            })
            .collect()
    }

    /// The rows found that show wholly on the display at hand, from its corner.
    pub fn home_found_targets(&mut self) -> Vec<subline_ipc::HomeRow> {
        if self.desk().shell.view != View::Home {
            return Vec::new();
        }
        let Some(view) = self.viewport() else {
            return Vec::new();
        };
        let Some((sheet, facts)) = self.home_sheet(self.home_offset(self.frame)) else {
            return Vec::new();
        };
        sheet
            .picks
            .iter()
            .enumerate()
            .filter_map(|(at, (pick, _))| match pick {
                Pick::Line(i) => Some((at, &sheet.lines[*i])),
                Pick::Slot(_) => None,
            })
            .filter(|(_, l)| sheet.area.contains_rect(l.rect))
            .filter_map(|(at, l)| {
                let found = facts.found.get(l.found)?;
                let r = l.rect.loc - view.loc;
                Some(subline_ipc::HomeRow {
                    title: found.title.clone(),
                    note: found.note.clone(),
                    rect: [r.x, r.y, l.rect.size.w, l.rect.size.h],
                    chosen: facts.chosen == Some(at),
                })
            })
            .collect()
    }

    /// The shell's field while it is home's search, not another's (a Wi-Fi password).
    fn home_search(&self) -> Option<&crate::field::Field> {
        self.field
            .as_ref()
            .filter(|f| f.purpose == crate::field::Purpose::Search)
    }

    fn home_query(&self) -> String {
        match (self.home_search(), self.modal().is_none()) {
            (Some(field), true) => format!("{}{}", field.text, field.preedit),
            _ => String::new(),
        }
    }

    pub fn home_search_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        let text = self.settings.number("appearance.text_scale");
        let facts = self.home_facts();
        let Some(frame) = self.home_frame(&facts) else {
            return false;
        };
        if self.home.has_categories() && categories_button(&frame, text).to_f64().contains(pos) {
            self.home_categorize(!self.settings.flag("home.categorize"));
            return true;
        }
        if search_box(&frame, text).to_f64().contains(pos) {
            self.home_search_start();
            self.osk_wake();
            return true;
        }
        if self.home_search().is_some() {
            self.home_search_end();
            return true;
        }
        false
    }

    /// Home's grid under its categories or not, here and in the file.
    pub fn home_categorize(&mut self, on: bool) {
        tracing::info!(on, "home: categories");
        self.home.scroll.slide.target = 0.0;
        self.home.chosen = None;
        self.settings_set(&[("home.categorize", subline_config::Value::Bool(on))]);
        self.request_redraw();
    }

    /// The button that turns the categories on and off, from the display's corner, while home
    /// shows it.
    pub fn home_buttons(&mut self) -> Vec<subline_ipc::ControlHit> {
        if self.desk().shell.view != View::Home || !self.home.has_categories() {
            return Vec::new();
        }
        let Some(view) = self.viewport() else {
            return Vec::new();
        };
        let facts = self.home_facts();
        let Some(frame) = self.home_frame(&facts) else {
            return Vec::new();
        };
        let r = categories_button(&frame, self.settings.number("appearance.text_scale"));
        vec![subline_ipc::ControlHit {
            name: "categories".into(),
            rect: [
                r.loc.x - view.loc.x,
                r.loc.y - view.loc.y,
                r.size.w,
                r.size.h,
            ],
        }]
    }

    fn home_search_start(&mut self) {
        if self.home_search().is_none() {
            self.field = Some(crate::field::Field::new(crate::field::Purpose::Search));
            self.home.scroll.slide.target = 0.0;
        }
    }

    /// A physical key that types something starts the search, the on-screen keyboard left down.
    /// A window over home has the keys (a drawer's, a picture in picture): what is typed is its,
    /// not home's search.
    fn keys_over_home(&self) -> bool {
        self.drawers.keys.is_some() || self.pip.keys.is_some()
    }

    pub fn home_type_to_search(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) -> bool {
        if self.modal().is_some()
            || self.field.is_some()
            || self.desk().shell.view != View::Home
            || self.keys_over_home()
            || mods.ctrl
            || mods.alt
            || mods.logo
        {
            return false;
        }
        // Any key that types: a sum starts with a digit or a bracket, a command with ">".
        let letter =
            subline_osk_layout::us_char(evdev, false).is_some_and(|c| c.is_ascii_alphabetic());
        if !(letter
            || sym
                .key_char()
                .is_some_and(|c| !c.is_control() && !c.is_whitespace()))
        {
            return false;
        }
        if self.empty_shown() {
            self.empty_raise(true, 0.0);
        }
        self.home_search_start();
        self.osk_put_away();
        true
    }

    /// Esc on home: the search first, then home itself.
    pub fn home_escape(&mut self) -> bool {
        if self.modal().is_some() || self.desk().shell.view != View::Home || self.keys_over_home() {
            return false;
        }
        if self.home_menu_close() {
            return true;
        }
        if self.home_search().is_some() {
            self.home_search_end();
            return true;
        }
        if self.empty_applies() {
            if self.empty_shown() {
                return false;
            }
            self.empty_raise(false, 0.0);
            return true;
        }
        self.shell_action(subline_ipc::Action::Home);
        true
    }

    /// The keyboard leaves this display, as focus leaves Spotlight: the search ends and home
    /// called over windows goes. An empty cell's home is the cell: it stays, its cover back
    /// down.
    pub fn home_leave(&mut self) {
        if self.modal().is_some() || self.desk().shell.view != View::Home {
            return;
        }
        if !self.layout().active_is_empty() {
            self.set_view(View::Cell);
        } else if self.empty_content() == crate::empty::Content::Cover && !self.empty_shown() {
            self.empty_raise(false, 0.0);
        } else {
            self.home_search_end();
        }
    }

    pub fn home_search_end(&mut self) {
        if self.modal().is_some() || self.home_search().is_none() {
            return;
        }
        self.compose_flush();
        self.field = None;
        self.home.scroll.slide.target = 0.0;
        self.osk_wake();
    }

    /// Enter in the search: what is picked, or else the first.
    pub fn home_submit(&mut self) {
        let query = self.home_query();
        self.home_open_pick(self.home.chosen(&query).unwrap_or(0));
    }

    /// Does what pick `at` stands for: opens its app (and the search ends), or its row's thing.
    fn home_open_pick(&mut self, at: usize) {
        let offset = self.home_offset(self.frame);
        let Some((sheet, facts)) = self.home_sheet(offset) else {
            return;
        };
        match sheet.picks.get(at).map(|p| p.0) {
            Some(Pick::Slot(i)) => {
                let slot = &sheet.slots[i];
                self.app_launch(slot.app, Some(slot.icon));
                self.home_search_end();
            }
            Some(Pick::Line(i)) => {
                if let Some(found) = facts.found.get(sheet.lines[i].found) {
                    self.home_found_open(found, &facts.query);
                }
            }
            None => {}
        }
    }

    /// The arrow keys pick a slot or a row, line by line and one by one, and the grid scrolls to
    /// it; Enter opens it. In the search, or on home with no field.
    pub fn home_key(&mut self, sym: Keysym, mods: &ModifiersState) -> bool {
        if self.modal().is_some()
            || self.desk().shell.view != View::Home
            || self.empty_shown()
            || self.keys_over_home()
            || mods.ctrl
            || mods.alt
            || mods.logo
        {
            return false;
        }
        if self.field.is_some() && self.home_search().is_none() {
            return false;
        }
        let query = self.home_query();
        let chosen = self.home.chosen(&query);
        if matches!(sym, Keysym::Return | Keysym::KP_Enter) {
            if self.field.is_some() {
                return false;
            }
            let Some(at) = chosen else { return false };
            self.home_open_pick(at);
            self.home.chosen = None;
            return true;
        }
        if !matches!(
            sym,
            Keysym::Up | Keysym::Down | Keysym::Left | Keysym::Right
        ) {
            return false;
        }
        let Some((sheet, _)) = self.home_sheet(0.0) else {
            return false;
        };
        let count = sheet.picks.len();
        let Some(at) = chosen.filter(|_| count > 0) else {
            if count > 0 {
                self.home.chosen = Some((query, 0));
                self.home_show_pick(0);
                self.request_redraw();
            }
            return true;
        };
        let to = match sym {
            Keysym::Left => at.saturating_sub(1),
            Keysym::Right => (at + 1).min(count - 1),
            Keysym::Up => sheet.step(at, false),
            _ => sheet.step(at, true),
        };
        self.home.chosen = Some((query, to));
        self.home_show_pick(to);
        self.request_redraw();
        true
    }

    /// Scrolls the grid as little as brings pick `at` wholly into its area.
    fn home_show_pick(&mut self, at: usize) {
        let Some((sheet, _)) = self.home_sheet(0.0) else {
            return;
        };
        let Some(rect) = sheet.rect(at) else { return };
        let now = Instant::now();
        let (top, h) = (
            (rect.loc.y - sheet.area.loc.y) as f64,
            sheet.area.size.h as f64,
        );
        let (lo, hi) = (-top, h - top - rect.size.h as f64);
        let target = self
            .home
            .scroll
            .slide
            .target
            .clamp(lo, hi.max(lo))
            .clamp(sheet.min, 0.0);
        if target != self.home.scroll.slide.target {
            self.home
                .scroll
                .slide
                .aim(target, now, self.recognizer.config.spring_omega);
        }
    }

    /// A wheel or two fingers on a touchpad over home: the grid scrolls by as much, within its ends,
    /// each turn on from where the last one goes. Taken while home shows, so nothing under it gets it.
    pub fn home_wheel(&mut self, delta: Point<f64, Logical>) -> bool {
        if self.modal().is_some() || self.desk().shell.view != View::Home || self.empty_shown() {
            return false;
        }
        if delta.y != 0.0
            && let Some((sheet, _)) = self.home_sheet(0.0)
        {
            let target = (self.home.scroll.slide.target - delta.y).clamp(sheet.min, 0.0);
            self.home_menu_close();
            self.home
                .scroll
                .slide
                .aim(target, Instant::now(), self.recognizer.config.spring_omega);
            self.request_redraw();
        }
        true
    }

    fn home_offset(&self, now: Instant) -> f64 {
        self.home.scroll.value(now)
    }

    /// The pick under `pos` on home.
    fn home_pick_at(&mut self, pos: Point<f64, Logical>) -> Option<usize> {
        let offset = self.home_offset(self.frame);
        self.home_sheet(offset)?.0.pick_at(pos)
    }

    /// The app under `pos` on home, and its icon.
    pub fn home_app_at(
        &mut self,
        pos: Point<f64, Logical>,
    ) -> Option<(usize, Rectangle<i32, Logical>)> {
        let offset = self.home_offset(self.frame);
        let (sheet, _) = self.home_sheet(offset)?;
        match sheet.picks.get(sheet.pick_at(pos)?)?.0 {
            Pick::Slot(i) => Some((sheet.slots[i].app, sheet.slots[i].icon)),
            Pick::Line(_) => None,
        }
    }

    /// A tap on home that was not on the shell's own buttons; false if it was on nothing.
    pub fn home_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.empty_tap(pos) {
            return true;
        }
        if let Some(at) = self.home_pick_at(pos) {
            self.home_open_pick(at);
            return true;
        }
        if self.home_search_tap(pos) {
            return true;
        }
        if self.empty_applies() {
            self.empty_raise(false, 0.0);
            return true;
        }
        false
    }

    /// The launch card grows from `from`, the app's icon where it was tapped.
    /// The id of the tile kept for its window, when one is.
    pub fn app_launch(
        &mut self,
        index: usize,
        from: Option<Rectangle<i32, Logical>>,
    ) -> Option<u64> {
        self.home.record(index);
        if self.settings.flag("launch.raise")
            && self.home.apps().get(index).is_some_and(|a| a.single)
            && let Some(window) = self.app_window(index)
        {
            self.go_to_window(&window);
            return None;
        }
        // Opened again while it loads: to the tile kept for its window, not a second launch.
        let single = self
            .home
            .apps()
            .get(index)
            .filter(|a| a.single)
            .map(|a| a.id.clone());
        if let Some(id) = single.and_then(|app| self.coming_of_app(&app)) {
            self.go_to_coming(id);
            return None;
        }
        let exec = self.home.apps().get(index).map(|a| a.exec.clone())?;
        self.app_run(index, &exec, from)
    }

    /// `exec`: the app's own command or one of its actions'.
    fn app_run(
        &mut self,
        index: usize,
        exec: &str,
        from: Option<Rectangle<i32, Logical>>,
    ) -> Option<u64> {
        let app = self.home.apps().get(index)?;
        let command = if app.terminal {
            let terminal = crate::terminal::find(self.settings.text("launch.terminal"))?;
            terminal.command(Some(exec))
        } else {
            exec.to_owned()
        };
        let card = from.map(|from| crate::launch::Card {
            app: app.id.clone(),
            icon: app.icon.clone(),
            name: app.name.clone(),
            from,
        });
        self.launch(&command, card)
    }

    /// Opens app `app`'s menu by its icon.
    pub fn home_menu_open(&mut self, app: usize, icon: Rectangle<i32, Logical>) {
        let Some(output) = self.current_output().cloned() else {
            return;
        };
        let query = self.home_query();
        self.home.menu = Some(HomeMenu {
            app,
            output,
            query,
            icon,
        });
        self.cue(crate::feedback::Cue::Tick);
        self.request_redraw();
    }

    /// App `app` is lifted off home: its menu closes. Where its icon was.
    pub fn home_lifted(&mut self, app: usize) -> Option<Rectangle<i32, Logical>> {
        let icon = self
            .home
            .menu
            .as_ref()
            .filter(|m| m.app == app)
            .map(|m| m.icon);
        self.home_menu_close();
        icon
    }

    /// Whether there was a menu to close.
    pub fn home_menu_close(&mut self) -> bool {
        let open = self.home.menu.take().is_some();
        if open {
            self.request_redraw();
        }
        open
    }

    pub fn home_menu_is_open(&self) -> bool {
        self.home.menu.is_some()
    }

    /// The open menu's title and choices: the app's actions, pinning, hiding.
    fn home_menu_choices(&mut self) -> Option<(String, Vec<(HomeChoice, String)>)> {
        let query = self.home_query();
        let index = self.home.menu.as_ref().filter(|m| m.query == query)?.app;
        let pinned = self.settings.dock_pinned.clone();
        let is_pinned = pinned.iter().any(|p| self.home.find(p) == Some(index));
        let app = self.home.app(index)?;
        let mut choices: Vec<_> = app
            .actions
            .iter()
            .enumerate()
            .map(|(i, (name, _))| (HomeChoice::Action(i), name.clone()))
            .collect();
        choices.push(if is_pinned {
            (HomeChoice::Unpin, tr!("home-unpin"))
        } else {
            (HomeChoice::Pin, tr!("dock-pin"))
        });
        choices.push((HomeChoice::Hide, tr!("home-hide")));
        Some((app.name.clone(), choices))
    }

    /// The open menu on a display showing `view`: under the app's slot, or over it when the
    /// grid ends too soon under it. Its panel, title and rows.
    #[allow(clippy::type_complexity)]
    fn home_menu_on(
        &mut self,
        view: Rectangle<i32, Logical>,
        band: i32,
    ) -> Option<(
        Rectangle<i32, Logical>,
        String,
        Vec<(Rectangle<i32, Logical>, HomeChoice, String)>,
    )> {
        let (title, choices) = self.home_menu_choices()?;
        let icon = self.home.menu.as_ref()?.icon;
        let slot = Rectangle::<i32, Logical>::new(
            icon.loc - Point::from(((SLOT.0 - ICON) / 2, 8)),
            SLOT.into(),
        );
        let x = (slot.loc.x + (slot.size.w - crate::draw::MENU_W) / 2).clamp(
            view.loc.x + PAD,
            view.loc.x + view.size.w - PAD - crate::draw::MENU_W,
        );
        let facts = self.home_facts();
        let end = frame(view, self.insets(), band, facts.panel).bottom(facts.keys);
        let (mut panel, mut rows) =
            crate::draw::menu_place(x, slot.loc.y + slot.size.h - 8, choices.len(), false);
        if panel.loc.y + panel.size.h > end {
            (panel, rows) = crate::draw::menu_place(x, slot.loc.y, choices.len(), true);
        }
        Some((
            panel,
            title,
            rows.into_iter()
                .zip(choices)
                .map(|(r, (c, t))| (r, c, t))
                .collect(),
        ))
    }

    /// `Some` on the open menu: the choice under `pos`, if any.
    pub fn home_menu_hit(&mut self, pos: Point<f64, Logical>) -> Option<Option<HomeChoice>> {
        let view = self.viewport()?;
        let (panel, _, rows) = self.home_menu_on(view, self.band())?;
        panel.to_f64().contains(pos).then(|| {
            rows.into_iter()
                .find(|(r, ..)| r.to_f64().contains(pos))
                .map(|(_, c, _)| c)
        })
    }

    pub fn home_menu_targets(&mut self) -> Vec<subline_ipc::ControlHit> {
        let Some(view) = self.viewport() else {
            return Vec::new();
        };
        let Some((_, _, rows)) = self.home_menu_on(view, self.band()) else {
            return Vec::new();
        };
        rows.into_iter()
            .map(|(r, _, name)| subline_ipc::ControlHit {
                name,
                rect: [
                    r.loc.x - view.loc.x,
                    r.loc.y - view.loc.y,
                    r.size.w,
                    r.size.h,
                ],
            })
            .collect()
    }

    pub fn home_menu_choose(&mut self, choice: HomeChoice) {
        let Some(menu) = self.home.menu.take() else {
            return;
        };
        self.request_redraw();
        let Some(app) = self.home.app(menu.app) else {
            return;
        };
        let (id, action) = (
            app.id.clone(),
            match choice {
                HomeChoice::Action(i) => app.actions.get(i).map(|(_, exec)| exec.clone()),
                _ => None,
            },
        );
        tracing::info!(app = id, ?choice, "home menu");
        match choice {
            HomeChoice::Action(_) => {
                let Some(exec) = action else { return };
                self.home.record(menu.app);
                self.app_run(menu.app, &exec, Some(menu.icon));
            }
            HomeChoice::Pin => {
                let mut pinned = self.settings.dock_pinned.clone();
                pinned.push(id);
                self.dock_pin(pinned);
            }
            HomeChoice::Unpin => {
                let mut pinned = self.settings.dock_pinned.clone();
                pinned.retain(|p| self.home.find(p) != Some(menu.app));
                self.dock_pin(pinned);
            }
            HomeChoice::Hide => {
                let mut hidden = self.settings.home_hidden.clone();
                hidden.push(id);
                if let Err(err) =
                    crate::settings::change(|text| subline_config::edit_home_hidden(text, &hidden))
                {
                    tracing::warn!(%err, "home: the hidden apps are not saved");
                }
                self.settings.home_hidden = hidden;
                self.home.set_hidden(&self.settings.home_hidden);
            }
        }
    }

    /// A right click on home: an app's menu, or away from it the menu closes.
    pub fn home_secondary(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.modal().is_some() || self.desk().shell.view != View::Home || self.empty_shown() {
            return false;
        }
        match self.home_app_at(pos) {
            Some((app, icon)) => {
                self.home_menu_open(app, icon);
                true
            }
            None => self.home_menu_close(),
        }
    }

    /// The app's most recently used window.
    fn app_window(&mut self, index: usize) -> Option<Window> {
        let all: Vec<Window> = self
            .grids
            .windows()
            .filter(|w| crate::state::parent_of(w).is_none())
            .cloned()
            .collect();
        crate::switcher::by_recent(self.switcher.recent(), &all)
            .into_iter()
            .find(|w| {
                crate::state::window_app_id(w).is_some_and(|id| self.home.find(&id) == Some(index))
            })
    }

    /// Home on display `here`.
    pub fn home_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: Bake,
    {
        let overview = self.overview_zoom();
        let open = match self
            .home
            .menu
            .as_ref()
            .filter(|m| m.output == here.output)
            .map(|m| (m.app, m.icon))
        {
            Some((app, icon)) => {
                self.home_menu_on(here.viewport, here.band)
                    .map(|(panel, title, rows)| {
                        let pressed = self
                            .home_menu_pressed()
                            .and_then(|c| rows.iter().position(|(_, r, _)| *r == c));
                        let below = panel.loc.y > icon.loc.y;
                        let from = Point::from((
                            icon.loc.x + icon.size.w / 2,
                            if below {
                                panel.loc.y
                            } else {
                                panel.loc.y + panel.size.h
                            },
                        ));
                        let rows = rows.into_iter().map(|(r, _, t)| (r, t)).collect();
                        (
                            (here.output.clone(), app),
                            crate::draw::Menu {
                                panel,
                                title,
                                rows,
                                marks: Vec::new(),
                                pressed,
                                from,
                            },
                        )
                    })
            }
            None => None,
        };
        let grow = self.settings.number("gesture.menu_grow");
        let menu = match open.is_some()
            || self
                .home
                .menu_fade
                .key()
                .is_some_and(|(o, _)| *o == here.output)
        {
            true => self
                .home
                .menu_fade
                .follow(open, here.frame, self.recognizer.config.spring_omega)
                .map(|(m, t)| (m.clone(), t)),
            false => None,
        };
        // The search runs again for home's facts: not for a display home is not on.
        let desk = &self.displays.list[here.display].desk;
        if menu.is_none()
            && slots_in(
                self.grids.get(here.grid),
                here.viewport,
                overview,
                &desk.camera,
                &desk.motion,
                here.frame,
            )
            .is_empty()
        {
            return Vec::new();
        }
        let (facts, content) = (self.home_facts(), self.empty_content());
        // A plain background is the look's own colour; a picture may be as bright as the text.
        let picture =
            !self.settings.background_image.is_empty() || self.layer_background(&here.output);
        let dim = if picture {
            self.settings.number("home.scrim")
        } else {
            0.0
        };
        self.parts(here, |p| {
            let mut elements = Vec::new();
            if let Some((menu, t)) = menu {
                elements = crate::draw::menu(p.paint, renderer, &menu, t, grow, scale);
            }
            let now = p.cx.frame;
            let crate::displays::Desk {
                camera,
                motion,
                empty,
                home_baked,
                ..
            } = &mut *p.desk;
            let slots: Vec<(HomeSlot, f64)> =
                slots_in(p.cx.layout, p.cx.viewport, overview, camera, motion, now)
                    .into_iter()
                    .map(|s| (s, empty.share(&s, content, now)))
                    .filter(|(_, h)| *h > 0.001)
                    .collect();
            elements.extend(p.home.render(
                &p.cx,
                &mut crate::surfaces::draw!(p, renderer, scale),
                home_baked,
                &facts,
                slots,
                dim,
            ));
            elements
        })
    }
}

/// Home fades in as the cell view fades out. It is the current cell's and what an empty one shows,
/// so it rides the cells' motion, and an empty neighbor brought in by a swipe shows it too.
pub fn slots(cx: &Cx, camera: &Camera, motion: &(Motion, Motion), now: Instant) -> Vec<HomeSlot> {
    slots_in(
        cx.layout,
        cx.viewport,
        cx.settings.number("overview.zoom"),
        camera,
        motion,
        now,
    )
}

pub fn slots_in(
    layout: &Layout,
    view: Rectangle<i32, Logical>,
    overview: f64,
    camera: &Camera,
    motion: &(Motion, Motion),
    now: Instant,
) -> Vec<HomeSlot> {
    let presence = camera.presence(now);
    let zoomed_in = ((camera.view_zoom(now) - overview) / (1.0 - overview)).clamp(0.0, 1.0);
    let (w, h) = (view.size.w, view.size.h);
    let moved = (
        motion.0.value(now).round() as i32,
        motion.1.value(now).round() as i32,
    );
    let active = layout.current_cell();
    let (ar, ac) = layout.cell_of(active);
    let cells = layout.cells();
    [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)]
        .into_iter()
        .filter_map(|(dx, dy)| layout.cell_beside(dx, dy))
        .filter_map(|i| {
            let (r, c) = layout.cell_of(i);
            let dx = (c as i32 - ac as i32) * w + moved.0;
            let dy = (r as i32 - ar as i32) * h + moved.1;
            let rest = cells[i].windows().is_empty();
            let alpha = match (rest, i == active) {
                (true, _) => (1.0 - presence).max(presence * zoomed_in),
                (false, true) => 1.0 - presence,
                (false, false) => 0.0,
            };
            (dx.abs() < w && dy.abs() < h && alpha > 0.01).then_some(HomeSlot {
                dx,
                dy,
                alpha,
                active: i == active,
                index: i,
                rest,
            })
        })
        .collect()
}

impl crate::bake::Picture for BakeKey {
    const KIND: &'static str = "home";
}

impl crate::bake::Picture for LayerKey {
    const KIND: &'static str = "home";
}

#[derive(Clone, PartialEq)]
pub struct BakeKey {
    layers: LayerKey,
    offset: i32,
    bottom: i32,
}

/// What home shows but where its grid is scrolled to and how far down it reaches.
#[derive(Clone, PartialEq)]
pub struct LayerKey {
    view: Rectangle<i32, Logical>,
    insets: crate::state::Insets,
    scale: u64,
    clock: String,
    date: String,
    query: String,
    field: Option<bool>,
    apps: usize,
    listed: u64,
    hidden: u64,
    found: Vec<crate::found::Found>,
    frequent: Vec<usize>,
    groups: Vec<Group>,
    categorize: Option<bool>,
    icons: u64,
    text: u64,
    look: u64,
    shadow: u64,
}

fn load_apps() -> Vec<App> {
    let lang = desktop::lang();
    let mut apps: Vec<App> = desktop::applications()
        .iter()
        .filter_map(|(id, entry)| app(id, entry, &lang))
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    tracing::info!(apps = apps.len(), "home");
    apps
}

fn app(id: &str, entry: &Entry, lang: &str) -> Option<App> {
    if entry.get("Type") != Some("Application") || entry.flag("NoDisplay") || entry.flag("Hidden") {
        return None;
    }
    // OnlyShowIn is not followed: another desktop's apps are shown, and hidden by hand.
    if entry
        .get("NotShowIn")
        .is_some_and(|v| v.split(';').any(|d| d.eq_ignore_ascii_case("subline")))
    {
        return None;
    }
    let name = entry.localized("Name", lang)?.to_owned();
    let terms = [
        Some(name.as_str()),
        entry.localized("GenericName", lang),
        entry.localized("Keywords", lang),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase();
    Some(App {
        id: id.to_owned(),
        id_lower: id.to_lowercase(),
        wm_class: entry.get("StartupWMClass").map(str::to_lowercase),
        lower: name.to_lowercase(),
        terms,
        name,
        icon: entry.get("Icon").map(str::to_owned),
        exec: strip_field_codes(entry.get("Exec")?),
        terminal: entry.flag("Terminal"),
        single: entry.flag("SingleMainWindow"),
        actions: entry
            .actions()
            .into_iter()
            .filter_map(|(_, a)| {
                Some((
                    a.localized("Name", lang)?.to_owned(),
                    strip_field_codes(a.get("Exec")?),
                ))
            })
            .collect(),
    })
}

/// Exec without its field codes (%f, %U, ...): home launches with no files.
pub fn strip_field_codes(exec: &str) -> String {
    let mut out = String::new();
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some('%') => out.push('%'),
                _ => {}
            }
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_date_and_search_do_not_overlap_at_any_text_size() {
        let mut paint = crate::text::Paint::default();
        for text in [0.8, 1.0, 1.25, 1.5, 1.6] {
            paint.set_text_scale(text);
            let h = |paint: &mut crate::text::Paint, s: &str, font| {
                paint.label(s, font, pal().white, 1.0).size.h
            };
            let (clock, date, search) = (
                h(&mut paint, "09:41", FONT_CLOCK),
                h(&mut paint, "10월 13일 화요일", FONT_DATE),
                h(&mut paint, "앱 검색", FONT_BODY),
            );
            let w = widget(text);
            assert!(
                clock <= w.date,
                "{text}: the clock ({clock}) reaches the date ({})",
                w.date
            );
            assert!(
                w.date + date <= w.search_top,
                "{text}: the date reaches the search field"
            );
            assert!(
                search <= w.search_h,
                "{text}: the search text is taller than its field"
            );
            assert!(
                w.search_top + w.search_h < w.grid,
                "{text}: the field reaches the grid"
            );
            let label = h(&mut paint, "App", FONT_LABEL);
            assert!(
                8 + ICON + 6 + label <= SLOT.1,
                "{text}: an app's name reaches the next row"
            );
        }
        assert_eq!(widget(1.0), widget(0.8), "never closer than at size 1");
    }

    #[test]
    fn exec_field_codes() {
        assert_eq!(
            strip_field_codes("gnome-text-editor %U"),
            "gnome-text-editor"
        );
        assert_eq!(strip_field_codes("foo --bar=%% %f baz"), "foo --bar=% baz");
    }

    #[test]
    fn desktop_entries() {
        let entry = Entry::parse(
            "[Desktop Entry]\nType=Application\nName=Text Editor\nName[ko]=텍스트 편집기\nExec=edit %U\nIcon=edit\n",
        );
        let parsed = app("edit", &entry, "ko_KR").unwrap();
        assert_eq!(
            (
                parsed.name.as_str(),
                parsed.exec.as_str(),
                parsed.icon.as_deref()
            ),
            ("텍스트 편집기", "edit", Some("edit"))
        );
        assert_eq!(app("edit", &entry, "en_US").unwrap().name, "Text Editor");
        assert!(
            app(
                "x",
                &Entry::parse(
                    "[Desktop Entry]\nType=Application\nName=B\nExec=b\nNoDisplay=true\n"
                ),
                "en_US"
            )
            .is_none()
        );
        assert!(
            app(
                "x",
                &Entry::parse(
                    "[Desktop Entry]\nType=Application\nName=C\nExec=c\nOnlyShowIn=GNOME;\n"
                ),
                "en_US"
            )
            .is_some(),
            "another desktop's app is shown"
        );
        assert!(
            app(
                "x",
                &Entry::parse(
                    "[Desktop Entry]\nType=Application\nName=D\nExec=d\nNotShowIn=GNOME;subline;\n"
                ),
                "en_US"
            )
            .is_none()
        );
    }

    #[test]
    fn apps_found_by_app_id() {
        let entry = |extra: &str| {
            Entry::parse(&format!(
                "[Desktop Entry]\nType=Application\nName=N\nExec=n\n{extra}"
            ))
        };
        let apps = [
            ("org.gnome.Nautilus", ""),
            ("foot", ""),
            ("chromium", "StartupWMClass=Chromium-browser\n"),
        ];
        let mut home = Home {
            apps: Some(
                apps.iter()
                    .map(|(id, extra)| app(id, &entry(extra), "en_US").unwrap())
                    .collect(),
            ),
            ..Default::default()
        };
        assert_eq!(home.find("org.gnome.Nautilus"), Some(0));
        assert_eq!(home.find("org.gnome.nautilus"), Some(0));
        assert_eq!(home.find("Nautilus"), Some(0), "the last segment");
        assert_eq!(home.find("org.codeberg.dnkl.foot"), Some(1));
        assert_eq!(home.find("chromium-browser"), Some(2), "StartupWMClass");
        assert_eq!(home.find("weston-terminal"), None);
        assert_eq!(
            home.app(0).unwrap().id,
            "org.gnome.Nautilus",
            "the id keeps its case"
        );
        assert!(
            home.set_hidden(&["org.gnome.nautilus".into()])
                && !home.set_hidden(&["org.gnome.Nautilus".into()])
        );
        assert_eq!(home.shown(""), [1, 2], "left out of the grid");
        assert_eq!(
            home.find("org.gnome.Nautilus"),
            Some(0),
            "still found for its windows"
        );
    }
}
