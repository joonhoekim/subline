//! Home: a clock over a searchable grid of the installed apps.

use std::{collections::HashMap, time::Instant};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    desktop::Window,
    input::keyboard::{Keysym, ModifiersState},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::Axis;
use subline_i18n::tr;
use subline_ipc::View;

use crate::{theme::{FONT_BODY, FONT_CLOCK, FONT_DATE, FONT_LABEL}, look::pal};
use crate::{
    bake::{Bake, Baked, Textures, bake_into},
    desktop::{self, Entry},
    layout::Layout,
    motion::{Camera, Motion, SETTLED_PX, Scroller},
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Here},
    touch::TouchTrack,
};
use crate::look::{Role, role};

const CELL: (i32, i32) = (108, 116);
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
/// Room under the grid for the dock.
const BOTTOM: i32 = crate::dock::DOCK_H + 8;
/// How far home sits below its place while it fades in, rising as it comes.
const RISE: f64 = 40.0;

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
    /// The cell picked with the arrow keys, by its place among those shown, and the search it was
    /// picked in: typing more picks again. While a search has none picked, its first is.
    chosen: Option<(String, usize)>,
    menu: Option<HomeMenu>,
    /// How many times home has been drawn into its texture.
    pub bakes: u64,
    /// Counts the times the apps are read again, for the pictures to follow.
    listed: u64,
    dirs: AppDirs,
}

/// The folders desktop entries are read from: an app installed or removed changes one.
struct AppDirs(Vec<subline_config::file::Watch>);

impl Default for AppDirs {
    fn default() -> Self {
        Self(desktop::data_dirs().into_iter().map(|d| subline_config::file::Watch::new(d.join("applications"))).collect())
    }
}

impl Home {
    pub fn is_moving(&self) -> bool {
        self.scroll.slide.motion.is_moving()
    }

    /// The grid is at rest at its top.
    pub fn at_top(&self) -> bool {
        self.scroll.slide.target == 0.0 && !self.is_moving()
    }

    pub fn tick(&mut self, now: Instant) -> bool {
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
        self.dirs.0.iter_mut().fold(false, |any, w| w.changed() | any)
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
            _ => (!query.trim().is_empty()).then_some(0),
        }
    }

    pub fn forget_chosen(&mut self) {
        self.chosen = None;
    }

    /// The apps matching `query` (every one when it is empty): names that start with it first,
    /// then names with it inside, then generic names and keywords, each by name.
    fn shown(&mut self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.apps();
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
                let rank = if query.is_empty() || name.split_whitespace().any(|w| w.starts_with(&query)) {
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

/// A finger panning home: up or down over an empty cell it raises or lowers home over the
/// cell's content, from where the raise stood; otherwise up and down scroll the apps from where
/// they stood, and sideways holds them.
#[derive(Debug, Clone, Copy)]
pub enum HomePan {
    Raise(f64),
    Scroll { from: f64, vertical: bool },
}

/// Home as drawn in one workspace's place: how far across and down the screen and how strongly.
#[derive(Debug, Clone, Copy)]
pub struct HomeSlot {
    pub dx: i32,
    pub dy: i32,
    pub alpha: f64,
    pub active: bool,
    /// The workspace (cell) it is in.
    pub index: usize,
    /// Nothing is open there, so what empty cells show stands in for home.
    pub rest: bool,
}

struct Cell {
    icon: Rectangle<i32, Logical>,
    label: Point<i32, Logical>,
    app: usize,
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
    /// The cell the keys picked, by its place among those shown.
    pub chosen: Option<usize>,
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
    Widget { date: px(DATE_TOP), search_top: px(SEARCH_TOP), search_h: px(SEARCH.1), grid: px(WIDGET_H) }
}

/// Where home's grid ends on a display showing `view`: above the dock, or the keyboard.
fn bottom(view: Rectangle<i32, Logical>, keys: Option<i32>) -> i32 {
    keys.map_or(view.loc.y + view.size.h - BOTTOM, |top| top.min(view.loc.y + view.size.h - BOTTOM))
}

fn columns(view: Rectangle<i32, Logical>) -> i32 {
    ((view.size.w - 2 * PAD) / CELL.0).max(3)
}

fn search_box(view: Rectangle<i32, Logical>, insets: crate::state::Insets, text: f64) -> Rectangle<i32, Logical> {
    let w = SEARCH.0.min(view.size.w - 2 * PAD);
    let widget = widget(text);
    Rectangle::new((view.loc.x + (view.size.w - w) / 2, view.loc.y + insets.top + PAD + widget.search_top).into(), (w, widget.search_h).into())
}

impl Home {
    /// The apps' cells on a display showing `view`, the area they scroll in, and how far up
    /// they scroll at most.
    fn cells(&mut self, view: Rectangle<i32, Logical>, insets: crate::state::Insets, facts: &HomeFacts, offset: f64) -> (Vec<Cell>, Rectangle<i32, Logical>, f64) {
        let shown = self.shown(&facts.query);
        let count = shown.len() as i32;
        let columns = columns(view);
        let left = view.loc.x + (view.size.w - columns * CELL.0) / 2;
        let top = view.loc.y + insets.top + PAD + widget(facts.text).grid;
        let bottom = bottom(view, facts.keys);
        // A short display (800x600 at scale 2) leaves the apps no room under the clock.
        let area = Rectangle::new((view.loc.x, top).into(), (view.size.w, (bottom - top).max(0)).into());
        let rows = (count + columns - 1) / columns;
        let min = (area.size.h - rows * CELL.1).min(0) as f64;
        let cells = (0..count)
            .map(|i| {
                let (col, row) = (i % columns, i / columns);
                let x = left + col * CELL.0 + (CELL.0 - ICON) / 2;
                let y = top + row * CELL.1 + offset.round() as i32 + 8;
                Cell {
                    icon: Rectangle::new((x, y).into(), (ICON, ICON).into()),
                    label: (x + ICON / 2, y + ICON + 6).into(),
                    app: shown[i as usize],
                }
            })
            .collect();
        (cells, area, min)
    }

    fn key(&self, cx: &Cx, facts: &HomeFacts, icons: &crate::icons::Icons, scale: f64) -> BakeKey {
        let view = cx.viewport;
        BakeKey {
            layers: LayerKey {
                view,
                insets: cx.insets,
                scale: scale.to_bits(),
                clock: crate::time::clock(),
                date: crate::time::date(),
                query: facts.query.clone(),
                field: facts.field,
                apps: self.apps.as_ref().map_or(0, Vec::len),
                listed: self.listed,
                hidden: self.hidden_changes,
                icons: icons.generation,
                text: cx.settings.number("appearance.text_scale").to_bits(),
                look: crate::look::generation(),
            },
            offset: self.scroll.value(cx.frame).round() as i32,
            bottom: bottom(view, facts.keys),
        }
    }

    /// Home is drawn once into a texture, again only when what it shows changes; each slot is
    /// that texture moved and faded, however many there are and however they move. Home's layers
    /// are drawn once (`Bands`): a slot shown fully is the layers, so that scrolling only moves
    /// the grid's, and the texture a fading slot shows is put together from them.
    /// `slots`: where it is drawn and how much of it shows over what an empty cell shows instead.
    pub fn render<R>(&mut self, cx: &Cx, draw: &mut Draw<R>, baked: &mut HomeBaked, facts: &HomeFacts, slots: Vec<(HomeSlot, f64)>) -> Vec<ShellElement<R>>
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        if slots.is_empty() {
            return Vec::new();
        }
        let view = cx.viewport;
        let scale = draw.scale;
        let key = self.key(cx, facts, draw.icons, scale);
        let start = Instant::now();
        let context = draw.renderer.context_id();
        let (cells, area, _) = self.cells(view, cx.insets, facts, 0.0);
        let rows = cells.last().map_or(0, |c| (c.icon.loc.y - 8 - area.loc.y) / CELL.1 + 1);
        // Laid out for every app shown, so that a search does not make a new texture at each key.
        let all = if facts.query.is_empty() { cells.iter().map(|c| c.app).collect() } else { self.shown("") };
        let apps = self.apps.as_deref().unwrap_or_default();
        let columns = columns(view);
        let bands = Bands::new(area.loc.y - view.loc.y, (all.len() as i32 + columns - 1) / columns, all.iter().any(|&i| apps[i].icon.is_some()));
        let layered = bands.height as f64 * scale <= MAX_BANDS;
        let opaque = |slot: &HomeSlot| layered && slot.alpha >= 1.0;
        let mut baked_now = false;

        if layered && !(R::kept(&mut baked.bands).as_ref().is_some_and(|b| b.shows(&key.layers, &context)) && baked.layout == Some(bands)) {
            draw.paint.hold_begin(crate::text::Hold::Home);
            let mut content = Vec::new();
            for (layer, y) in bands.layers() {
                let grid = layer == 0 || layer == 2;
                let from = if grid { area.loc.y } else { view.loc.y };
                let mut layers = self.content(cx, draw, facts, Point::from((-view.loc.x, y - from)), 0.0, !grid);
                content.append(&mut layers[layer]);
            }
            if !facts.query.is_empty() {
                // Every app's name and mark stay ready for when the search is cleared.
                let all = HomeFacts { query: String::new(), ..facts.clone() };
                self.content(cx, draw, &all, Point::from((0, 0)), 0.0, false);
            }
            draw.paint.hold_end();
            let size = Size::<i32, Logical>::from((view.size.w, bands.height)).to_f64().to_physical(scale).to_i32_round();
            baked_now |= bake_into(&mut *draw.renderer, R::kept(&mut baked.bands), key.layers.clone(), size, scale, &content);
            baked.layout = Some(bands);
        }

        // The grid's rows at this offset, as the whole picture leaves out those wholly outside
        // the grid's area.
        let shown: Vec<i32> = (0..rows)
            .filter(|r| {
                let y = area.loc.y + r * CELL.1 + key.offset + 8;
                y + ICON >= area.loc.y && y <= area.loc.y + area.size.h
            })
            .collect();
        // The layers with the display's corner at `origin`, as the `n`th place they are drawn.
        let layers_at = |layers: &mut Baked<R::TextureId, LayerKey>, n: usize, origin: Point<i32, Logical>, alpha: f64| -> Vec<ShellElement<R>> {
            let mut elements = Vec::new();
            for (layer, y) in bands.layers() {
                let n = 4 * n + layer;
                if layer == 0 || layer == 2 {
                    let (Some(first), Some(last)) = (shown.first(), shown.last()) else { continue };
                    let part = Rectangle::new((0, y + first * CELL.1).into(), (view.size.w, (last - first + 1) * CELL.1).into());
                    let at = origin + Point::from((0, area.loc.y - view.loc.y + key.offset + first * CELL.1));
                    elements.push(layers.element_part(n, part, at, scale, alpha));
                } else {
                    let part = Rectangle::new((0, y).into(), (view.size.w, bands.top).into());
                    elements.push(layers.element_part(n, part, origin, scale, alpha));
                }
            }
            elements
        };

        if slots.iter().any(|(s, _)| !opaque(s)) {
            if !R::kept(&mut baked.whole).as_ref().is_some_and(|b| b.shows(&key, &context)) {
                let content = match R::kept(&mut baked.bands).as_mut().filter(|_| layered) {
                    Some(layers) => layers_at(layers, 0, Point::from((0, 0)), 1.0),
                    None => {
                        draw.paint.hold_begin(crate::text::Hold::Home);
                        let content = self.content(cx, draw, facts, Point::from((-view.loc.x, -view.loc.y)), key.offset as f64, true);
                        draw.paint.hold_end();
                        content.into_iter().flatten().collect()
                    }
                };
                let size = view.size.to_f64().to_physical(scale).to_i32_round();
                baked_now |= bake_into(&mut *draw.renderer, R::kept(&mut baked.whole), key.clone(), size, scale, &content);
            }
        }
        if baked_now {
            self.bakes += 1;
        }

        // The picked cell's plate goes behind the picture, never drawn into it.
        let plate = facts.chosen.and_then(|at| cells.get(at)).map(|c| {
            let loc = c.icon.loc - Point::from(((CELL.0 - ICON) / 2 - 6, 6)) + Point::from((0, key.offset));
            Rectangle::<i32, Logical>::new(loc, (CELL.0 - 12, CELL.1 - 18).into())
        }).filter(|p| area.contains_rect(*p));
        let mut elements = Vec::new();
        for (i, (slot, share)) in slots.iter().enumerate() {
            let lift = ((1.0 - slot.alpha) * RISE + (1.0 - share) * view.size.h as f64).round() as i32;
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
                elements.extend(draw.paint.rounded(plate.size, crate::parts::radius(14), role(Role::HomeSelection), scale).shell(&mut *draw.renderer, at, scale, 0.6 * slot.alpha as f32));
            }
        }
        tracing::debug!(slots = slots.len(), baked = baked_now, us = start.elapsed().as_micros() as u64, "home frame");
        elements
    }

    /// Everything home shows, moved by `at`, fully opaque, as layers front to back: the grid's
    /// icons, the text above the grid, the rest of the grid, the search field. `cull`: without
    /// the rows wholly outside the grid's area.
    fn content<R>(&mut self, cx: &Cx, draw: &mut Draw<R>, facts: &HomeFacts, at: Point<i32, Logical>, offset: f64, cull: bool) -> [Vec<ShellElement<R>>; 4]
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let alpha = 1.0;
        let view = cx.viewport;
        let (cells, mut area, _) = self.cells(view, cx.insets, facts, offset);
        let Draw { renderer, paint, icons, scale } = draw;
        let (renderer, paint, icons, scale) = (&mut **renderer, &mut **paint, &mut **icons, *scale);
        area.loc += at;
        let mut elements = Vec::new();

        let mut texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>)> = Vec::new();
        let mut grid_texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>)> = Vec::new();
        let center_x = view.loc.x + view.size.w / 2 + at.x;
        let widget_top = view.loc.y + cx.insets.top + PAD + at.y;
        let mut numerals = Vec::new();
        if crate::parts::figured() {
            let clock = crate::time::clock();
            let pitch = (widget(facts.text).date - CLOCK_GAP) as f64 / 7.0;
            let size = crate::parts::numeral_size(&clock, pitch);
            numerals.extend(crate::parts::numeral(paint, renderer, &clock, pitch, pal().lit, Point::from((center_x - size.w / 2, widget_top)), scale, alpha));
        } else {
            texts.push((crate::time::clock(), FONT_CLOCK, pal().white, (center_x, widget_top).into()));
        }
        texts.push((crate::time::date(), FONT_DATE, pal().dim, (center_x, widget_top + widget(facts.text).date).into()));
        let query = facts.query.clone();
        let mut search = Vec::new();
        {
            let mut field = search_box(view, cx.insets, facts.text);
            let line = (FONT_BODY as f64 * facts.text * 1.25).round() as i32;
            field.loc += at;
            let selected = facts.field == Some(true);
            let (text, color) = match (facts.field, query.is_empty()) {
                (Some(_), false) if selected => (query.clone(), pal().white),
                (Some(_), false) => (format!("{query}|"), pal().white),
                (Some(_), true) => ("|".to_owned(), pal().white),
                (None, _) => (tr!("home-search"), pal().dim),
            };
            let top = field.loc.y + (field.size.h - line) / 2;
            if selected {
                let w = paint.width(&text, FONT_BODY) + 8;
                let mark = Rectangle::new((center_x - w / 2, top - 2).into(), (w, line + 4).into());
                search.extend(paint.rounded(mark.size, 4, role(Role::HomeSelection), scale).shell(renderer, mark.loc, scale, alpha));
            }
            texts.push((text, FONT_BODY, color, Point::from((center_x, top))));
            if crate::parts::outlined() {
                let e = crate::parts::edge();
                let line = Rectangle::new((field.loc.x, field.loc.y + field.size.h - e).into(), (field.size.w, e).into());
                search.extend(paint.rounded(line.size, 0, pal().edge, scale).shell(renderer, line.loc, scale, alpha));
            } else {
                search.extend(paint.rounded(field.size, crate::parts::radius(field.size.h / 2), pal().field_bg, scale).shell(renderer, field.loc, scale, alpha));
            }
        }
        if cells.is_empty() && !query.is_empty() {
            texts.push((tr!("home-no-apps"), FONT_LABEL + 2.0, pal().dim, (center_x, area.loc.y + 24).into()));
        }

        let px = (ICON as f64 * scale).round() as u32;
        let mut tiles = Vec::new();
        for cell in &cells {
            let mut icon = cell.icon;
            icon.loc += at;
            if cull && (icon.loc.y + ICON < area.loc.y || icon.loc.y > area.loc.y + area.size.h) {
                continue;
            }
            let Some(app) = self.apps.as_ref().and_then(|a| a.get(cell.app)) else { continue };
            let name = &app.name;
            let lookup = match app.icon.as_deref() {
                Some(n) => icons.named(n, px),
                None => crate::icons::Lookup::Missing,
            };
            if let crate::icons::Lookup::Ready(i) = lookup {
                elements.extend(i.shell(renderer, icon, scale, alpha));
            } else if let crate::icons::Lookup::Missing = lookup {
                // Set with home's other text, by its top centre.
                grid_texts.push((crate::draw::initial_of(name), TILE_FONT, crate::theme::WHITE, icon.loc + Point::from((ICON / 2, (ICON - TILE_FONT as i32 * 5 / 4) / 2))));
                tiles.push((icon, crate::draw::app_tile_color(Some(name))));
            }
            let label = self.fitted.entry(cell.app).or_insert_with(|| paint.fit(name, FONT_LABEL, CELL.0 - 8)).clone();
            grid_texts.push((label, FONT_LABEL, pal().white, cell.label + at));
        }

        let tile_elements: Vec<_> = tiles
            .into_iter()
            .filter_map(|(rect, color)| paint.rounded(rect.size, ICON / 4, color, scale).element(renderer, rect.loc, scale, alpha))
            .map(ShellElement::Memory)
            .collect();
        let mut set = |texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>)>| -> Vec<ShellElement<R>> {
            let mut out = Vec::new();
            for (text, font, color, top_center) in texts {
                let label = paint.label(&text, font, color, scale);
                let loc = top_center - Point::from((label.size.w / 2, 0));
                out.extend(label.shell(renderer, loc, scale, alpha));
            }
            out
        };
        let mut above = set(texts);
        above.extend(numerals);
        let mut grid = set(grid_texts);
        grid.extend(tile_elements);
        [elements, above, grid, search]
    }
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
    fn new(grid_top: i32, rows: i32, icons: bool) -> Self {
        let (top, grid) = (grid_top + 64, rows * CELL.1);
        let height = if icons { grid + GAP } else { 0 } + 2 * (top + GAP) + grid;
        Self { top, grid, icons, height }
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
}

impl Subline {
    /// What home shows that is not its own, now.
    pub fn home_facts(&self) -> HomeFacts {
        let query = self.home_query();
        let chosen = self.home.chosen(&query);
        HomeFacts { query, field: self.home_search().map(|f| f.selected), keys: self.osk_rect().map(|(_, r)| r.loc.y), text: self.settings.number("appearance.text_scale"), chosen }
    }

    /// Home's cells on the display at hand.
    fn home_cells(&mut self, offset: f64) -> Option<(Vec<Cell>, Rectangle<i32, Logical>, f64)> {
        let view = self.viewport()?;
        let (insets, facts) = (self.insets(), self.home_facts());
        Some(self.home.cells(view, insets, &facts, offset))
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
        let Some(view) = self.viewport() else { return Vec::new() };
        let Some((cells, area, _)) = self.home_cells(self.home_offset(Instant::now())) else { return Vec::new() };
        let chosen = self.home_facts().chosen;
        let apps = self.home.apps.as_deref().unwrap_or_default();
        cells
            .iter()
            .enumerate()
            .filter(|(_, c)| area.contains_rect(c.icon))
            .filter_map(|(i, c)| {
                let app = apps.get(c.app)?;
                let at = c.icon.loc - view.loc;
                Some(subline_ipc::HomeApp { id: app.id.clone(), name: app.name.clone(), rect: [at.x, at.y, c.icon.size.w, c.icon.size.h], chosen: chosen == Some(i) })
            })
            .collect()
    }

    /// The shell's field while it is home's search, not another's (a Wi-Fi password).
    fn home_search(&self) -> Option<&crate::field::Field> {
        self.field.as_ref().filter(|f| f.purpose == crate::field::Purpose::Search)
    }

    fn home_query(&self) -> String {
        match (self.home_search(), self.modal().is_none()) {
            (Some(field), true) => format!("{}{}", field.text, field.preedit),
            _ => String::new(),
        }
    }

    pub fn home_search_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        let text = self.settings.number("appearance.text_scale");
        if self.viewport().is_some_and(|v| search_box(v, self.insets(), text).to_f64().contains(pos)) {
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

    fn home_search_start(&mut self) {
        if self.home_search().is_none() {
            self.field = Some(crate::field::Field::new(crate::field::Purpose::Search));
            self.home.scroll.slide.target = 0.0;
        }
    }

    /// A physical key that types something starts the search, the on-screen keyboard left down.
    pub fn home_type_to_search(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) -> bool {
        if self.modal().is_some() || self.field.is_some() || self.desk().shell.view != View::Home || mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let letter = subline_osk_layout::us_char(evdev, false).is_some_and(|c| c.is_ascii_alphabetic());
        if !(letter || sym.key_char().is_some_and(|c| c.is_alphanumeric())) {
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
        if self.modal().is_some() || self.desk().shell.view != View::Home {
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

    pub fn home_search_end(&mut self) {
        if self.modal().is_some() || self.home_search().is_none() {
            return;
        }
        self.compose_flush();
        self.field = None;
        self.home.scroll.slide.target = 0.0;
        self.osk_wake();
    }

    /// Enter in the search: the cell picked, or else the first.
    pub fn home_submit(&mut self) {
        let query = self.home_query();
        let shown = self.home.shown(&query);
        if let Some(&app) = shown.get(self.home.chosen(&query).unwrap_or(0)).or(shown.first()) {
            self.home_launch(app);
            self.home_search_end();
        }
    }

    /// The arrow keys pick a cell, row by row and one by one, and the grid scrolls to it; Enter
    /// opens it. In the search, or on home with no field.
    pub fn home_key(&mut self, sym: Keysym, mods: &ModifiersState) -> bool {
        if self.modal().is_some() || self.desk().shell.view != View::Home || self.empty_shown() || mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        if self.field.is_some() && self.home_search().is_none() {
            return false;
        }
        let query = self.home_query();
        let chosen = self.home.chosen(&query);
        let Some(view) = self.viewport() else { return false };
        let columns = columns(view) as usize;
        let count = self.home.shown(&query).len();
        let to = match sym {
            Keysym::Return | Keysym::KP_Enter if self.field.is_none() => {
                let Some(at) = chosen else { return false };
                if let Some(&app) = self.home.shown(&query).get(at) {
                    self.home_launch(app);
                }
                self.home.chosen = None;
                return true;
            }
            _ if count == 0 => return matches!(sym, Keysym::Up | Keysym::Down | Keysym::Left | Keysym::Right),
            Keysym::Left | Keysym::Right | Keysym::Up | Keysym::Down if chosen.is_none() => 0,
            Keysym::Left => chosen.unwrap().saturating_sub(1),
            Keysym::Right => (chosen.unwrap() + 1).min(count - 1),
            Keysym::Up => chosen.unwrap().checked_sub(columns).unwrap_or(chosen.unwrap()),
            // Down from a row over a shorter last one lands on its last cell.
            Keysym::Down if chosen.unwrap() / columns < (count - 1) / columns => (chosen.unwrap() + columns).min(count - 1),
            Keysym::Down => chosen.unwrap(),
            _ => return false,
        };
        self.home.chosen = Some((query, to));
        self.home_show_cell(to / columns);
        self.request_redraw();
        true
    }

    /// Scrolls the grid as little as brings row `row` wholly into its area.
    fn home_show_cell(&mut self, row: usize) {
        let Some((_, area, min)) = self.home_cells(0.0) else { return };
        let now = Instant::now();
        let (top, h) = (row as f64 * CELL.1 as f64, area.size.h as f64);
        let (lo, hi) = (-top, h - top - CELL.1 as f64);
        let target = self.home.scroll.slide.target.clamp(lo, hi.max(lo)).clamp(min, 0.0);
        if target != self.home.scroll.slide.target {
            self.home.scroll.slide.aim(target, now, self.recognizer.config.spring_omega);
        }
    }

    fn home_offset(&self, now: Instant) -> f64 {
        self.home.scroll.value(now)
    }

    pub fn home_app_at(&mut self, pos: Point<f64, Logical>) -> Option<usize> {
        let offset = self.home_offset(Instant::now());
        let (cells, area, _) = self.home_cells(offset)?;
        if !area.to_f64().contains(pos) {
            return None;
        }
        cells.into_iter().find(|c| {
            let hit = Rectangle::new(c.icon.loc - Point::from(((CELL.0 - ICON) / 2, 8)), CELL.into());
            hit.to_f64().contains(pos)
        }).map(|c| c.app)
    }

    /// A tap on home that was not on the shell's own buttons; false if it was on nothing.
    pub fn home_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.empty_tap(pos) {
            return true;
        }
        if let Some(app) = self.home_app_at(pos) {
            self.home_launch(app);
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

    /// `down`: the finger's first move is downward.
    pub fn home_pan_begin(&mut self, axis: Axis, down: bool) -> HomePan {
        if axis == Axis::Vertical && let Some(base) = self.empty_drag_begin(down) {
            return HomePan::Raise(base);
        }
        let from = self.home.scroll.value(Instant::now());
        self.home.scroll.slide.hold(from);
        HomePan::Scroll { from, vertical: axis == Axis::Vertical }
    }

    pub fn home_pan_move(&mut self, pan: HomePan, track: &mut TouchTrack, t_us: u64) {
        let dy = track.moved().y;
        match pan {
            HomePan::Raise(base) => {
                track.velocity.push(t_us, dy);
                self.empty_drag(base, dy);
            }
            HomePan::Scroll { from, vertical: true } => {
                track.velocity.push(t_us, dy);
                let Some((_, area, min)) = self.home_cells(0.0) else { return };
                self.home.scroll.fit(min, 0.0, area.size.h as f64 * crate::theme::GIVE).drag(from + dy);
                self.request_redraw();
            }
            HomePan::Scroll { vertical: false, .. } => {}
        }
    }

    /// `velocity`: the finger's, down positive, logical px/s; 0 when the touch was cancelled.
    pub fn home_pan_end(&mut self, pan: HomePan, velocity: f64) {
        match pan {
            HomePan::Raise(_) => self.empty_drag_end(velocity),
            HomePan::Scroll { vertical, .. } => {
                let Some((_, _, min)) = self.home_cells(0.0) else { return };
                let give = self.home.scroll.give;
                let velocity = if vertical { velocity } else { 0.0 };
                self.home.scroll.fit(min, 0.0, give).release(velocity, Instant::now(), &self.recognizer.config);
                self.request_redraw();
            }
        }
    }

    pub fn home_launch(&mut self, index: usize) {
        let offset = self.home_offset(Instant::now());
        let from = self.home_cells(offset).and_then(|(cells, _, _)| cells.into_iter().find(|c| c.app == index)).map(|c| c.icon);
        self.app_launch(index, from);
    }

    /// The launch card grows from `from`, the app's icon where it was tapped.
    pub fn app_launch(&mut self, index: usize, from: Option<Rectangle<i32, Logical>>) {
        if self.settings.flag("launch.raise")
            && self.home.apps().get(index).is_some_and(|a| a.single)
            && let Some(window) = self.app_window(index)
        {
            self.go_to_window(&window);
            return;
        }
        let Some(exec) = self.home.apps().get(index).map(|a| a.exec.clone()) else { return };
        self.app_run(index, &exec, from);
    }

    /// `exec`: the app's own command or one of its actions'.
    fn app_run(&mut self, index: usize, exec: &str, from: Option<Rectangle<i32, Logical>>) {
        let Some(app) = self.home.apps().get(index) else { return };
        let command = if app.terminal {
            let Some(terminal) = crate::terminal::find() else { return };
            terminal.command(Some(exec))
        } else {
            exec.to_owned()
        };
        let card = from.map(|from| crate::launch::Card::new(app.icon.clone(), app.name.clone(), from));
        self.launch(&command, card);
    }

    /// App `app`'s icon where home shows it on the display at hand.
    fn home_icon_of(&mut self, app: usize) -> Option<Rectangle<i32, Logical>> {
        let offset = self.home_offset(Instant::now());
        self.home_cells(offset)?.0.into_iter().find(|c| c.app == app).map(|c| c.icon)
    }

    /// Opens app `app`'s menu by its icon.
    pub fn home_menu_open(&mut self, app: usize) {
        let (Some(icon), Some(output)) = (self.home_icon_of(app), self.current_output().cloned()) else { return };
        let query = self.home_query();
        self.home.menu = Some(HomeMenu { app, output, query, icon });
        self.haptic("tick");
        self.request_redraw();
    }

    /// App `app` is lifted off home: its menu closes. Where its icon was.
    pub fn home_lifted(&mut self, app: usize) -> Option<Rectangle<i32, Logical>> {
        let icon = self.home.menu.as_ref().filter(|m| m.app == app).map(|m| m.icon);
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
        let mut choices: Vec<_> = app.actions.iter().enumerate().map(|(i, (name, _))| (HomeChoice::Action(i), name.clone())).collect();
        choices.push(if is_pinned { (HomeChoice::Unpin, tr!("home-unpin")) } else { (HomeChoice::Pin, tr!("dock-pin")) });
        choices.push((HomeChoice::Hide, tr!("home-hide")));
        Some((app.name.clone(), choices))
    }

    /// The open menu on a display showing `view`: under the app's cell, or over it when the
    /// grid ends too soon under it. Its panel, title and rows.
    #[allow(clippy::type_complexity)]
    fn home_menu_on(&mut self, view: Rectangle<i32, Logical>) -> Option<(Rectangle<i32, Logical>, String, Vec<(Rectangle<i32, Logical>, HomeChoice, String)>)> {
        let (title, choices) = self.home_menu_choices()?;
        let icon = self.home.menu.as_ref()?.icon;
        let cell = Rectangle::<i32, Logical>::new(icon.loc - Point::from(((CELL.0 - ICON) / 2, 8)), CELL.into());
        let x = (cell.loc.x + (cell.size.w - crate::draw::MENU_W) / 2).clamp(view.loc.x + PAD, view.loc.x + view.size.w - PAD - crate::draw::MENU_W);
        let end = bottom(view, self.home_facts().keys);
        let (mut panel, mut rows) = crate::draw::menu_place(x, cell.loc.y + cell.size.h - 8, choices.len(), false);
        if panel.loc.y + panel.size.h > end {
            (panel, rows) = crate::draw::menu_place(x, cell.loc.y, choices.len(), true);
        }
        Some((panel, title, rows.into_iter().zip(choices).map(|(r, (c, t))| (r, c, t)).collect()))
    }

    /// `Some` on the open menu: the choice under `pos`, if any.
    pub fn home_menu_hit(&mut self, pos: Point<f64, Logical>) -> Option<Option<HomeChoice>> {
        let view = self.viewport()?;
        let (panel, _, rows) = self.home_menu_on(view)?;
        panel.to_f64().contains(pos).then(|| rows.into_iter().find(|(r, ..)| r.to_f64().contains(pos)).map(|(_, c, _)| c))
    }

    pub fn home_menu_targets(&mut self) -> Vec<subline_ipc::ControlHit> {
        let Some(view) = self.viewport() else { return Vec::new() };
        let Some((_, _, rows)) = self.home_menu_on(view) else { return Vec::new() };
        rows.into_iter().map(|(r, _, name)| subline_ipc::ControlHit { name, rect: [r.loc.x - view.loc.x, r.loc.y - view.loc.y, r.size.w, r.size.h] }).collect()
    }

    pub fn home_menu_choose(&mut self, choice: HomeChoice) {
        let Some(menu) = self.home.menu.take() else { return };
        self.request_redraw();
        let Some(app) = self.home.app(menu.app) else { return };
        let (id, action) = (app.id.clone(), match choice {
            HomeChoice::Action(i) => app.actions.get(i).map(|(_, exec)| exec.clone()),
            _ => None,
        });
        tracing::info!(app = id, ?choice, "home menu");
        match choice {
            HomeChoice::Action(_) => {
                let Some(exec) = action else { return };
                let from = self.home_icon_of(menu.app);
                self.app_run(menu.app, &exec, from);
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
                if let Err(err) = crate::settings::change(|text| subline_config::edit_home_hidden(text, &hidden)) {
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
            Some(app) => {
                self.home_menu_open(app);
                true
            }
            None => self.home_menu_close(),
        }
    }

    /// The app's most recently used window.
    fn app_window(&mut self, index: usize) -> Option<Window> {
        let all: Vec<Window> = self.grids.windows().filter(|w| crate::state::parent_of(w).is_none()).cloned().collect();
        crate::switcher::by_recent(self.switcher.recent(), &all)
            .into_iter()
            .find(|w| crate::ipc::ipc_window(w).app_id.is_some_and(|id| self.home.find(&id) == Some(index)))
    }

    /// Home on display `here`.
    pub fn home_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let (facts, content) = (self.home_facts(), self.empty_content());
        let overview = self.overview_zoom();
        let menu = match self.home.menu.as_ref().is_some_and(|m| m.output == here.output) {
            true => self.home_menu_on(here.viewport),
            false => None,
        };
        let pressed = self.home_menu_pressed();
        self.parts(here, |p| {
            let mut elements = Vec::new();
            if let Some((panel, title, rows)) = menu {
                let at = pressed.and_then(|c| rows.iter().position(|(_, r, _)| *r == c));
                let rows: Vec<_> = rows.into_iter().map(|(r, _, t)| (r, t)).collect();
                elements = crate::draw::menu(p.paint, renderer, panel, &title, &rows, at, scale);
            }
            let now = p.cx.frame;
            let crate::displays::Desk { camera, motion, empty, home_baked, .. } = &mut *p.desk;
            let slots: Vec<(HomeSlot, f64)> = slots_in(p.cx.layout, p.cx.viewport, overview, camera, motion, now)
                .into_iter()
                .map(|s| (s, empty.share(&s, content, now)))
                .filter(|(_, h)| *h > 0.001)
                .collect();
            elements.extend(p.home.render(&p.cx, &mut crate::surfaces::draw!(p, renderer, scale), home_baked, &facts, slots));
            elements
        })
    }
}

/// Home fades in as the ribbon fades out. With kept workspaces it is the current one's and
/// what an empty one shows, so it rides the workspaces' motion, and an empty neighbor brought in
/// by a swipe shows it too: above and below, and in grid mode beside.
pub fn slots(cx: &Cx, camera: &Camera, motion: &(Motion, Motion), now: Instant) -> Vec<HomeSlot> {
    slots_in(cx.layout, cx.viewport, cx.settings.number("overview.zoom"), camera, motion, now)
}

pub fn slots_in(layout: &Layout<Window>, view: Rectangle<i32, Logical>, overview: f64, camera: &Camera, motion: &(Motion, Motion), now: Instant) -> Vec<HomeSlot> {
    let presence = camera.presence(now);
    if !layout.kept() {
        let (index, rest) = (layout.active_workspace(), layout.windows().next().is_none());
        return [HomeSlot { dx: 0, dy: 0, alpha: 1.0 - presence, active: true, index, rest }].into_iter().filter(|s| s.alpha > 0.01).collect();
    }
    let zoomed_in = ((camera.view_zoom(now) - overview) / (1.0 - overview)).clamp(0.0, 1.0);
    let (w, h) = (view.size.w, view.size.h);
    let grid = layout.grid().is_some();
    let moved = ((if grid { motion.0.value(now).round() as i32 } else { 0 }), motion.1.value(now).round() as i32);
    let active = layout.active_workspace();
    let (ar, ac) = layout.cell_of(active);
    let workspaces = layout.workspaces();
    let near: Vec<usize> = match grid {
        true => [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().filter_map(|(dx, dy)| layout.cell_beside(dx, dy)).collect(),
        false => (active.saturating_sub(1)..(active + 2).min(workspaces.len())).collect(),
    };
    near.into_iter()
        .filter_map(|i| {
            let (r, c) = layout.cell_of(i);
            let dx = (c as i32 - ac as i32) * w + moved.0;
            let dy = (r as i32 - ar as i32) * h + moved.1;
            let rest = workspaces[i].columns().is_empty();
            let alpha = match (rest, i == active) {
                (true, _) => (1.0 - presence).max(presence * zoomed_in),
                (false, true) => 1.0 - presence,
                (false, false) => 0.0,
            };
            (dx.abs() < w && dy.abs() < h && alpha > 0.01).then_some(HomeSlot { dx, dy, alpha, active: i == active, index: i, rest })
        })
        .collect()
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
    icons: u64,
    text: u64,
    look: u64,
}

fn load_apps() -> Vec<App> {
    let lang = desktop::lang();
    let mut apps: Vec<App> = desktop::applications().iter().filter_map(|(id, entry)| app(id, entry, &lang)).collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    tracing::info!(apps = apps.len(), "home");
    apps
}

fn app(id: &str, entry: &Entry, lang: &str) -> Option<App> {
    if entry.get("Type") != Some("Application") || entry.flag("NoDisplay") || entry.flag("Hidden") {
        return None;
    }
    // OnlyShowIn is not followed: another desktop's apps are shown, and hidden by hand.
    if entry.get("NotShowIn").is_some_and(|v| v.split(';').any(|d| d.eq_ignore_ascii_case("subline"))) {
        return None;
    }
    let name = entry.localized("Name", lang)?.to_owned();
    let terms = [Some(name.as_str()), entry.localized("GenericName", lang), entry.localized("Keywords", lang)]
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
        actions: entry.actions().into_iter().filter_map(|(_, a)| Some((a.localized("Name", lang)?.to_owned(), strip_field_codes(a.get("Exec")?)))).collect(),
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
            let h = |paint: &mut crate::text::Paint, s: &str, font| paint.label(s, font, pal().white, 1.0).size.h;
            let (clock, date, search) = (h(&mut paint, "09:41", FONT_CLOCK), h(&mut paint, "10월 13일 화요일", FONT_DATE), h(&mut paint, "앱 검색", FONT_BODY));
            let w = widget(text);
            assert!(clock <= w.date, "{text}: the clock ({clock}) reaches the date ({})", w.date);
            assert!(w.date + date <= w.search_top, "{text}: the date reaches the search field");
            assert!(search <= w.search_h, "{text}: the search text is taller than its field");
            assert!(w.search_top + w.search_h < w.grid, "{text}: the field reaches the grid");
            let label = h(&mut paint, "App", FONT_LABEL);
            assert!(8 + ICON + 6 + label <= CELL.1, "{text}: an app's name reaches the next row");
        }
        assert_eq!(widget(1.0), widget(0.8), "never closer than at size 1");
    }

    #[test]
    fn exec_field_codes() {
        assert_eq!(strip_field_codes("gnome-text-editor %U"), "gnome-text-editor");
        assert_eq!(strip_field_codes("foo --bar=%% %f baz"), "foo --bar=% baz");
    }

    #[test]
    fn desktop_entries() {
        let entry = Entry::parse("[Desktop Entry]\nType=Application\nName=Text Editor\nName[ko]=텍스트 편집기\nExec=edit %U\nIcon=edit\n");
        let parsed = app("edit", &entry, "ko_KR").unwrap();
        assert_eq!((parsed.name.as_str(), parsed.exec.as_str(), parsed.icon.as_deref()), ("텍스트 편집기", "edit", Some("edit")));
        assert_eq!(app("edit", &entry, "en_US").unwrap().name, "Text Editor");
        assert!(app("x", &Entry::parse("[Desktop Entry]\nType=Application\nName=B\nExec=b\nNoDisplay=true\n"), "en_US").is_none());
        assert!(app("x", &Entry::parse("[Desktop Entry]\nType=Application\nName=C\nExec=c\nOnlyShowIn=GNOME;\n"), "en_US").is_some(), "another desktop's app is shown");
        assert!(app("x", &Entry::parse("[Desktop Entry]\nType=Application\nName=D\nExec=d\nNotShowIn=GNOME;subline;\n"), "en_US").is_none());
    }

    #[test]
    fn apps_found_by_app_id() {
        let entry = |extra: &str| Entry::parse(&format!("[Desktop Entry]\nType=Application\nName=N\nExec=n\n{extra}"));
        let apps = [("org.gnome.Nautilus", ""), ("foot", ""), ("chromium", "StartupWMClass=Chromium-browser\n")];
        let mut home = Home { apps: Some(apps.iter().map(|(id, extra)| app(id, &entry(extra), "en_US").unwrap()).collect()), ..Default::default() };
        assert_eq!(home.find("org.gnome.Nautilus"), Some(0));
        assert_eq!(home.find("org.gnome.nautilus"), Some(0));
        assert_eq!(home.find("Nautilus"), Some(0), "the last segment");
        assert_eq!(home.find("org.codeberg.dnkl.foot"), Some(1));
        assert_eq!(home.find("chromium-browser"), Some(2), "StartupWMClass");
        assert_eq!(home.find("weston-terminal"), None);
        assert_eq!(home.app(0).unwrap().id, "org.gnome.Nautilus", "the id keeps its case");
        assert!(home.set_hidden(&["org.gnome.nautilus".into()]) && !home.set_hidden(&["org.gnome.Nautilus".into()]));
        assert_eq!(home.shown(""), [1, 2], "left out of the grid");
        assert_eq!(home.find("org.gnome.Nautilus"), Some(0), "still found for its windows");
    }
}
