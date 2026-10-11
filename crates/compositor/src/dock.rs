//! The dock: pinned apps, then the running ones, on a rounded panel floating over the bottom.

use std::{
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
/// The panels' color at 92%, premultiplied.
const BACKDROP: [u8; 4] = [30, 33, 38, 235];
const SEPARATOR: (i32, i32) = (2, 32);
const SEPARATOR_COLOR: [u8; 4] = [64, 64, 64, 64];
const DOT: i32 = 5;
const BAR: i32 = 16;
const DOT_GAP: i32 = 2;
const DOT_COLOR: [u8; 4] = [190, 190, 190, 255];
const WHITE: [u8; 4] = [235, 235, 235, 255];
const DIM: [u8; 4] = [170, 170, 170, 255];
const INITIAL_FONT: f32 = 24.0;
const PRESSED: f64 = 0.9;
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
        match (self.app, app) {
            (Some(a), Some(b)) => a == b,
            _ => self.key.eq_ignore_ascii_case(key),
        }
    }
}

struct DockLayout {
    backdrop: Rectangle<i32, Logical>,
    /// Where icons show; past it they are cut off.
    clip: Rectangle<i32, Logical>,
    tiles: Vec<(Rectangle<i32, Logical>, Item)>,
    separator: Option<Rectangle<i32, Logical>>,
    max_scroll: f64,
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
        for pinned in self.settings.dock_pinned.clone() {
            let (app, key) = self.dock_key(&pinned);
            if !items.iter().any(|i| i.same(app, &key)) {
                items.push(Item { key, app, windows: Vec::new(), pinned: true, focused: false });
            }
        }
        let active = self.ribbon.active_window().cloned();
        let windows: Vec<Window> = self.ribbon.windows().cloned().collect();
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
        if !(self.shell.dock || rising.is_some()) || self.shell.view == View::Home {
            return None;
        }
        let view = self.view()?;
        let items = self.dock_items();
        let n = items.len() as i32;
        let pinned = items.iter().filter(|i| i.pinned).count() as i32;
        let separated = pinned > 0 && pinned < n;
        let sep_room = if separated { SEPARATOR.0 + GAP } else { 0 };
        let content = n.max(1) * TILE + (n - 1).max(0) * GAP + sep_room;
        let inner = content.min(view.size.w - 2 * MARGIN - 2 * PAD);
        let max_scroll = (content - inner).max(0) as f64;
        let size = (inner + 2 * PAD, TILE + 2 * PAD);
        let hidden = ((1.0 - rising.unwrap_or(1.0)) * (MARGIN + size.1) as f64) as i32;
        let origin = (view.loc.x + (view.size.w - size.0) / 2, view.loc.y + view.size.h - MARGIN - size.1 + hidden);
        let backdrop = Rectangle::new(origin.into(), size.into());
        let clip = Rectangle::new((origin.0 + PAD / 2, origin.1).into(), (size.0 - PAD, size.1).into());
        let left = origin.0 + PAD - self.dock.scroll.value(Instant::now()).round() as i32;
        let x = |i: i32| left + i * (TILE + GAP) + if separated && i >= pinned { sep_room } else { 0 };
        let separator = separated.then(|| Rectangle::new((x(pinned) - sep_room, origin.1 + PAD + (TILE - SEPARATOR.1) / 2).into(), SEPARATOR.into()));
        let tiles = items.into_iter().zip(0..).map(|(item, i)| (Rectangle::new((x(i), origin.1 + PAD).into(), (TILE, TILE).into()), item)).collect();
        Some(DockLayout { backdrop, clip, tiles, separator, max_scroll })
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
        let mut elements = self.dock_menu_elements(renderer, scale, &layout);
        let px = (TILE as f64 * scale).round() as u32;
        let radius = (TILE_RADIUS as f64 * scale).round() as u32;
        let mut parts = Vec::new();
        for (tile, item) in &layout.tiles {
            let k = match &self.dock.press {
                Some((key, size)) if *key == item.key => size.value(now),
                _ => 1.0,
            };
            let side = (TILE as f64 * k).round() as i32;
            let rect = Rectangle::<i32, Logical>::new(tile.loc + Point::from(((TILE - side) / 2, (TILE - side) / 2)), (side, side).into());
            if !item.windows.is_empty() {
                let w = if item.focused { BAR } else { DOT };
                let mark = Rectangle::<i32, Logical>::new((tile.loc.x + (TILE - w) / 2, tile.loc.y + TILE + DOT_GAP).into(), (w, DOT).into());
                let color = if item.focused { WHITE } else { DOT_COLOR };
                parts.extend(self.paint.rounded(mark.size, DOT / 2, color, scale).element(renderer, mark.loc, scale, 1.0).map(ShellElement::Memory));
            }
            let icon = self.dock_icon_name(item);
            match icon.as_deref().map(|name| self.icons.rounded(name, px, radius)) {
                Some(Lookup::Ready(icon)) => parts.extend(icon.element(renderer, rect, scale, 1.0).map(ShellElement::Memory)),
                _ => {
                    let name = self.dock_name(item);
                    let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    let label = self.paint.label(&initial, INITIAL_FONT, WHITE, scale);
                    let loc = rect.loc + Point::from(((side - label.size.w) / 2, (side - label.size.h) / 2));
                    parts.extend(label.element(renderer, loc, scale, 1.0).map(ShellElement::Memory));
                    let color = app_color(Some(&name)).map(|c| (c * 255.0) as u8);
                    let corner = (TILE_RADIUS as f64 * k).round() as i32;
                    parts.extend(self.paint.rounded(rect.size, corner, color, scale).element(renderer, rect.loc, scale, 1.0).map(ShellElement::Memory));
                }
            }
        }
        if let Some(line) = layout.separator {
            parts.extend(self.paint.rounded(line.size, 1, SEPARATOR_COLOR, scale).element(renderer, line.loc, scale, 1.0).map(ShellElement::Memory));
        }
        elements.extend(crate::notify::cropped(parts, layout.clip.to_physical_precise_round(scale), scale));
        let backdrop = self.paint.rounded(layout.backdrop.size, RADIUS, BACKDROP, scale);
        elements.extend(backdrop.element(renderer, layout.backdrop.loc, scale, 1.0).map(ShellElement::Memory));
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
    }

    pub fn dock_animating(&self) -> bool {
        self.dock.press.as_ref().is_some_and(|(_, s)| matches!(s.motion, Motion::Spring { .. })) || matches!(self.dock.scroll.motion, Motion::Spring { .. })
    }

    fn dock_press(&mut self, key: Option<String>, pressed: bool) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        if let Some(key) = key
            && self.dock.press.as_ref().is_none_or(|(k, _)| *k != key)
        {
            self.dock.press = Some((key, Slide::at(1.0)));
        }
        if let Some((_, size)) = &mut self.dock.press {
            size.go(if pressed { PRESSED } else { 1.0 }, 0.0, now, omega);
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
                        self.dock_press(Some(item.key.clone()), true);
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
                    self.dock_press(None, false);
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
                        self.dock_press(None, false);
                        self.dock_activate(&key);
                    }
                    Target::App { .. } => self.dock_press(None, false),
                    Target::Menu(Some(choice)) if touch.axis.is_none() => self.dock_choose(choice),
                    _ => {}
                }
                self.request_redraw();
            }
            TouchEvent::Cancel => {
                if self.dock.touch.take().is_some() {
                    if matches!(self.dock.scroll.motion, Motion::Drag { .. }) {
                        self.dock_scroll_release(0.0);
                    }
                    self.dock_press(None, false);
                }
            }
            _ => {}
        }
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
        self.ribbon.focus_window(&item.windows[next]);
        self.set_view(View::Ribbon);
        self.shell.dock = false;
        self.relayout();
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
        tracing::info!(?pinned, "dock pinned");
        self.settings.dock_pinned = pinned.clone();
        if let Err(err) = crate::settings::change(|text| subline_config::edit_dock_pinned(text, &pinned)) {
            tracing::warn!(%err, "dock: the pinned apps are not saved");
        }
        self.request_redraw();
    }
}
