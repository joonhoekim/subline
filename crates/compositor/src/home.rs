//! Home: a clock over a searchable grid of the installed apps.

use std::{collections::HashMap, time::Instant};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ContextId, ImportAll, ImportMem, Offscreen, Renderer, Texture,
            damage::OutputDamageTracker,
            element::{Id, Kind, texture::TextureRenderElement},
            gles::{GlesRenderer, GlesTexture},
            pixman::{PixmanRenderer, PixmanTexture},
        },
    },
    input::keyboard::{Keysym, ModifiersState},
    reexports::pixman::Image,
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
};
use subline_gesture::{projected, rubber_band};
use subline_ipc::View;

use crate::{
    desktop::{self, Entry},
    motion::{Motion, SETTLED_PX},
    render::ShellElement,
    state::Subline,
    strip::STRIP_H,
};

const CELL: (i32, i32) = (108, 116);
const ICON: i32 = 60;
const LABEL_FONT: f32 = 13.0;
const TILE_FONT: f32 = 28.0;
const CLOCK_FONT: f32 = 52.0;
const DATE_FONT: f32 = 17.0;
const WIDGET_H: i32 = 168;
const SEARCH: (i32, i32) = (480, 44);
const SEARCH_TOP: i32 = 106;
const SEARCH_FONT: f32 = 16.0;
const SEARCH_BG: [u8; 4] = [44, 47, 53, 255];
const SELECTION: [u8; 4] = [53, 100, 170, 255];
const PAD: i32 = 16;
/// Room under the grid for the dock.
const BOTTOM: i32 = crate::dock::DOCK_H + 8;
/// How far home sits below its place while it fades in, rising as it comes.
const RISE: f64 = 40.0;
const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [180, 180, 180, 255];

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
}

#[derive(Default)]
pub struct Home {
    apps: Option<Vec<App>>,
    /// Settled scroll offset (logical px, 0 or less) and the motion around it.
    scroll: f64,
    motion: Motion,
    /// Names cut to fit under their icons; shaping text is not cheap.
    fitted: HashMap<usize, String>,
    found: HashMap<String, Option<usize>>,
    pub baked: Textures<BakeKey>,
    /// How many times home has been drawn into its texture.
    pub bakes: u64,
}

impl Home {
    pub fn is_moving(&self) -> bool {
        self.motion.is_moving()
    }

    /// The grid is at rest at its top.
    pub fn at_top(&self) -> bool {
        self.scroll == 0.0 && !self.motion.is_moving()
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        self.motion.tick(now, SETTLED_PX)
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

    /// The apps matching `query` (every one when it is empty): names that start with it first,
    /// then names with it inside, then generic names and keywords, each by name.
    fn shown(&mut self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let mut found: Vec<(u8, usize)> = self
            .apps()
            .iter()
            .enumerate()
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

impl Subline {
    fn home_cells(&mut self, offset: f64) -> Option<(Vec<Cell>, Rectangle<i32, Logical>, f64)> {
        let view = self.view()?;
        let shown = self.home.shown(&self.home_query());
        let count = shown.len() as i32;
        let columns = ((view.size.w - 2 * PAD) / CELL.0).max(3);
        let left = view.loc.x + (view.size.w - columns * CELL.0) / 2;
        let top = view.loc.y + STRIP_H + PAD + WIDGET_H;
        let bottom = self.home_bottom(view);
        let area = Rectangle::new((view.loc.x, top).into(), (view.size.w, bottom - top).into());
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
        Some((cells, area, min))
    }

    pub fn home_at_top(&self) -> bool {
        self.home.at_top()
    }

    fn home_bottom(&self, view: Rectangle<i32, Logical>) -> i32 {
        self.osk_rect().map_or(view.loc.y + view.size.h - BOTTOM, |(_, r)| r.loc.y.min(view.loc.y + view.size.h - BOTTOM))
    }

    fn home_query(&self) -> String {
        match (&self.field, self.greeter.is_none()) {
            (Some(field), true) => format!("{}{}", field.text, field.preedit),
            _ => String::new(),
        }
    }

    fn search_box(&self) -> Option<Rectangle<i32, Logical>> {
        let view = self.view()?;
        let w = SEARCH.0.min(view.size.w - 2 * PAD);
        Some(Rectangle::new((view.loc.x + (view.size.w - w) / 2, view.loc.y + STRIP_H + PAD + SEARCH_TOP).into(), (w, SEARCH.1).into()))
    }

    pub fn home_search_tap(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.search_box().is_some_and(|r| r.to_f64().contains(pos)) {
            self.home_search_start();
            self.osk_wake();
            return true;
        }
        if self.field.is_some() {
            self.home_search_end();
            return true;
        }
        false
    }

    fn home_search_start(&mut self) {
        if self.field.is_none() {
            self.field = Some(crate::field::Field::new(crate::field::Purpose::Search));
            self.home.scroll = 0.0;
        }
    }

    /// A physical key that types something starts the search, the on-screen keyboard left down.
    pub fn home_type_to_search(&mut self, evdev: u32, mods: &ModifiersState, sym: Keysym) -> bool {
        if self.greeter.is_some() || self.field.is_some() || self.shell.view != View::Home || mods.ctrl || mods.alt || mods.logo {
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

    pub fn home_search_end(&mut self) {
        if self.greeter.is_some() || self.field.is_none() {
            return;
        }
        self.compose_flush();
        self.field = None;
        self.home.scroll = 0.0;
        self.osk_wake();
    }

    pub fn home_submit(&mut self) {
        let query = self.home_query();
        if let Some(&first) = self.home.shown(&query).first() {
            self.home_launch(first);
            self.home_search_end();
        }
    }

    fn home_offset(&self, now: Instant) -> f64 {
        self.home.scroll + self.home.motion.value(now)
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

    pub fn home_drag_begin(&mut self) -> f64 {
        let now = Instant::now();
        let base = self.home.motion.value(now);
        self.home.motion = Motion::Drag { offset: base };
        base
    }

    pub fn home_drag(&mut self, base: f64, along: f64) {
        let Some((_, area, min)) = self.home_cells(0.0) else { return };
        let raw = self.home.scroll + base + along;
        let limit = area.size.h as f64 * 0.1;
        let shown = if raw > 0.0 {
            rubber_band(raw, limit)
        } else if raw < min {
            min - rubber_band(min - raw, limit)
        } else {
            raw
        };
        self.home.motion = Motion::Drag { offset: shown - self.home.scroll };
        self.request_redraw();
    }

    pub fn home_drag_end(&mut self, velocity: f64) {
        let Some((_, _, min)) = self.home_cells(0.0) else { return };
        let now = Instant::now();
        let config = &self.recognizer.config;
        let (decel, omega) = (config.projection_decel_s, config.spring_omega);
        let current = self.home_offset(now);
        let target = projected(current, velocity, decel).clamp(min, 0.0);
        self.home.motion = Motion::Drag { offset: current - target };
        self.home.scroll = target;
        let inside = (min..=0.0).contains(&current);
        self.home.motion.release(if inside { velocity } else { 0.0 }, now, omega);
        self.request_redraw();
    }

    pub fn home_launch(&mut self, index: usize) {
        let offset = self.home_offset(Instant::now());
        let from = self.home_cells(offset).and_then(|(cells, _, _)| cells.into_iter().find(|c| c.app == index)).map(|c| c.icon);
        self.app_launch(index, from);
    }

    /// The launch card grows from `from`, the app's icon where it was tapped.
    pub fn app_launch(&mut self, index: usize, from: Option<Rectangle<i32, Logical>>) {
        let Some(app) = self.home.apps().get(index) else { return };
        let command = if app.terminal { format!("x-terminal-emulator -e {}", app.exec) } else { app.exec.clone() };
        let card = from.map(|from| crate::launch::Card::new(app.icon.clone(), app.name.clone(), from));
        self.launch(&command, card);
    }

    /// Home fades in as the ribbon fades out. With kept workspaces it is the current one's and
    /// what an empty one shows, so it rides the workspaces' motion, and an empty neighbor
    /// brought in by a swipe shows it too: above and below, and in grid mode beside.
    pub fn home_slots(&self, now: Instant) -> Vec<HomeSlot> {
        let Some(view) = self.view() else { return Vec::new() };
        let presence = self.camera.presence(now);
        if !self.ribbon.kept() {
            let (index, rest) = (self.ribbon.active_workspace(), !self.has_windows());
            return [HomeSlot { dx: 0, dy: 0, alpha: 1.0 - presence, active: true, index, rest }].into_iter().filter(|s| s.alpha > 0.01).collect();
        }
        let zoomed_in = ((self.camera.zoom(now) - self.overview_zoom()) / (1.0 - self.overview_zoom())).clamp(0.0, 1.0);
        let (w, h) = (view.size.w, view.size.h);
        let grid = self.ribbon.grid().is_some();
        let moved = ((if grid { self.motion.0.value(now).round() as i32 } else { 0 }), self.motion.1.value(now).round() as i32);
        let active = self.ribbon.active_workspace();
        let (ar, ac) = self.ribbon.cell_of(active);
        let workspaces = self.ribbon.workspaces();
        let near: Vec<usize> = match grid {
            true => [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().filter_map(|(dx, dy)| self.ribbon.cell_beside(dx, dy)).collect(),
            false => (active.saturating_sub(1)..(active + 2).min(workspaces.len())).collect(),
        };
        near.into_iter()
            .filter_map(|i| {
                let (r, c) = self.ribbon.cell_of(i);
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

    fn home_key(&self, scale: f64) -> Option<BakeKey> {
        let view = self.view()?;
        Some(BakeKey {
            view,
            scale: scale.to_bits(),
            clock: crate::strip::clock(),
            date: date(),
            query: self.home_query(),
            field: self.field.as_ref().map(|f| f.selected),
            offset: self.home_offset(self.frame).round() as i32,
            bottom: self.home_bottom(view),
            apps: self.home.apps.as_ref().map_or(0, Vec::len),
            icons: self.icons.generation,
        })
    }

    /// Home is drawn once into a texture, again only when what it shows changes; each slot is
    /// that texture moved and faded, however many there are and however they move. Over what an
    /// empty cell shows instead, home comes up from below as far as it is pulled.
    pub fn home_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Bake,
        R::TextureId: Clone + Send + 'static,
    {
        let now = self.frame;
        let slots: Vec<(HomeSlot, f64)> = self.home_slots(now).into_iter().map(|s| (s, self.home_share(&s, now))).filter(|(_, h)| *h > 0.001).collect();
        if slots.is_empty() {
            return Vec::new();
        }
        let (Some(view), Some(key)) = (self.view(), self.home_key(scale)) else { return Vec::new() };
        let start = Instant::now();
        let context = renderer.context_id();
        let size = view.size.to_f64().to_physical(scale).to_i32_round();
        let fresh = R::kept(&mut self.home.baked).as_ref().is_some_and(|b| b.shows(&key, &context));
        if !fresh {
            self.paint.hold_begin();
            let content = self.home_content(renderer, scale, Point::from((-view.loc.x, -view.loc.y)));
            self.paint.hold_end();
            if bake_into(renderer, R::kept(&mut self.home.baked), key, size, scale, &content) {
                self.home.bakes += 1;
            }
        }
        let Some(baked) = R::kept(&mut self.home.baked).as_mut() else { return Vec::new() };
        let elements: Vec<_> = slots
            .iter()
            .enumerate()
            .map(|(i, (slot, share))| {
                let lift = ((1.0 - slot.alpha) * RISE + (1.0 - share) * view.size.h as f64).round() as i32;
                baked.element(i, view.loc + Point::from((slot.dx, slot.dy + lift)), view.size, scale, slot.alpha)
            })
            .collect();
        tracing::debug!(slots = slots.len(), baked = !fresh, us = start.elapsed().as_micros() as u64, "home frame");
        elements
    }

    /// Everything home shows, moved by `at`, fully opaque.
    fn home_content<R>(&mut self, renderer: &mut R, scale: f64, at: Point<i32, Logical>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let alpha = 1.0;
        let Some(view) = self.view() else { return Vec::new() };
        let offset = self.home_offset(self.frame);
        let Some((cells, mut area, _)) = self.home_cells(offset) else { return Vec::new() };
        area.loc += at;
        let mut elements = Vec::new();

        let mut texts: Vec<(String, f32, [u8; 4], Point<i32, Logical>)> = Vec::new();
        let center_x = view.loc.x + view.size.w / 2 + at.x;
        let widget_top = view.loc.y + STRIP_H + PAD + at.y;
        texts.push((crate::strip::clock(), CLOCK_FONT, WHITE, (center_x, widget_top).into()));
        texts.push((date(), DATE_FONT, DIM, (center_x, widget_top + 70).into()));
        let query = self.home_query();
        let mut search = Vec::new();
        if let Some(mut field) = self.search_box() {
            field.loc += at;
            let selected = self.field.as_ref().is_some_and(|f| f.selected);
            let (text, color) = match (&self.field, query.is_empty()) {
                (Some(_), false) if selected => (query.clone(), WHITE),
                (Some(_), false) => (format!("{query}|"), WHITE),
                (Some(_), true) => ("|".to_owned(), WHITE),
                (None, _) => ("앱 검색".to_owned(), DIM),
            };
            let top = field.loc.y + (field.size.h - SEARCH_FONT as i32 * 5 / 4) / 2;
            if selected {
                let w = self.paint.width(&text, SEARCH_FONT) + 8;
                let mark = Rectangle::new((center_x - w / 2, top - 2).into(), (w, SEARCH_FONT as i32 * 5 / 4 + 4).into());
                search.extend(self.paint.rounded(mark.size, 4, SELECTION, scale).element(renderer, mark.loc, scale, alpha).map(ShellElement::Memory));
            }
            texts.push((text, SEARCH_FONT, color, Point::from((center_x, top))));
            search.extend(self.paint.rounded(field.size, field.size.h / 2, SEARCH_BG, scale).element(renderer, field.loc, scale, alpha).map(ShellElement::Memory));
        }
        if cells.is_empty() && !query.is_empty() {
            texts.push(("찾는 앱이 없습니다".to_owned(), LABEL_FONT + 2.0, DIM, (center_x, area.loc.y + 24).into()));
        }

        let px = (ICON as f64 * scale).round() as u32;
        let mut tiles = Vec::new();
        for cell in &cells {
            let mut icon = cell.icon;
            icon.loc += at;
            if icon.loc.y + ICON < area.loc.y || icon.loc.y > area.loc.y + area.size.h {
                continue;
            }
            let Some(app) = self.home.apps.as_ref().and_then(|a| a.get(cell.app)) else { continue };
            let name = &app.name;
            let lookup = match app.icon.as_deref() {
                Some(n) => self.icons.named(n, px),
                None => crate::icons::Lookup::Missing,
            };
            if let crate::icons::Lookup::Ready(i) = lookup {
                elements.extend(i.element(renderer, icon, scale, alpha).map(ShellElement::Memory));
            } else if let crate::icons::Lookup::Missing = lookup {
                let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                texts.push((initial, TILE_FONT, WHITE, icon.loc + Point::from((ICON / 2, (ICON - TILE_FONT as i32 * 5 / 4) / 2))));
                let color = crate::dock::app_color(Some(name)).map(|c| (c * 255.0) as u8);
                tiles.push((icon, color));
            }
            let label = self.home.fitted.entry(cell.app).or_insert_with(|| self.paint.fit(name, LABEL_FONT, CELL.0 - 8)).clone();
            texts.push((label, LABEL_FONT, WHITE, cell.label + at));
        }

        let tile_elements: Vec<_> = tiles
            .into_iter()
            .filter_map(|(rect, color)| self.paint.rounded(rect.size, ICON / 4, color, scale).element(renderer, rect.loc, scale, alpha))
            .map(ShellElement::Memory)
            .collect();
        for (text, font, color, top_center) in texts {
            let label = self.paint.label(&text, font, color, scale);
            let loc = top_center - Point::from((label.size.w / 2, 0));
            elements.extend(label.element(renderer, loc, scale, alpha).map(ShellElement::Memory));
        }
        elements.extend(tile_elements);
        elements.extend(search);
        elements
    }
}

pub struct Baked<T: Texture, K> {
    key: K,
    context: ContextId<T>,
    texture: T,
    /// One per place it is drawn, new with each bake so that damage tracking sees the new picture.
    ids: Vec<Id>,
}

impl<T: Texture + Clone + Send + 'static, K: PartialEq> Baked<T, K> {
    pub fn shows(&self, key: &K, context: &ContextId<T>) -> bool {
        &self.key == key && &self.context == context
    }

    pub fn new(key: K, context: ContextId<T>, texture: T) -> Self {
        Self { key, context, texture, ids: Vec::new() }
    }

    /// The `n`th place it is drawn this frame: at `loc`, `size` big, faded to `alpha`.
    pub fn element<R>(&mut self, n: usize, loc: Point<i32, Logical>, size: Size<i32, Logical>, scale: f64, alpha: f64) -> ShellElement<R>
    where
        R: Renderer<TextureId = T> + ImportAll + ImportMem,
    {
        while self.ids.len() <= n {
            self.ids.push(Id::new());
        }
        let pixels = self.texture.size();
        let src = Rectangle::from_size((pixels.w as f64, pixels.h as f64).into());
        ShellElement::Baked(TextureRenderElement::from_static_texture(
            self.ids[n].clone(),
            self.context.clone(),
            loc.to_physical_precise_round::<f64, i32>(scale).to_f64(),
            self.texture.clone(),
            1,
            Transform::Normal,
            Some(alpha as f32),
            Some(src),
            Some(size),
            None,
            Kind::Unspecified,
        ))
    }
}

/// A texture for each kind of renderer: the device's and the nested one's, and the headless
/// screenshots'.
pub struct Textures<K> {
    gles: Option<Baked<GlesTexture, K>>,
    pixman: Option<Baked<PixmanTexture, K>>,
}

impl<K> Default for Textures<K> {
    fn default() -> Self {
        Self { gles: None, pixman: None }
    }
}

/// Draws `content` into `kept`'s texture (reused when the size is the same) as showing `key`.
pub fn bake_into<R: Bake, K: PartialEq>(renderer: &mut R, kept: &mut Option<Baked<R::TextureId, K>>, key: K, size: Size<i32, Physical>, scale: f64, content: &[ShellElement<R>]) -> bool
where
    R::TextureId: Clone + Send + 'static,
{
    let context = renderer.context_id();
    let reuse = kept.take().map(|b| b.texture);
    match renderer.bake(reuse, size, scale, content) {
        Ok(texture) => {
            *kept = Some(Baked::new(key, context, texture));
            true
        }
        Err(err) => {
            tracing::warn!(err, "bake");
            false
        }
    }
}

#[derive(PartialEq)]
pub struct BakeKey {
    view: Rectangle<i32, Logical>,
    scale: u64,
    clock: String,
    date: String,
    query: String,
    field: Option<bool>,
    offset: i32,
    bottom: i32,
    apps: usize,
    icons: u64,
}

/// A renderer shell pictures can be drawn into a texture with, and where that texture is kept for it.
pub trait Bake: Renderer + ImportAll + ImportMem + Sized {
    fn kept<K>(textures: &mut Textures<K>) -> &mut Option<Baked<Self::TextureId, K>>;
    fn bake(&mut self, reuse: Option<Self::TextureId>, size: Size<i32, Physical>, scale: f64, elements: &[ShellElement<Self>]) -> Result<Self::TextureId, String>;
}

impl Bake for GlesRenderer {
    fn kept<K>(textures: &mut Textures<K>) -> &mut Option<Baked<GlesTexture, K>> {
        &mut textures.gles
    }

    fn bake(&mut self, reuse: Option<GlesTexture>, size: Size<i32, Physical>, scale: f64, elements: &[ShellElement<Self>]) -> Result<GlesTexture, String> {
        let mut texture = match reuse.filter(|t| t.size() == (size.w, size.h).into()) {
            Some(texture) => texture,
            None => self.create_buffer(Fourcc::Abgr8888, (size.w, size.h).into()).map_err(|e| e.to_string())?,
        };
        {
            let mut target = self.bind(&mut texture).map_err(|e| e.to_string())?;
            let mut damage = OutputDamageTracker::new(size, scale, Transform::Normal);
            damage.render_output(self, &mut target, 0, elements, [0.0; 4]).map_err(|e| format!("{e:?}"))?;
        }
        Ok(texture)
    }
}

impl Bake for PixmanRenderer {
    fn kept<K>(textures: &mut Textures<K>) -> &mut Option<Baked<PixmanTexture, K>> {
        &mut textures.pixman
    }

    fn bake(&mut self, _reuse: Option<PixmanTexture>, size: Size<i32, Physical>, scale: f64, elements: &[ShellElement<Self>]) -> Result<PixmanTexture, String> {
        let mut image: Image<'static, 'static> = self.create_buffer(Fourcc::Argb8888, (size.w, size.h).into()).map_err(|e| e.to_string())?;
        {
            let mut target = self.bind(&mut image).map_err(|e| e.to_string())?;
            let mut damage = OutputDamageTracker::new(size, scale, Transform::Normal);
            damage.render_output(self, &mut target, 0, elements, [0.0; 4]).map_err(|e| format!("{e:?}"))?;
        }
        Ok(PixmanTexture::from(image))
    }
}

pub fn date() -> String {
    // Safety: localtime_r only writes the tm we pass it.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    const DAYS: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];
    format!("{}월 {}일 {}요일", tm.tm_mon + 1, tm.tm_mday, DAYS[tm.tm_wday as usize % 7])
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
    // TODO(미결): GNOME-only entries (OnlyShowIn=GNOME, e.g. Settings) are hidden for now.
    let shown_in = |k: &str| entry.get(k).map(|v| v.split(';').any(|d| d.eq_ignore_ascii_case("subline")));
    if shown_in("OnlyShowIn") == Some(false) || shown_in("NotShowIn") == Some(true) {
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
        assert!(app("x", &Entry::parse("[Desktop Entry]\nType=Application\nName=C\nExec=c\nOnlyShowIn=GNOME;\n"), "en_US").is_none());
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
    }
}
