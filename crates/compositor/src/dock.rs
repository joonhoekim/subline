//! The dock: pinned apps, then the running ones, on a rounded panel floating over the bottom.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
        },
    },
    desktop::Window,
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::{Axis, TouchEvent, VelocityTracker, projected, rubber_band};
use subline_ipc::View;

use crate::{
    icons::Lookup,
    ipc::ipc_window,
    motion::{Motion, Slide},
    render::ShellElement,
    state::Subline,
    text::Block,
};

const TILE: i32 = 52;
const TILE_RADIUS: i32 = 12;
const GAP: i32 = 12;
const PAD: i32 = 12;
const MARGIN: i32 = 16;
const RADIUS: i32 = 20;
/// From the screen's bottom to the dock's top.
pub const DOCK_H: i32 = MARGIN + TILE + 2 * PAD;
/// The panels' color at 92%, premultiplied.
const BACKDROP: [u8; 4] = [30, 33, 38, 235];
const BACKDROP_LIGHT: [u8; 4] = [56, 60, 67, 235];
const OUTLINE: [u8; 4] = [80, 80, 80, 80];
const SEPARATOR: (i32, i32) = (2, 32);
const SEPARATOR_COLOR: [u8; 4] = [64, 64, 64, 64];
/// The separator's place among the icons' places; no app_id has a NUL in it.
const SEPARATOR_KEY: &str = "\0separator";
const DOT: i32 = 5;
const BAR: i32 = 16;
const DOT_GAP: i32 = 2;
const DOT_COLOR: [u8; 4] = [190, 190, 190, 255];
const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [170, 170, 170, 255];
const INITIAL_FONT: f32 = 24.0;
const PRESSED: f64 = 0.9;
const LIFT: f64 = 1.1;
const UNPINNING: f64 = 0.75;
/// Logical px/s at the very ends of an overflowing row while an icon is held there.
const AUTOSCROLL: f64 = 360.0;
const HINT_FONT: f32 = 14.0;
const LONG_PRESS: Duration = Duration::from_millis(500);
const MENU_W: i32 = 220;
const MENU_PAD: i32 = 6;
const MENU_TITLE: i32 = 40;
const MENU_ROW: i32 = 56;
const MENU_GAP: i32 = 8;
const MENU_RADIUS: i32 = 16;
const MENU_FONT: f32 = 15.0;
const MENU_BG: [u8; 4] = [33, 36, 41, 247];
const MENU_PRESSED: [u8; 4] = [56, 59, 66, 255];
/// How far into a cell move, as a share of the screen, the dock is gone.
const FADE_SPAN: f64 = 0.15;
/// Against the spring's own: out quickly, back in gently.
const FADE_OUT: f64 = 2.0;
const FADE_IN: f64 = 0.6;
/// Logical px below its place the dock comes back in from.
const RISE: f64 = 12.0;

#[derive(Default)]
pub struct Dock {
    touch: Option<DockTouch>,
    /// Logical px the row is scrolled left by, rubber-banded past its ends while held.
    scroll: Slide,
    /// The pressed (or last pressed) app and its icon's size, 1 at rest.
    press: Option<(String, Slide)>,
    menu: Option<String>,
    handle: Option<SolidColorBuffer>,
    keyboard_hint: Option<SolidColorBuffer>,
    /// Each icon's x last frame, scroll left out, and how far it is drawn from where it belongs now.
    placed: HashMap<String, i32>,
    shifts: HashMap<String, (Motion, Motion)>,
    /// The panel's width last frame, and how much wider it is drawn than that now.
    width: Option<(i32, Motion)>,
    /// An app dropped off the dock, at its center, shrinking away.
    ghost: Option<(Item, Point<f64, Logical>, Slide)>,
    /// 1 faded out while the cells move, 0 in place.
    hide: Slide,
}

impl Dock {
    fn drag(&self) -> Option<&DockDrag> {
        match &self.touch {
            Some(DockTouch { target: Target::Drag(drag), .. }) => Some(drag),
            _ => None,
        }
    }
}

struct DockTouch {
    slot: u32,
    start: Point<f64, Logical>,
    last: Point<f64, Logical>,
    axis: Option<Axis>,
    from: f64,
    velocity: VelocityTracker,
    target: Target,
}

enum Target {
    Backdrop,
    App { key: String, at: Instant, held: bool },
    Menu(Option<Choice>),
    Drag(Box<DockDrag>),
}

/// An app lifted out of the row by a long press and a move.
struct DockDrag {
    item: Item,
    /// Its own `[dock] pinned` entry, or its key if it has none.
    entry: String,
    /// The other pinned entries, one per app.
    pinned: Vec<String>,
    /// Its place among the pinned apps when lifted, and where it would drop now; `None` is unpinned.
    from: Option<usize>,
    slot: Option<usize>,
    /// From the finger to the icon's top-left corner.
    grab: Point<f64, Logical>,
    /// Where the row starts with the scroll left out.
    origin: f64,
    /// 1 while letting go would unpin it.
    unpinning: Slide,
    scrolled_at: Option<Instant>,
}

impl DockDrag {
    fn outcome(&self, slot: Option<usize>) -> Vec<String> {
        let mut pinned = self.pinned.clone();
        if let Some(k) = slot {
            pinned.insert(k.min(pinned.len()), self.entry.clone());
        }
        pinned
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Choice {
    CloseAll,
    Pin,
    Unpin,
}

/// One app in the dock, keyed by its desktop file id when it has one, else by its app_id.
#[derive(Clone)]
struct Item {
    key: String,
    app: Option<usize>,
    windows: Vec<Window>,
    pinned: bool,
    focused: bool,
}

impl Item {
    fn same(&self, app: Option<usize>, key: &str) -> bool {
        same_app((self.app, &self.key), (app, key))
    }
}

fn same_app(a: (Option<usize>, &str), b: (Option<usize>, &str)) -> bool {
    match (a.0, b.0) {
        (Some(a), Some(b)) => a == b,
        _ => a.1.eq_ignore_ascii_case(b.1),
    }
}

struct DockLayout {
    backdrop: Rectangle<i32, Logical>,
    /// Where icons show; past it they are cut off.
    clip: Rectangle<i32, Logical>,
    tiles: Vec<(Rectangle<i32, Logical>, Item)>,
    separator: Option<Rectangle<i32, Logical>>,
    max_scroll: f64,
    scroll: i32,
    alpha: f32,
}

const HANDLE: (i32, i32) = (120, 5);
const HANDLE_GAP: i32 = 8;
const KEYBOARD_HINT: (i32, i32) = (5, 72);
// Premultiplied alpha; grey, white is too bright.
const HANDLE_COLOR: [f32; 4] = [0.33, 0.33, 0.33, 0.6];

impl Subline {
    /// Pinned apps in their order, then running apps not pinned in ribbon order.
    fn dock_items(&mut self) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        let pinned = match self.dock.drag() {
            Some(drag) => drag.outcome(drag.slot),
            None => self.settings.dock_pinned.clone(),
        };
        for pinned in pinned {
            let (app, key) = self.dock_key(&pinned);
            if !items.iter().any(|i| i.same(app, &key)) {
                items.push(Item { key, app, windows: Vec::new(), pinned: true, focused: false });
            }
        }
        let active = self.ribbon.active_window().cloned();
        let windows: Vec<Window> = self.all_windows().cloned().collect();
        for window in windows {
            let app_id = ipc_window(&window).app_id.unwrap_or_default();
            let (app, key) = self.dock_key(&app_id);
            let focused = active.as_ref() == Some(&window);
            match items.iter_mut().find(|i| i.same(app, &key)) {
                Some(item) => {
                    item.windows.push(window);
                    item.focused |= focused;
                }
                None => items.push(Item { key, app, windows: vec![window], pinned: false, focused }),
            }
        }
        items
    }

    fn dock_key(&mut self, id: &str) -> (Option<usize>, String) {
        let app = if id.is_empty() { None } else { self.home.find(id) };
        let key = app.and_then(|i| self.home.app(i)).map_or_else(|| id.to_owned(), |a| a.id.clone());
        (app, key)
    }

    fn dock_layout(&mut self) -> Option<DockLayout> {
        let rising = match self.edge {
            Some((subline_gesture::Edge::Bottom, progress)) if !self.shell.dock => {
                let config = &self.recognizer.config;
                Some((progress * config.screen_mm.1 / config.dock_threshold_mm).min(1.0))
            }
            _ => None,
        };
        // Home always has it, put away behind the keyboard while that is up.
        let keyboard = self.osk.reveal(self.frame).clamp(0.0, 1.0);
        let home = self.home_slots(self.frame).into_iter().find(|s| s.active).map(|s| s.alpha * (1.0 - keyboard));
        let shown = match (self.shell.dock, rising, home) {
            (true, _, _) => 1.0,
            (false, rising, Some(share)) if share > rising.unwrap_or(0.0) && share > 0.01 => share,
            (false, Some(rising), _) => rising,
            _ => return None,
        };
        let fade = self.dock_fade(self.frame);
        let view = self.view()?;
        let items = self.dock_items();
        if items.is_empty() {
            return None;
        }
        let n = items.len() as i32;
        let pinned = items.iter().filter(|i| i.pinned).count() as i32;
        let separated = pinned > 0 && pinned < n;
        let sep_room = if separated { SEPARATOR.0 + GAP } else { 0 };
        let content = n.max(1) * TILE + (n - 1).max(0) * GAP + sep_room;
        let inner = content.min(view.size.w - 2 * MARGIN - 2 * PAD);
        let max_scroll = (content - inner).max(0) as f64;
        let size = (inner + 2 * PAD, TILE + 2 * PAD);
        let hidden = ((1.0 - shown) * (MARGIN + size.1) as f64 + (1.0 - fade) * RISE) as i32;
        let origin = (view.loc.x + (view.size.w - size.0) / 2, view.loc.y + view.size.h - MARGIN - size.1 + hidden);
        let backdrop = Rectangle::new(origin.into(), size.into());
        let clip = Rectangle::new((origin.0 + PAD / 2, origin.1).into(), (size.0 - PAD, size.1).into());
        let scroll = self.dock.scroll.value(Instant::now()).round() as i32;
        let left = origin.0 + PAD - scroll;
        let x = |i: i32| left + i * (TILE + GAP) + if separated && i >= pinned { sep_room } else { 0 };
        let separator = separated.then(|| Rectangle::new((x(pinned) - sep_room, origin.1 + PAD + (TILE - SEPARATOR.1) / 2).into(), SEPARATOR.into()));
        let lifted = self.dock.drag().map(|d| d.item.key.clone());
        let tiles = items
            .into_iter()
            .zip(0..)
            .filter(|(item, _)| lifted.as_ref() != Some(&item.key))
            .map(|(item, i)| (Rectangle::new((x(i), origin.1 + PAD).into(), (TILE, TILE).into()), item))
            .collect();
        Some(DockLayout { backdrop, clip, tiles, separator, max_scroll, scroll, alpha: fade as f32 })
    }

    /// A cell move under way, outside the overview: whether a finger has it, and how far it is
    /// from rest as a share of the screen.
    fn cell_move(&self, now: Instant) -> Option<(bool, f64)> {
        if !self.ribbon.kept() || self.shell.view == View::Overview {
            return None;
        }
        let across = self.ribbon.grid().map(|_| (&self.motion.0, self.extent(Axis::Horizontal)));
        let moving: Vec<_> = across.into_iter().chain([(&self.motion.1, self.extent(Axis::Vertical))]).filter(|(m, _)| m.is_moving()).collect();
        if moving.is_empty() {
            return None;
        }
        let held = moving.iter().any(|(m, _)| matches!(m, Motion::Drag { .. }));
        Some((held, moving.iter().map(|(m, extent)| m.value(now).abs() / extent).fold(0.0, f64::max)))
    }

    /// How much of the dock shows: it fades out as the cells move, with the finger that moves
    /// them, and back in once they are still.
    pub fn dock_fade(&self, now: Instant) -> f64 {
        match self.cell_move(now) {
            Some((true, share)) => 1.0 - (share / FADE_SPAN).min(1.0),
            _ => 1.0 - self.dock.hide.value(now).clamp(0.0, 1.0),
        }
    }

    pub fn dock_fade_tick(&mut self, now: Instant) {
        let (omega, cells) = (self.recognizer.config.spring_omega, self.cell_move(now));
        let hide = &mut self.dock.hide;
        match cells {
            Some((true, share)) => *hide = Slide { target: 0.0, motion: Motion::Drag { offset: (share / FADE_SPAN).min(1.0) } },
            Some((false, _)) if hide.target != 1.0 => hide.go(1.0, 0.0, now, omega * FADE_OUT),
            None if hide.target != 0.0 || matches!(hide.motion, Motion::Drag { .. }) => hide.go(0.0, 0.0, now, omega * FADE_IN),
            _ => {}
        }
        hide.settled(now, 0.001);
    }

    /// `Some` on the dock: the app under `pos`, if any.
    fn dock_item_at(&mut self, pos: Point<f64, Logical>) -> Option<Option<(Rectangle<i32, Logical>, Item)>> {
        let layout = self.dock_layout()?;
        if !layout.backdrop.to_f64().contains(pos) {
            return None;
        }
        let clip = layout.clip.to_f64();
        Some(layout.tiles.into_iter().find(|(r, _)| {
            let hit = Rectangle::<i32, Logical>::new((r.loc.x - GAP / 2, layout.backdrop.loc.y).into(), (TILE + GAP, layout.backdrop.size.h).into());
            hit.to_f64().contains(pos) && clip.contains(pos)
        }))
    }

    /// A visual cue only: the bottom-edge gesture works along the whole edge.
    // TODO: hiding it over fullscreen apps.
    pub fn handle_element(&mut self, scale: f64) -> Option<SolidColorRenderElement> {
        if !self.settings.flag("hints.handle") || self.shell.view != View::Ribbon || self.shell.dock || self.edge.is_some() {
            return None;
        }
        let view = self.view()?;
        let loc = (view.loc.x + (view.size.w - HANDLE.0) / 2, view.loc.y + view.size.h - HANDLE_GAP - HANDLE.1);
        let buffer = self.dock.handle.get_or_insert_with(|| SolidColorBuffer::new(HANDLE, HANDLE_COLOR));
        let loc: Point<i32, Logical> = loc.into();
        Some(SolidColorRenderElement::from_buffer(buffer, loc.to_physical_precise_round(scale), scale, 1.0, Kind::Unspecified))
    }

    pub fn keyboard_hint_element(&mut self, scale: f64) -> Option<SolidColorRenderElement> {
        if !self.settings.flag("hints.keyboard") || self.shell.view != View::Ribbon || self.osk.is_up() || self.edge.is_some() {
            return None;
        }
        let view = self.view()?;
        let from = self.recognizer.config.keyboard_edge_from;
        let zone_top = view.loc.y + (view.size.h as f64 * from) as i32;
        let zone_h = view.loc.y + view.size.h - zone_top;
        let loc: Point<i32, Logical> =
            (view.loc.x + view.size.w - HANDLE_GAP - KEYBOARD_HINT.0, zone_top + (zone_h - KEYBOARD_HINT.1) / 2).into();
        let buffer = self.dock.keyboard_hint.get_or_insert_with(|| SolidColorBuffer::new(KEYBOARD_HINT, HANDLE_COLOR));
        Some(SolidColorRenderElement::from_buffer(buffer, loc.to_physical_precise_round(scale), scale, 1.0, Kind::Unspecified))
    }

    /// The app's name as home shows it, else the app_id's last part.
    fn dock_name(&mut self, item: &Item) -> String {
        match item.app.and_then(|i| self.home.app(i)) {
            Some(app) => app.name.clone(),
            None => item.key.rsplit('.').next().unwrap_or(&item.key).to_owned(),
        }
    }

    fn dock_icon_name(&mut self, item: &Item) -> Option<String> {
        match item.app.and_then(|i| self.home.app(i)) {
            Some(app) => app.icon.clone(),
            None if item.key.is_empty() => None,
            None => Some(self.icons.name_of(&item.key)),
        }
    }

    pub fn dock_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some(layout) = self.dock_layout() else { return Vec::new() };
        let now = self.frame;
        let mut elements = self.dock_lifted_elements(renderer, scale);
        elements.extend(self.dock_menu_elements(renderer, scale, &layout));
        let mut parts = Vec::new();
        for (tile, item) in &layout.tiles {
            let k = self.dock_size(&item.key, now);
            let (dx, dy) = self.dock.shifts.get(&item.key).map_or((0.0, 0.0), |(x, y)| (x.value(now), y.value(now)));
            let tile = Rectangle::new(tile.loc + Point::from((dx.round() as i32, dy.round() as i32)), tile.size);
            if !item.windows.is_empty() {
                let w = if item.focused { BAR } else { DOT };
                let mark = Rectangle::<i32, Logical>::new((tile.loc.x + (TILE - w) / 2, tile.loc.y + TILE + DOT_GAP).into(), (w, DOT).into());
                let color = if item.focused { WHITE } else { DOT_COLOR };
                parts.extend(self.paint.rounded(mark.size, DOT / 2, color, scale).element(renderer, mark.loc, scale, layout.alpha).map(ShellElement::Memory));
            }
            let center = tile.to_f64().loc + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
            parts.extend(self.dock_icon(renderer, item, center, k, scale, layout.alpha));
        }
        if let Some(line) = layout.separator {
            let dx = self.dock.shifts.get(SEPARATOR_KEY).map_or(0, |(x, _)| x.value(now).round() as i32);
            let line = Rectangle::new(line.loc + Point::from((dx, 0)), line.size);
            parts.extend(self.paint.rounded(line.size, 1, SEPARATOR_COLOR, scale).element(renderer, line.loc, scale, layout.alpha).map(ShellElement::Memory));
        }
        let wider = self.dock.width.as_ref().map_or(0, |(_, m)| m.value(now).round() as i32);
        let widen = |r: Rectangle<i32, Logical>| Rectangle::<i32, Logical>::new((r.loc.x - wider / 2, r.loc.y).into(), (r.size.w + wider, r.size.h).into());
        let (clip, backdrop) = (widen(layout.clip), widen(layout.backdrop));
        elements.extend(crate::notify::cropped(parts, clip.to_physical_precise_round(scale), scale));
        let outline = self.settings.choice("dock.backdrop") == "outline";
        let panel = self.paint.rounded(backdrop.size, RADIUS, if outline { BACKDROP } else { BACKDROP_LIGHT }, scale);
        elements.extend(panel.element(renderer, backdrop.loc, scale, layout.alpha).map(ShellElement::Memory));
        if outline {
            let ring = Rectangle::<i32, Logical>::new((backdrop.loc.x - 1, backdrop.loc.y - 1).into(), (backdrop.size.w + 2, backdrop.size.h + 2).into());
            let edge = self.paint.rounded(ring.size, RADIUS + 1, OUTLINE, scale);
            elements.extend(edge.element(renderer, ring.loc, scale, layout.alpha).map(ShellElement::Memory));
        }
        elements
    }

    fn dock_size(&self, key: &str, now: Instant) -> f64 {
        match &self.dock.press {
            Some((pressed, size)) if pressed == key => size.value(now),
            _ => 1.0,
        }
    }

    /// The icon (or its initial on the app's color) of size `k` around `center`, fading as it
    /// shrinks below the pressed size.
    fn dock_icon<R>(&mut self, renderer: &mut R, item: &Item, center: Point<f64, Logical>, k: f64, scale: f64, fade: f32) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let px = (TILE as f64 * scale).round() as u32;
        let radius = (TILE_RADIUS as f64 * scale).round() as u32;
        let alpha = ((k - 0.5) / (PRESSED - 0.5)).clamp(0.0, 1.0) as f32 * fade;
        let side = (TILE as f64 * k).round() as i32;
        let loc = Point::from(((center.x - side as f64 / 2.0).round() as i32, (center.y - side as f64 / 2.0).round() as i32));
        let rect = Rectangle::<i32, Logical>::new(loc, (side, side).into());
        let mut parts = Vec::new();
        let icon = self.dock_icon_name(item);
        match icon.as_deref().map(|name| self.icons.rounded(name, px, radius)) {
            Some(Lookup::Ready(icon)) => parts.extend(icon.element(renderer, rect, scale, alpha).map(ShellElement::Memory)),
            _ => {
                let name = self.dock_name(item);
                let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let label = self.paint.label(&initial, INITIAL_FONT, WHITE, scale);
                let loc = rect.loc + Point::from(((side - label.size.w) / 2, (side - label.size.h) / 2));
                parts.extend(label.element(renderer, loc, scale, alpha).map(ShellElement::Memory));
                let color = app_color(Some(&name)).map(|c| (c * 255.0) as u8);
                let corner = (TILE_RADIUS as f64 * k).round() as i32;
                parts.extend(self.paint.rounded(rect.size, corner, color, scale).element(renderer, rect.loc, scale, alpha).map(ShellElement::Memory));
            }
        }
        parts
    }

    /// The lifted icon under the finger with "고정 해제" over it while letting go would unpin it,
    /// and an app just dropped off the dock.
    fn dock_lifted_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let now = self.frame;
        let mut elements = Vec::new();
        if let Some((item, center, size)) = self.dock.ghost.clone() {
            elements.extend(self.dock_icon(renderer, &item, center, size.value(now), scale, 1.0));
        }
        let lifted = self.dock.touch.as_ref().and_then(|t| match &t.target {
            Target::Drag(drag) => Some((drag.item.clone(), t.last + drag.grab, drag.unpinning.value(now))),
            _ => None,
        });
        let Some((item, corner, unpinning)) = lifted else { return elements };
        let center = corner + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
        let k = self.dock_size(&item.key, now);
        let alpha = unpinning.clamp(0.0, 1.0) as f32;
        if alpha > 0.0 {
            let label = self.paint.label("고정 해제", HINT_FONT, WHITE, scale);
            let size = label.size + (2 * MENU_PAD + 8, 2 * MENU_PAD).into();
            let pill = Point::from(((center.x - size.w as f64 / 2.0).round() as i32, (center.y - TILE as f64 * k / 2.0).round() as i32 - MENU_GAP - size.h));
            elements.extend(label.element(renderer, pill + Point::from((MENU_PAD + 4, MENU_PAD)), scale, alpha).map(ShellElement::Memory));
            elements.extend(self.paint.rounded(size, size.h / 2, MENU_BG, scale).element(renderer, pill, scale, alpha).map(ShellElement::Memory));
        }
        elements.extend(self.dock_icon(renderer, &item, center, k, scale, 1.0));
        elements
    }

    /// The open menu: its panel, its title's place, and its rows.
    fn dock_menu(&mut self, layout: &DockLayout) -> Option<(Rectangle<i32, Logical>, Item, Vec<(Rectangle<i32, Logical>, Choice)>)> {
        let key = self.dock.menu.clone()?;
        let view = self.view()?;
        let (tile, item) = layout.tiles.iter().find(|(_, i)| i.key == key)?;
        let mut choices = Vec::new();
        if !item.windows.is_empty() {
            choices.push(Choice::CloseAll);
        }
        choices.push(if item.pinned { Choice::Unpin } else { Choice::Pin });
        let h = 2 * MENU_PAD + MENU_TITLE + choices.len() as i32 * MENU_ROW;
        let x = (tile.loc.x + TILE / 2 - MENU_W / 2).clamp(view.loc.x + MARGIN, view.loc.x + view.size.w - MARGIN - MENU_W);
        let panel = Rectangle::new((x, layout.backdrop.loc.y - MENU_GAP - h).into(), (MENU_W, h).into());
        let rows = choices
            .into_iter()
            .zip(0..)
            .map(|(c, i)| (Rectangle::new((x + MENU_PAD, panel.loc.y + MENU_PAD + MENU_TITLE + i * MENU_ROW).into(), (MENU_W - 2 * MENU_PAD, MENU_ROW).into()), c))
            .collect();
        Some((panel, item.clone(), rows))
    }

    fn dock_menu_elements<R>(&mut self, renderer: &mut R, scale: f64, layout: &DockLayout) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Some((panel, item, rows)) = self.dock_menu(layout) else { return Vec::new() };
        let pressed = match &self.dock.touch {
            Some(DockTouch { target: Target::Menu(Some(c)), axis: None, .. }) => Some(*c),
            _ => None,
        };
        let mut elements = Vec::new();
        let name = self.dock_name(&item);
        let title = self.paint.fit(&name, MENU_FONT, MENU_W - 4 * MENU_PAD);
        let label = self.paint.block(&title, MENU_FONT, DIM, scale, Block { width: 0, lines: 1, bold: true });
        let loc = Point::from((panel.loc.x + 3 * MENU_PAD, panel.loc.y + MENU_PAD + (MENU_TITLE - label.size.h) / 2));
        elements.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
        let mut shades = Vec::new();
        for (row, choice) in rows {
            let text = match choice {
                Choice::CloseAll => "모든 창 닫기",
                Choice::Pin => "독에 고정",
                Choice::Unpin => "고정 해제",
            };
            let label = self.paint.label(text, MENU_FONT, WHITE, scale);
            let loc = Point::from((row.loc.x + 2 * MENU_PAD, row.loc.y + (row.size.h - label.size.h) / 2));
            elements.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
            if pressed == Some(choice) {
                shades.extend(self.paint.rounded(row.size, MENU_RADIUS - MENU_PAD, MENU_PRESSED, scale).element(renderer, row.loc, scale, 1.0).map(ShellElement::Memory));
            }
        }
        elements.extend(shades);
        elements.extend(self.paint.rounded(panel.size, MENU_RADIUS, MENU_BG, scale).element(renderer, panel.loc, scale, 1.0).map(ShellElement::Memory));
        elements
    }

    pub fn dock_tick(&mut self, now: Instant) {
        self.dock_fade_tick(now);
        let omega = self.recognizer.config.spring_omega;
        if let Some((_, size)) = &mut self.dock.press
            && size.settled(now, 0.001)
            && size.target == 1.0
            && self.dock.touch.is_none()
        {
            self.dock.press = None;
        }
        self.dock.scroll.settled(now, crate::motion::SETTLED_PX);
        if !self.dock.scroll.motion.is_moving() && self.dock.touch.is_none() {
            match self.dock_layout() {
                None => {
                    self.dock.scroll = Slide::default();
                    self.dock.menu = None;
                }
                Some(layout) if self.dock.scroll.target > layout.max_scroll => self.dock.scroll.go(layout.max_scroll, 0.0, now, omega),
                Some(_) => {}
            }
        }
        self.dock_autoscroll(now);
        if let Some(Target::Drag(drag)) = self.dock.touch.as_mut().map(|t| &mut t.target) {
            drag.unpinning.settled(now, 0.001);
        }
        if let Some((_, _, size)) = &mut self.dock.ghost
            && size.settled(now, 0.001)
        {
            self.dock.ghost = None;
        }
        if let Some((_, wider)) = &mut self.dock.width {
            wider.tick(now, crate::motion::SETTLED_PX);
        }
        self.dock.shifts.retain(|_, (x, y)| {
            let moving = x.tick(now, crate::motion::SETTLED_PX);
            y.tick(now, crate::motion::SETTLED_PX) || moving
        });
        self.dock_track(now);
    }

    /// Icons whose place changed keep where they are drawn and spring to the new place.
    fn dock_track(&mut self, now: Instant) {
        let omega = self.recognizer.config.spring_omega;
        let Some(layout) = self.dock_layout() else {
            self.dock.placed.clear();
            self.dock.shifts.clear();
            self.dock.width = None;
            self.dock.ghost = None;
            return;
        };
        let mut placed = HashMap::new();
        let separator = layout.separator.map(|r| (r, SEPARATOR_KEY));
        let tiles = layout.tiles.iter().map(|(r, item)| (*r, item.key.as_str()));
        for (rect, key) in tiles.chain(separator) {
            let x = rect.loc.x + layout.scroll;
            if let Some(&old) = self.dock.placed.get(key)
                && old != x
            {
                self.dock.shifts.entry(key.to_owned()).or_default().0.shift((old - x) as f64, now, omega);
            }
            placed.insert(key.to_owned(), x);
        }
        self.dock.shifts.retain(|key, _| placed.contains_key(key));
        self.dock.placed = placed;
        let w = layout.backdrop.size.w;
        match &mut self.dock.width {
            Some((old, wider)) if *old != w => {
                wider.shift((*old - w) as f64, now, omega);
                *old = w;
            }
            Some(_) => {}
            None => self.dock.width = Some((w, Motion::Still)),
        }
    }

    /// While a lifted icon is held near an end of an overflowing row, the row scrolls under it,
    /// faster the closer it is.
    fn dock_autoscroll(&mut self, now: Instant) {
        let Some(DockTouch { last, target: Target::Drag(drag), .. }) = &self.dock.touch else { return };
        let (pos, scrolled_at) = (*last, drag.scrolled_at);
        let Some(layout) = self.dock_layout() else { return };
        let edge = TILE as f64;
        let clip = layout.clip.to_f64();
        let depth = if pos.x < clip.loc.x + edge {
            -(clip.loc.x + edge - pos.x) / edge
        } else if pos.x > clip.loc.x + clip.size.w - edge {
            (pos.x - (clip.loc.x + clip.size.w - edge)) / edge
        } else {
            0.0
        }
        .clamp(-1.0, 1.0);
        let from = self.dock.scroll.value(now);
        let room = if depth < 0.0 { from > 0.0 } else { depth > 0.0 && from < layout.max_scroll };
        let at = room.then_some(now);
        if room {
            let dt = scrolled_at.map_or(0.0, |t| now.duration_since(t).as_secs_f64().min(0.05));
            self.dock.scroll = Slide::at((from + depth * AUTOSCROLL * dt).clamp(0.0, layout.max_scroll));
        }
        if let Some(Target::Drag(drag)) = self.dock.touch.as_mut().map(|t| &mut t.target) {
            drag.scrolled_at = at;
        }
        if room {
            self.dock_drag_to(pos);
        }
    }

    pub fn dock_animating(&self) -> bool {
        let spring = |m: &Motion| matches!(m, Motion::Spring { .. });
        self.dock.press.as_ref().is_some_and(|(_, s)| spring(&s.motion))
            || spring(&self.dock.scroll.motion)
            || !self.dock.shifts.is_empty()
            || self.dock.width.as_ref().is_some_and(|(_, m)| m.is_moving())
            || self.dock.ghost.is_some()
            || self.dock.hide.target != 0.0
            || self.dock.hide.motion.is_moving()
            || self.dock.drag().is_some_and(|d| d.scrolled_at.is_some() || spring(&d.unpinning.motion))
    }

    fn dock_press(&mut self, key: Option<String>, size: f64) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        if let Some(key) = key
            && self.dock.press.as_ref().is_none_or(|(k, _)| *k != key)
        {
            self.dock.press = Some((key, Slide::at(1.0)));
        }
        if let Some((_, slide)) = &mut self.dock.press {
            slide.go(size, 0.0, now, omega);
        }
        self.request_redraw();
    }
}

pub fn app_color(app_id: Option<&str>) -> [f32; 4] {
    let mut h = DefaultHasher::new();
    app_id.hash(&mut h);
    let hue = (h.finish() % 360) as f32 / 60.0;
    let x = 1.0 - (hue % 2.0 - 1.0).abs();
    let (r, g, b) = match hue as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    let (lo, span) = (0.35, 0.5);
    [lo + span * r, lo + span * g, lo + span * b, 1.0]
}

impl Subline {
    /// Touches that start on the dock are the dock's, and so is every touch while its menu is
    /// open; any other touch closes a dock shown over the ribbon and goes on to the app.
    pub fn dock_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return false };
                if self.dock.touch.is_some() {
                    return false;
                }
                let velocity = VelocityTracker::new(self.recognizer.config.velocity_window_us);
                let now = Instant::now();
                let from = self.dock.scroll.value(now);
                if self.dock.menu.is_some()
                    && let Some(layout) = self.dock_layout()
                {
                    let target = match self.dock_menu(&layout) {
                        Some((panel, _, rows)) if panel.to_f64().contains(pos) => {
                            Target::Menu(rows.into_iter().find(|(r, _)| r.to_f64().contains(pos)).map(|(_, c)| c))
                        }
                        _ => {
                            self.dock.menu = None;
                            Target::Menu(None)
                        }
                    };
                    self.dock.touch = Some(DockTouch { slot, start: pos, last: pos, axis: None, from, velocity, target });
                    self.request_redraw();
                    return true;
                }
                self.dock.menu = None;
                let Some(hit) = self.dock_item_at(pos) else {
                    if self.shell.dock && self.shell.view == View::Ribbon {
                        self.shell.dock = false;
                    }
                    return false;
                };
                let gliding = self.dock.scroll.motion.velocity(now).abs() > self.mm(10.0);
                if matches!(self.dock.scroll.motion, Motion::Spring { .. }) {
                    self.dock.scroll.hold(from);
                }
                let target = match hit {
                    Some((_, item)) if !gliding => {
                        self.dock_press(Some(item.key.clone()), PRESSED);
                        let _ = self.loop_handle.insert_source(Timer::from_duration(LONG_PRESS), move |_, _, state| {
                            state.dock_held(now);
                            TimeoutAction::Drop
                        });
                        Target::App { key: item.key, at: now, held: false }
                    }
                    _ => Target::Backdrop,
                };
                self.dock.touch = Some(DockTouch { slot, start: pos, last: pos, axis: None, from, velocity, target });
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.dock.touch.as_ref().is_some_and(|t| t.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.dock.touch.is_some(),
        }
    }

    pub fn dock_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Motion { x, y, .. } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                match &mut self.dock.touch {
                    Some(touch @ DockTouch { target: Target::Drag(_), .. }) => {
                        touch.last = pos;
                        self.dock_drag_to(pos);
                        return;
                    }
                    Some(DockTouch { target: Target::App { key, held: true, .. }, start, .. }) if (pos - *start).x.hypot((pos - *start).y) > threshold => {
                        let (key, start) = (key.clone(), *start);
                        self.dock_lift(&key, start, pos);
                        return;
                    }
                    _ => {}
                }
                let Some(max) = self.dock_layout().map(|l| l.max_scroll) else { return };
                let Some(touch) = &mut self.dock.touch else { return };
                touch.last = pos;
                let d = pos - touch.start;
                let mut released = false;
                if touch.axis.is_none() && d.x.hypot(d.y) > threshold && !matches!(touch.target, Target::App { held: true, .. }) {
                    let axis = if d.x.abs() >= d.y.abs() { Axis::Horizontal } else { Axis::Vertical };
                    touch.axis = Some(axis);
                    released = matches!(touch.target, Target::App { .. });
                    if axis == Axis::Horizontal && max > 0.0 && !matches!(touch.target, Target::Menu(_)) {
                        self.dock.scroll.hold(touch.from);
                    }
                }
                let (axis, from) = (touch.axis, touch.from);
                if axis == Some(Axis::Horizontal) && matches!(self.dock.scroll.motion, Motion::Drag { .. }) {
                    let raw = from - d.x;
                    touch.velocity.push(t_us, raw);
                    let limit = self.view().map_or(0.0, |v| v.size.w as f64 * 0.05);
                    let shown = if raw < 0.0 {
                        -rubber_band(-raw, limit)
                    } else if raw > max {
                        max + rubber_band(raw - max, limit)
                    } else {
                        raw
                    };
                    self.dock.scroll.hold(shown);
                    self.request_redraw();
                }
                if released {
                    self.dock_press(None, 1.0);
                }
                let menu = matches!(self.dock.touch.as_ref().map(|t| &t.target), Some(Target::Menu(_)));
                if axis == Some(Axis::Vertical) && !menu && d.y > 2.0 * threshold {
                    self.dock.touch = None;
                    if self.shell.view == View::Ribbon {
                        self.shell.dock = false;
                    }
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.dock.touch.take() else { return };
                if matches!(self.dock.scroll.motion, Motion::Drag { .. }) {
                    self.dock_scroll_release(touch.velocity.velocity());
                }
                match touch.target {
                    Target::App { key, held: false, .. } if touch.axis.is_none() => {
                        self.dock_press(None, 1.0);
                        self.dock_activate(&key);
                    }
                    Target::App { .. } => self.dock_press(None, 1.0),
                    Target::Menu(Some(choice)) if touch.axis.is_none() => self.dock_choose(choice),
                    Target::Drag(drag) => self.dock_drop(*drag, touch.last, true),
                    _ => {}
                }
                self.request_redraw();
            }
            TouchEvent::Cancel => {
                if let Some(touch) = self.dock.touch.take() {
                    if let Target::Drag(drag) = touch.target {
                        self.dock_drop(*drag, touch.last, false);
                        return;
                    }
                    if matches!(self.dock.scroll.motion, Motion::Drag { .. }) {
                        self.dock_scroll_release(0.0);
                    }
                    self.dock_press(None, 1.0);
                }
            }
            _ => {}
        }
    }

    /// The held app comes out of the row under the finger; its menu closes.
    fn dock_lift(&mut self, key: &str, start: Point<f64, Logical>, pos: Point<f64, Logical>) {
        let Some(layout) = self.dock_layout() else { return };
        let Some((tile, item)) = layout.tiles.iter().find(|(_, i)| i.key == key).cloned() else { return };
        let (mut pinned, mut entry, mut from) = (Vec::new(), None, None);
        let mut seen: Vec<(Option<usize>, String)> = Vec::new();
        for raw in self.settings.dock_pinned.clone() {
            let (app, key) = self.dock_key(&raw);
            if item.same(app, &key) {
                if entry.is_none() {
                    from = Some(pinned.len());
                    entry = Some(raw);
                }
            } else if !seen.iter().any(|(a, k)| same_app((*a, k), (app, &key))) {
                pinned.push(raw);
            }
            seen.push((app, key));
        }
        let now = Instant::now();
        self.dock.scroll = Slide::at(self.dock.scroll.value(now).clamp(0.0, layout.max_scroll));
        self.dock.menu = None;
        let drag = DockDrag {
            entry: entry.unwrap_or_else(|| item.key.clone()),
            item,
            pinned,
            from,
            slot: from,
            grab: tile.loc.to_f64() - start,
            origin: (layout.backdrop.loc.x + PAD) as f64,
            unpinning: Slide::at(0.0),
            scrolled_at: None,
        };
        let Some(touch) = &mut self.dock.touch else { return };
        touch.target = Target::Drag(Box::new(drag));
        touch.last = pos;
        self.dock.placed.remove(key);
        self.dock_press(Some(key.to_owned()), LIFT);
        self.dock_drag_to(pos);
    }

    /// Where the lifted icon would land: among the pinned apps by its center, or unpinned once it
    /// is past them or lifted clear of the dock. Over the overview, held over a tile, a cell or a
    /// column's place it would open its app there instead.
    fn dock_drag_to(&mut self, pos: Point<f64, Logical>) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let Some(layout) = self.dock_layout() else { return };
        let scroll = self.dock.scroll.value(now);
        let Some(Target::Drag(drag)) = self.dock.touch.as_ref().map(|t| &t.target) else { return };
        let corner = pos + drag.grab;
        let out = corner.y < (layout.backdrop.loc.y - TILE) as f64;
        let launchable = drag.item.app.is_some();
        let open = if out && launchable && self.shell.view == View::Overview { self.tile_target(pos, None) } else { None };
        let was_open = self.tiles.dock_target.as_ref().map(|t| t.landing.clone());
        let opening = open.is_some();
        if was_open != open.as_ref().map(|t| t.landing.clone()) && (opening || was_open.is_some()) {
            self.haptic("tick");
        }
        self.tiles.dock_target = open;
        let Some(Target::Drag(drag)) = self.dock.touch.as_mut().map(|t| &mut t.target) else { return };
        let k = ((corner.x - drag.origin + scroll) / (TILE + GAP) as f64).round().max(0.0) as usize;
        let slot = (!out && k <= drag.pinned.len()).then_some(k);
        let (was, unpinning) = (drag.from.is_some() && drag.slot.is_none(), drag.from.is_some() && slot.is_none() && !opening);
        drag.slot = slot;
        if was != unpinning {
            drag.unpinning.go(if unpinning { 1.0 } else { 0.0 }, 0.0, now, omega);
            let key = drag.item.key.clone();
            self.dock_press(Some(key), if unpinning { UNPINNING } else { LIFT });
            self.haptic("tick");
        }
        self.request_redraw();
    }

    /// The lifted icon springs from under the finger into its place, or shrinks away where it was
    /// let go if it left the dock. Cancelled, it goes back where it was.
    fn dock_drop(&mut self, drag: DockDrag, pos: Point<f64, Logical>, commit: bool) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let open = self.tiles.dock_target.take().filter(|_| commit).zip(drag.item.app);
        let slot = if commit && open.is_none() { drag.slot } else { drag.from };
        if slot != drag.from {
            self.dock_pin(drag.outcome(slot));
        }
        if let Some((target, app)) = open {
            tracing::info!(app = drag.item.key, landing = ?target.landing, "dock open at");
            let mut size = Slide::at(self.dock_size(&drag.item.key, now));
            size.go(0.5, 0.0, now, omega);
            let center = pos + drag.grab + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
            self.dock.ghost = Some((drag.item, center, size));
            self.dock.press = None;
            self.tiles_open(app, target.landing);
            self.request_redraw();
            return;
        }
        self.dock_track(now);
        let Some(layout) = self.dock_layout() else {
            self.dock.press = None;
            return;
        };
        let corner = pos + drag.grab;
        let key = drag.item.key.clone();
        match layout.tiles.iter().find(|(_, i)| i.key == key) {
            Some((tile, _)) => {
                let mut x = Motion::Drag { offset: corner.x - tile.loc.x as f64 };
                let mut y = Motion::Drag { offset: corner.y - tile.loc.y as f64 };
                x.release(0.0, now, omega);
                y.release(0.0, now, omega);
                self.dock.shifts.insert(key.clone(), (x, y));
                self.dock_press(Some(key), 1.0);
            }
            None => {
                let mut size = Slide::at(self.dock_size(&key, now));
                size.go(0.5, 0.0, now, omega);
                let center = corner + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
                self.dock.ghost = Some((drag.item, center, size));
                self.dock.press = None;
            }
        }
        self.request_redraw();
    }

    fn dock_scroll_release(&mut self, velocity: f64) {
        let Some(max) = self.dock_layout().map(|l| l.max_scroll) else { return };
        let config = &self.recognizer.config;
        let (decel, omega) = (config.projection_decel_s, config.spring_omega);
        let now = Instant::now();
        let current = self.dock.scroll.value(now);
        let target = projected(current, velocity, decel).clamp(0.0, max);
        let inside = (0.0..=max).contains(&current);
        self.dock.scroll.go(target, if inside { velocity } else { 0.0 }, now, omega);
        self.request_redraw();
    }

    fn dock_held(&mut self, at: Instant) {
        let Some(DockTouch { target: Target::App { key, at: since, held }, axis: None, .. }) = &mut self.dock.touch else { return };
        if *since != at {
            return;
        }
        *held = true;
        self.dock.menu = Some(key.clone());
        self.haptic("tick");
        self.request_redraw();
    }

    /// A running app's window comes to the front (its next one, if it is in front already); an
    /// app that is not running is launched.
    fn dock_activate(&mut self, key: &str) {
        let Some(layout) = self.dock_layout() else { return };
        let Some((tile, item)) = layout.tiles.into_iter().find(|(_, i)| i.key == key) else { return };
        if item.windows.is_empty() {
            let Some(app) = item.app else { return };
            tracing::info!(app = item.key, "dock launch");
            if self.shell.view == View::Ribbon {
                self.shell.dock = false;
            }
            self.app_launch(app, Some(tile));
            self.request_redraw();
            return;
        }
        let active = self.ribbon.active_window().cloned();
        let next = active.and_then(|a| item.windows.iter().position(|w| *w == a)).map_or(0, |i| (i + 1) % item.windows.len());
        self.shell.dock = false;
        self.go_to_window(&item.windows[next]);
    }

    fn dock_choose(&mut self, choice: Choice) {
        let Some(key) = self.dock.menu.take() else { return };
        let Some(layout) = self.dock_layout() else { return };
        let Some((_, item)) = layout.tiles.into_iter().find(|(_, i)| i.key == key) else { return };
        let mut pinned = self.settings.dock_pinned.clone();
        match choice {
            Choice::CloseAll => {
                for window in &item.windows {
                    window.toplevel().unwrap().send_close();
                }
                return;
            }
            Choice::Pin => pinned.push(item.key.clone()),
            Choice::Unpin => pinned.retain(|p| {
                let (app, key) = self.dock_key(p);
                !item.same(app, &key)
            }),
        }
        self.dock_pin(pinned);
    }

    fn dock_pin(&mut self, pinned: Vec<String>) {
        tracing::info!(?pinned, "dock pinned");
        self.settings.dock_pinned = pinned.clone();
        if let Err(err) = crate::settings::change(|text| subline_config::edit_dock_pinned(text, &pinned)) {
            tracing::warn!(%err, "dock: the pinned apps are not saved");
        }
        self.request_redraw();
    }
}
