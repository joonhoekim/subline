//! The dock: pinned apps, then the running ones, then the drawers no edge opens, on a rounded
//! panel floating over the bottom.

use std::{collections::HashMap, rc::Rc, time::Instant};

use smithay::{
    backend::renderer::element::{
        Kind,
        solid::{SolidColorBuffer, SolidColorRenderElement},
    },
    desktop::Window,
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::{Axis, TouchEvent};
use subline_i18n::tr;
use subline_ipc::View;

use crate::look::{Role, role, role_f32};
use crate::{
    displays::Desk,
    draw::{self, Initial, MENU_GAP, MENU_PAD, MENU_W, app_tile_color},
    home::Home,
    motion::{Motion, Reveal, Scroller, Slide},
    overview::Scene,
    render::ShellElement,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here, Memo},
    touch::{LongPress, TouchTrack},
};
use crate::{
    look::pal,
    theme::{LONG_PRESS, RADIUS_LARGE, RADIUS_SMALL},
};

const TILE: i32 = 52;
const GAP: i32 = 12;
const PAD: i32 = 12;
const MARGIN: i32 = 16;

/// From the screen's bottom to the dock's: its margin, or the bottom edge's band where that is
/// taller, so that what shows as the dock is the dock's to touch.
fn lift(band: i32) -> i32 {
    MARGIN.max(band)
}

/// From the screen's bottom to the dock's top.
pub fn height(band: i32) -> i32 {
    lift(band) + TILE + 2 * PAD
}
const SEPARATOR: (i32, i32) = (2, 32);
/// The separator's place among the icons' places; no app_id has a NUL in it.
const SEPARATOR_KEY: &str = "\0separator";
/// The line before the drawers, a drawer's icon (its number follows) and the place to drop a
/// lifted tile, among the icons' places.
const DRAWERS_KEY: &str = "\0drawers";
const DRAWER_KEY: &str = "\0drawer";
const DROP_KEY: &str = "\0drop";
/// A drawer's mark on an icon: a drawer's front, and the handle in its middle.
const MARK: (i32, i32) = (22, 14);
const MARK_HANDLE: (i32, i32) = (8, 2);
const MARK_OUT: i32 = 3;
/// How much of the place to drop a lifted tile shows, and with the finger over the dock.
const DROP_ALPHA: f32 = 0.25;
const DROP_LIT: f32 = 0.6;
const DOT: i32 = 5;
const BAR: i32 = 16;
const DOT_GAP: i32 = 2;
const INITIAL_FONT: f32 = 24.0;
const PRESSED: f64 = 0.9;
const LIFT: f64 = 1.1;
const UNPINNING: f64 = 0.75;
/// Logical px/s at the very ends of an overflowing row while an icon is held there.
const AUTOSCROLL: f64 = 360.0;
const HINT_FONT: f32 = 14.0;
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
    /// Logical px the row is scrolled left by.
    scroll: Scroller,
    /// The pressed (or last pressed) app and its icon's size, 1 at rest.
    press: Option<(String, Slide)>,
    menu: Option<String>,
    menu_fade: draw::MenuFade<String>,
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
    hide: Reveal,
    /// 1 up over the cell view, 0 away; held by a pull from the bottom edge.
    shown: Reveal,
    layout: Memo<(), Option<Rc<DockLayout>>>,
}

impl Dock {
    fn drag(&self) -> Option<&DockDrag> {
        match &self.touch {
            Some(DockTouch {
                target: Target::Drag(drag),
                ..
            }) => Some(drag),
            _ => None,
        }
    }
}

struct DockTouch {
    track: TouchTrack,
    from: f64,
    target: Target,
}

enum Target {
    Backdrop,
    App {
        key: String,
        press: LongPress,
        held: bool,
    },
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
    /// Brought from home: away from the pinned apps it stays where it was, never unpinned.
    keep: bool,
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
    TakeOut,
    Close,
}

/// One app in the dock, keyed by its desktop file id when it has one, else by its app_id.
#[derive(Clone)]
struct Item {
    key: String,
    app: Option<usize>,
    windows: Vec<Window>,
    pinned: bool,
    focused: bool,
    /// Not an app but a drawer's window: the drawer, from 0, and its app's key.
    drawer: Option<(usize, String)>,
}

impl Item {
    fn same(&self, app: Option<usize>, key: &str) -> bool {
        self.drawer.is_none() && same_app((self.app, &self.key), (app, key))
    }

    /// The key of the app it is drawn as.
    fn app_key(&self) -> &str {
        self.drawer.as_ref().map_or(&self.key, |(_, key)| key)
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
    /// The lines after the pinned apps and before the drawers, by their keys.
    separators: Vec<(Rectangle<i32, Logical>, &'static str)>,
    /// Where a lifted tile is dropped to go into a drawer, and whether the finger is over the dock.
    drop: Option<(Rectangle<i32, Logical>, bool)>,
    max_scroll: f64,
    scroll: i32,
    alpha: f32,
}

const HANDLE: (i32, i32) = (120, 5);
const HANDLE_GAP: i32 = 8;
const KEYBOARD_HINT: (i32, i32) = (5, 72);
// Premultiplied alpha; grey, white is too bright.

/// What the dock reads besides its display's scene, and the overview's place a held icon would
/// open its app at, which the tiles draw.
pub struct DockKit<'a> {
    /// The installed apps, which the dock's icons are keyed and named by.
    pub home: &'a mut Home,
    /// Every window of every grid.
    pub windows: Vec<Window>,
    /// The drawers listed, from 0, each with its window.
    pub drawers: Vec<(usize, Window)>,
    /// The finger holding a window's tile up.
    pub lifted: Option<Point<f64, Logical>>,
    /// The pinned apps, as changed by this dock until the settings are written.
    pub pinned: Vec<String>,
    /// How far the on-screen keyboard is up this frame, and whether it is up.
    pub keyboard: f64,
    pub keyboard_up: bool,
    /// A pull from an edge under way.
    pub edge: Option<crate::gesture::EdgePull>,
    pub target: &'a mut Option<crate::tiles::Target>,
}

/// The app a desktop file id or an app_id belongs to, and its key in the dock.
fn dock_key(home: &mut Home, id: &str) -> (Option<usize>, String) {
    let app = if id.is_empty() { None } else { home.find(id) };
    let key = app
        .and_then(|i| home.app(i))
        .map_or_else(|| id.to_owned(), |a| a.id.clone());
    (app, key)
}

/// The pinned entries but `item`'s, one per app; `item`'s own entry and its place among them.
fn others_pinned(kit: &mut DockKit, item: &Item) -> (Vec<String>, Option<String>, Option<usize>) {
    let (mut pinned, mut entry, mut from) = (Vec::new(), None, None);
    let mut seen: Vec<(Option<usize>, String)> = Vec::new();
    for raw in kit.pinned.clone() {
        let (app, key) = dock_key(kit.home, &raw);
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
    (pinned, entry, from)
}

/// How far a pull from the bottom edge has raised a dock not shown yet, 0..1.
fn rising(cx: &Cx, scene: &Scene, kit: &DockKit) -> Option<f64> {
    match kit.edge {
        Some(crate::gesture::EdgePull {
            action: subline_gesture::EdgeAction::DockHome,
            progress,
            ..
        }) if !scene.dock => Some(raised(cx.config, progress)),
        _ => None,
    }
}

/// How far a pull to the dock and home of `progress` raises the dock: all the way where its
/// stage settles.
fn raised(config: &subline_gesture::Config, progress: f64) -> f64 {
    subline_gesture::Ladder::dock_home(config)
        .depth(progress * config.screen_mm.1)
        .min(1.0)
}

/// A cell move under way, outside the overview: whether a finger has it, and how far it is
/// from rest as a share of the screen.
pub fn cell_move(scene: &Scene, now: Instant) -> Option<(bool, f64)> {
    if scene.view == View::Overview {
        return None;
    }
    let moving: Vec<_> = [
        (&scene.motion.0, scene.extent(Axis::Horizontal)),
        (&scene.motion.1, scene.extent(Axis::Vertical)),
    ]
    .into_iter()
    .filter(|(m, _)| m.is_moving())
    .collect();
    if moving.is_empty() {
        return None;
    }
    let held = moving.iter().any(|(m, _)| matches!(m, Motion::Drag { .. }));
    Some((
        held,
        moving
            .iter()
            .map(|(m, extent)| m.value(now).abs() / extent)
            .fold(0.0, f64::max),
    ))
}

impl Dock {
    /// Pinned apps in their order, then running apps not pinned in tile order, then the drawers.
    fn items(&self, scene: &Scene, kit: &mut DockKit) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        let pinned = match self.drag() {
            Some(drag) => drag.outcome(drag.slot),
            None => kit.pinned.clone(),
        };
        for pinned in pinned {
            let (app, key) = dock_key(kit.home, &pinned);
            if !items.iter().any(|i| i.same(app, &key)) {
                items.push(Item {
                    key,
                    app,
                    windows: Vec::new(),
                    pinned: true,
                    focused: false,
                    drawer: None,
                });
            }
        }
        let active = scene.layout.active_window().cloned();
        for window in kit.windows.clone() {
            let app_id = crate::state::window_app_id(&window).unwrap_or_default();
            let (app, key) = dock_key(kit.home, &app_id);
            let focused = active.as_ref() == Some(&window);
            match items.iter_mut().find(|i| i.same(app, &key)) {
                Some(item) => {
                    item.windows.push(window);
                    item.focused |= focused;
                }
                None => items.push(Item {
                    key,
                    app,
                    windows: vec![window],
                    pinned: false,
                    focused,
                    drawer: None,
                }),
            }
        }
        for (i, window) in kit.drawers.clone() {
            let app_id = crate::state::window_app_id(&window).unwrap_or_default();
            let (app, key) = dock_key(kit.home, &app_id);
            items.push(Item {
                key: format!("{DRAWER_KEY}{i}"),
                app,
                windows: vec![window],
                pinned: false,
                focused: false,
                drawer: Some((i, key)),
            });
        }
        items
    }

    /// Where the dock and its icons are this frame.
    fn layout(&self, cx: &Cx, scene: &Scene, kit: &mut DockKit) -> Option<Rc<DockLayout>> {
        if let Some(layout) = self.layout.get(cx.stamp, &()) {
            return layout;
        }
        let layout = self.layout_now(cx, scene, kit).map(Rc::new);
        self.layout.put(cx.stamp, (), layout)
    }

    fn layout_now(&self, cx: &Cx, scene: &Scene, kit: &mut DockKit) -> Option<DockLayout> {
        if !cx.settings.flag("shell.dock") {
            return None;
        }
        let rising = rising(cx, scene, kit);
        let up = rising.unwrap_or_else(|| self.shown.value(cx.frame).clamp(0.0, 1.0));
        // Home always has it, put away behind the keyboard while that is up.
        let keyboard = kit.keyboard.clamp(0.0, 1.0);
        let slots = crate::home::slots_in(
            scene.layout,
            scene.viewport,
            scene.overview_zoom(),
            scene.camera,
            scene.motion,
            cx.frame,
        );
        let home = slots
            .into_iter()
            .find(|s| s.active)
            .map_or(0.0, |s| s.alpha * (1.0 - keyboard));
        let home = if home > 0.01 { home } else { 0.0 };
        if rising.is_none() && up < crate::motion::SETTLED && home == 0.0 {
            return None;
        }
        let shown = up.max(home);
        let fade = self.fade(scene, cx.frame);
        let view = cx.viewport;
        let items = self.items(scene, kit);
        // An app brought from home finds an empty dock to land on.
        let drop = kit.lifted.filter(|_| scene.view == View::Overview);
        if items.is_empty() && self.drag().is_none() && drop.is_none() {
            return None;
        }
        let apps = items.iter().filter(|i| i.drawer.is_none()).count() as i32;
        let n = items.len() as i32 + drop.is_some() as i32;
        let pinned = items.iter().filter(|i| i.pinned).count() as i32;
        let (separated, drawers) = (pinned > 0 && pinned < apps, apps > 0 && apps < n);
        let room = |on: bool| if on { SEPARATOR.0 + GAP } else { 0 };
        let content = n.max(1) * TILE + (n - 1).max(0) * GAP + room(separated) + room(drawers);
        let inner = content.min(view.size.w - 2 * MARGIN - 2 * PAD);
        let max_scroll = (content - inner).max(0) as f64;
        let size = (inner + 2 * PAD, TILE + 2 * PAD);
        let lift = lift(cx.band);
        let hidden = ((1.0 - shown) * (lift + size.1) as f64 + (1.0 - fade) * RISE) as i32;
        let origin = (
            view.loc.x + (view.size.w - size.0) / 2,
            view.loc.y + view.size.h - lift - size.1 + hidden,
        );
        let backdrop = Rectangle::new(origin.into(), size.into());
        let clip = Rectangle::new(
            (origin.0 + PAD / 2, origin.1).into(),
            (size.0 - PAD, size.1).into(),
        );
        let scroll = self.scroll.value(cx.frame).round() as i32;
        let left = origin.0 + PAD - scroll;
        let x = |i: i32| {
            left + i * (TILE + GAP) + room(separated && i >= pinned) + room(drawers && i >= apps)
        };
        let separators = [
            (separated, pinned, SEPARATOR_KEY),
            (drawers, apps, DRAWERS_KEY),
        ]
        .into_iter()
        .filter(|(on, ..)| *on)
        .map(|(_, i, key)| {
            (
                Rectangle::new(
                    (x(i) - room(true), origin.1 + PAD + (TILE - SEPARATOR.1) / 2).into(),
                    SEPARATOR.into(),
                ),
                key,
            )
        })
        .collect();
        let drop = drop.map(|pos| {
            (
                Rectangle::new((x(n - 1), origin.1 + PAD).into(), (TILE, TILE).into()),
                backdrop.to_f64().contains(pos),
            )
        });
        let lifted = self.drag().map(|d| d.item.key.clone());
        let tiles = items
            .into_iter()
            .zip(0..)
            .filter(|(item, _)| lifted.as_ref() != Some(&item.key))
            .map(|(item, i)| {
                (
                    Rectangle::new((x(i), origin.1 + PAD).into(), (TILE, TILE).into()),
                    item,
                )
            })
            .collect();
        Some(DockLayout {
            backdrop,
            clip,
            tiles,
            separators,
            drop,
            max_scroll,
            scroll,
            alpha: fade as f32,
        })
    }

    /// How much of the dock shows: it fades out as the cells move, with the finger that moves
    /// them, and back in once they are still.
    pub fn fade(&self, scene: &Scene, now: Instant) -> f64 {
        match cell_move(scene, now) {
            Some((true, share)) => 1.0 - (share / FADE_SPAN).min(1.0),
            _ => 1.0 - self.hide.value(now).clamp(0.0, 1.0),
        }
    }

    pub fn fade_tick(&mut self, scene: &Scene, now: Instant, omega: f64) {
        let cells = cell_move(scene, now);
        let hide = &mut self.hide;
        match cells {
            Some((true, share)) => *hide = Reveal::held((share / FADE_SPAN).min(1.0)),
            Some((false, _)) if hide.target() != 1.0 => hide.aim(true, now, omega * FADE_OUT),
            None if hide.target() != 0.0 || hide.is_held() => hide.aim(false, now, omega * FADE_IN),
            _ => {}
        }
        hide.settled(now, crate::motion::SETTLED);
    }

    /// `Some` on the dock: the app under `pos`, if any.
    fn item_at(
        &self,
        cx: &Cx,
        scene: &Scene,
        kit: &mut DockKit,
        pos: Point<f64, Logical>,
    ) -> Option<Option<(Rectangle<i32, Logical>, Item)>> {
        let layout = self.layout(cx, scene, kit)?;
        if !layout.backdrop.to_f64().contains(pos) {
            return None;
        }
        let clip = layout.clip.to_f64();
        Some(
            layout
                .tiles
                .iter()
                .find(|(r, _)| {
                    let hit = Rectangle::<i32, Logical>::new(
                        (r.loc.x - GAP / 2, layout.backdrop.loc.y).into(),
                        (TILE + GAP, layout.backdrop.size.h).into(),
                    );
                    hit.to_f64().contains(pos) && clip.contains(pos)
                })
                .cloned(),
        )
    }

    /// Over the dock or its open menu: a press there is the dock's.
    pub fn covers(
        &self,
        cx: &Cx,
        scene: &Scene,
        kit: &mut DockKit,
        pos: Point<f64, Logical>,
    ) -> bool {
        self.menu.is_some() || self.item_at(cx, scene, kit, pos).is_some()
    }

    /// The wheel over the dock: an overflowing row goes along, within its ends.
    pub fn wheel(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        delta: Point<f64, Logical>,
    ) {
        let Some(max) = self
            .layout(cx, scene, kit)
            .map(|l| l.max_scroll)
            .filter(|m| *m > 0.0)
        else {
            return;
        };
        let by = if delta.x != 0.0 { delta.x } else { delta.y };
        let target = (self.scroll.slide.target + by).clamp(0.0, max);
        self.scroll
            .slide
            .aim(target, Instant::now(), cx.config.spring_omega);
        cx.redraw();
    }

    /// The right button on an icon opens its menu, as holding it does; elsewhere it closes one.
    pub fn secondary(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        pos: Point<f64, Logical>,
    ) {
        self.menu = match self.item_at(cx, scene, kit, pos) {
            Some(Some((_, item))) if self.menu.as_ref() != Some(&item.key) => Some(item.key),
            _ => None,
        };
        cx.redraw();
    }

    /// A visual cue only: the bottom-edge gesture works along the whole edge.
    pub fn handle_element(
        &mut self,
        cx: &Cx,
        scene: &Scene,
        edge: bool,
        scale: f64,
    ) -> Option<SolidColorRenderElement> {
        if !cx.settings.flag("hints.handle") || scene.view != View::Cell || scene.dock || edge {
            return None;
        }
        let view = cx.viewport;
        let loc = (
            view.loc.x + (view.size.w - HANDLE.0) / 2,
            view.loc.y + view.size.h - HANDLE_GAP - HANDLE.1,
        );
        let buffer = self
            .handle
            .get_or_insert_with(|| SolidColorBuffer::new(HANDLE, role_f32(Role::DockHandle)));
        let loc: Point<i32, Logical> = loc.into();
        Some(SolidColorRenderElement::from_buffer(
            buffer,
            loc.to_physical_precise_round(scale),
            scale,
            1.0,
            Kind::Unspecified,
        ))
    }

    pub fn keyboard_hint_element(
        &mut self,
        cx: &Cx,
        scene: &Scene,
        keyboard_up: bool,
        edge: bool,
        scale: f64,
    ) -> Option<SolidColorRenderElement> {
        if !cx.settings.flag("hints.keyboard") || scene.view != View::Cell || keyboard_up || edge {
            return None;
        }
        let zone = subline_gesture::EdgeZone::RIGHT_BOTTOM;
        if cx.config.action_of(zone) != Some(subline_gesture::EdgeAction::Keyboard) {
            return None;
        }
        let view = cx.viewport;
        let (from, to) = cx.config.zones.span(zone);
        let zone_top = view.loc.y + (view.size.h as f64 * from) as i32;
        let zone_h = (view.size.h as f64 * (to - from)) as i32;
        let loc: Point<i32, Logical> = (
            view.loc.x + view.size.w - HANDLE_GAP - KEYBOARD_HINT.0,
            zone_top + (zone_h - KEYBOARD_HINT.1) / 2,
        )
            .into();
        let buffer = self.keyboard_hint.get_or_insert_with(|| {
            SolidColorBuffer::new(KEYBOARD_HINT, role_f32(Role::DockHandle))
        });
        Some(SolidColorRenderElement::from_buffer(
            buffer,
            loc.to_physical_precise_round(scale),
            scale,
            1.0,
            Kind::Unspecified,
        ))
    }

    pub fn render<R>(
        &mut self,
        cx: &Cx,
        scene: &Scene,
        kit: &mut DockKit,
        draw: &mut Draw<R>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Some(layout) = self.layout(cx, scene, kit) else {
            return Vec::new();
        };
        let now = cx.frame;
        let mut elements = self.lifted_elements(kit.home, draw, now);
        elements.extend(self.menu_elements(cx, kit.home, draw, &layout));
        let Draw {
            renderer,
            paint,
            icons,
            scale,
        } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let mut parts = Vec::new();
        for (tile, item) in &layout.tiles {
            let k = self.size(&item.key, now);
            let (dx, dy) = self
                .shifts
                .get(&item.key)
                .map_or((0.0, 0.0), |(x, y)| (x.value(now), y.value(now)));
            let tile = Rectangle::new(
                tile.loc + Point::from((dx.round() as i32, dy.round() as i32)),
                tile.size,
            );
            if item.drawer.is_some() {
                let corner =
                    tile.loc + Point::from((TILE - MARK.0 + MARK_OUT, TILE - MARK.1 + MARK_OUT));
                parts.extend(drawer_mark(paint, renderer, corner, scale, layout.alpha));
            } else if !item.windows.is_empty() {
                let w = if item.focused && !crate::parts::toggle_dot() {
                    BAR
                } else {
                    DOT
                };
                let mark = Rectangle::<i32, Logical>::new(
                    (tile.loc.x + (TILE - w) / 2, tile.loc.y + TILE + DOT_GAP).into(),
                    (w, DOT).into(),
                );
                let color = match (item.focused, crate::parts::toggle_dot()) {
                    (true, _) => pal().white,
                    (false, true) => pal().muted,
                    (false, false) => role(Role::DockDot),
                };
                parts.extend(paint.rounded(mark.size, DOT / 2, color, scale).shell(
                    renderer,
                    mark.loc,
                    scale,
                    layout.alpha,
                ));
            }
            let center = tile.to_f64().loc + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
            parts.extend(icon(
                kit.home,
                &mut Draw {
                    renderer: &mut *renderer,
                    paint: &mut **paint,
                    icons: &mut **icons,
                    scale,
                },
                item,
                center,
                k,
                layout.alpha,
            ));
        }
        for (line, key) in &layout.separators {
            let dx = self
                .shifts
                .get(*key)
                .map_or(0, |(x, _)| x.value(now).round() as i32);
            let line = Rectangle::new(line.loc + Point::from((dx, 0)), line.size);
            parts.extend(
                paint
                    .rounded(line.size, 1, role(Role::DockSeparator), scale)
                    .shell(renderer, line.loc, scale, layout.alpha),
            );
        }
        if let Some((place, lit)) = layout.drop {
            let dx = self
                .shifts
                .get(DROP_KEY)
                .map_or(0, |(x, _)| x.value(now).round() as i32);
            let place = Rectangle::new(place.loc + Point::from((dx, 0)), place.size);
            let mark = place.loc + Point::from(((TILE - MARK.0) / 2, (TILE - MARK.1) / 2));
            parts.extend(drawer_mark(paint, renderer, mark, scale, layout.alpha));
            let alpha = if lit { DROP_LIT } else { DROP_ALPHA } * layout.alpha;
            parts.extend(
                paint
                    .rounded(
                        place.size,
                        crate::parts::radius(RADIUS_SMALL),
                        pal().white,
                        scale,
                    )
                    .shell(renderer, place.loc, scale, alpha),
            );
        }
        let wider = self
            .width
            .as_ref()
            .map_or(0, |(_, m)| m.value(now).round() as i32);
        let widen = |r: Rectangle<i32, Logical>| {
            Rectangle::<i32, Logical>::new(
                (r.loc.x - wider / 2, r.loc.y).into(),
                (r.size.w + wider, r.size.h).into(),
            )
        };
        let (clip, backdrop) = (widen(layout.clip), widen(layout.backdrop));
        elements.extend(crate::draw::cropped(
            parts,
            clip.to_physical_precise_round(scale),
            scale,
        ));
        let looked = crate::parts::outlined();
        let outline = looked || cx.settings.choice("dock.backdrop") == "outline";
        let fill = match (looked, outline) {
            (true, _) => pal().osd_bg,
            (false, true) => role(Role::DockBackdrop),
            (false, false) => role(Role::DockBackdropLight),
        };
        let radius = crate::parts::radius(RADIUS_LARGE);
        let mut plain: Vec<ShellElement<R>> = paint
            .rounded(backdrop.size, radius, fill, scale)
            .shell(renderer, backdrop.loc, scale, layout.alpha)
            .into_iter()
            .collect();
        if outline {
            let e = if looked { crate::parts::edge() } else { 1 };
            let ring = Rectangle::<i32, Logical>::new(
                (backdrop.loc.x - e, backdrop.loc.y - e).into(),
                (backdrop.size.w + 2 * e, backdrop.size.h + 2 * e).into(),
            );
            let edge = paint.rounded(
                ring.size,
                radius + e,
                if looked {
                    pal().edge
                } else {
                    role(Role::DockOutline)
                },
                scale,
            );
            plain.extend(edge.shell(renderer, ring.loc, scale, layout.alpha));
        }
        elements.extend(crate::parts::glassed(
            backdrop,
            radius,
            fill,
            scale,
            layout.alpha,
            plain,
        ));
        elements
    }

    fn size(&self, key: &str, now: Instant) -> f64 {
        match &self.press {
            Some((pressed, size)) if pressed == key => size.value(now),
            _ => 1.0,
        }
    }

    /// The lifted icon under the finger with "Unpin" over it while letting go would unpin it,
    /// and an app just dropped off the dock.
    fn lifted_elements<R>(
        &self,
        home: &mut Home,
        draw: &mut Draw<R>,
        now: Instant,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let mut elements = Vec::new();
        if let Some((item, center, size)) = self.ghost.clone() {
            elements.extend(icon(home, draw, &item, center, size.value(now), 1.0));
        }
        let lifted = self.touch.as_ref().and_then(|t| match &t.target {
            Target::Drag(drag) => Some((
                drag.item.clone(),
                t.track.last + drag.grab,
                drag.unpinning.value(now),
            )),
            _ => None,
        });
        let Some((item, corner, unpinning)) = lifted else {
            return elements;
        };
        let center = corner + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
        let k = self.size(&item.key, now);
        let alpha = unpinning.clamp(0.0, 1.0) as f32;
        if alpha > 0.0 {
            let Draw {
                renderer,
                paint,
                scale,
                ..
            } = draw;
            let (renderer, scale) = (&mut **renderer, *scale);
            let text = &tr!("dock-unpin");
            let size = paint.label(text, HINT_FONT, pal().white, scale).size
                + (2 * MENU_PAD + 8, 2 * MENU_PAD).into();
            let pill = Point::from((
                (center.x - size.w as f64 / 2.0).round() as i32,
                (center.y - TILE as f64 * k / 2.0).round() as i32 - MENU_GAP - size.h,
            ));
            elements.extend(draw::pill(
                paint,
                renderer,
                text,
                HINT_FONT,
                pal().white,
                pal().panel_bg,
                Rectangle::new(pill, size),
                scale,
                alpha,
            ));
        }
        elements.extend(icon(home, draw, &item, center, k, 1.0));
        elements
    }

    /// The open menu: its panel, its title's place, and its rows.
    fn menu(
        &self,
        cx: &Cx,
        layout: &DockLayout,
    ) -> Option<(
        Rectangle<i32, Logical>,
        Item,
        Vec<(Rectangle<i32, Logical>, Choice)>,
    )> {
        let key = self.menu.clone()?;
        let view = cx.viewport;
        let (tile, item) = layout.tiles.iter().find(|(_, i)| i.key == key)?;
        let mut choices = Vec::new();
        if item.drawer.is_some() {
            choices.extend([Choice::TakeOut, Choice::Close]);
        } else {
            if !item.windows.is_empty() {
                choices.push(Choice::CloseAll);
            }
            choices.push(if item.pinned {
                Choice::Unpin
            } else {
                Choice::Pin
            });
        }
        let x = (tile.loc.x + TILE / 2 - MENU_W / 2).clamp(
            view.loc.x + MARGIN,
            view.loc.x + view.size.w - MARGIN - MENU_W,
        );
        let (panel, rows) = draw::menu_place(x, layout.backdrop.loc.y, choices.len(), true);
        Some((panel, item.clone(), rows.into_iter().zip(choices).collect()))
    }

    fn menu_elements<R>(
        &mut self,
        cx: &Cx,
        home: &mut Home,
        draw: &mut Draw<R>,
        layout: &DockLayout,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let open = self
            .menu(cx, layout)
            .map(|(panel, item, rows)| self.menu_drawn(home, layout, panel, item, rows));
        let Some((menu, t)) = self
            .menu_fade
            .follow(open, cx.frame, cx.config.spring_omega)
        else {
            return Vec::new();
        };
        draw::menu(
            draw.paint,
            &mut *draw.renderer,
            menu,
            t,
            cx.settings.number("gesture.menu_grow"),
            draw.scale,
        )
    }

    /// The open menu as drawn, keyed by its app, growing from the app's icon.
    fn menu_drawn(
        &self,
        home: &mut Home,
        layout: &DockLayout,
        panel: Rectangle<i32, Logical>,
        item: Item,
        rows: Vec<(Rectangle<i32, Logical>, Choice)>,
    ) -> (String, draw::Menu) {
        let pressed = match &self.touch {
            Some(DockTouch {
                target: Target::Menu(Some(c)),
                track: TouchTrack { axis: None, .. },
                ..
            }) => Some(*c),
            _ => None,
        };
        let title = item
            .drawer
            .as_ref()
            .and_then(|_| crate::state::window_title(item.windows.first()?))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| name(home, &item));
        let pressed = pressed.and_then(|p| rows.iter().position(|(_, c)| *c == p));
        let x = layout
            .tiles
            .iter()
            .find(|(_, i)| i.key == item.key)
            .map_or(panel.loc.x + panel.size.w / 2, |(r, _)| {
                r.loc.x + r.size.w / 2
            });
        let from = Point::from((x, panel.loc.y + panel.size.h));
        let rows: Vec<_> = rows
            .into_iter()
            .map(|(row, choice)| {
                let text = match choice {
                    Choice::CloseAll => tr!("dock-close-all"),
                    Choice::Pin => tr!("dock-pin"),
                    Choice::Unpin => tr!("dock-unpin"),
                    Choice::TakeOut => tr!("dock-drawer-take-out"),
                    Choice::Close => tr!("dock-drawer-close"),
                };
                (row, text)
            })
            .collect();
        (
            item.key,
            draw::Menu {
                panel,
                title,
                rows,
                marks: Vec::new(),
                pressed,
                from,
            },
        )
    }

    pub fn tick(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, now: Instant) {
        let omega = cx.config.spring_omega;
        self.fade_tick(scene, now, omega);
        match rising(cx, scene, kit) {
            Some(rising) => self.shown.hold(rising),
            None if self.shown.is_held() => self.shown.go(scene.dock, 0.0, now, omega),
            None if self.shown.is_open() != scene.dock => self.shown.aim(scene.dock, now, omega),
            None => {}
        }
        // It is drawn at whole logical pixels of its height.
        self.shown
            .settled(now, crate::motion::SETTLED_PX / height(cx.band) as f64);
        if self.menu.is_none() {
            self.menu_fade.close(now, omega);
        }
        self.menu_fade.tick(now);
        if let Some((_, size)) = &mut self.press
            && size.settled(now, crate::motion::SETTLED)
            && size.target == 1.0
            && self.touch.is_none()
        {
            self.press = None;
        }
        self.scroll.slide.settled(now, crate::motion::SETTLED_PX);
        if !self.scroll.slide.motion.is_moving() && self.touch.is_none() {
            match self.layout(cx, scene, kit) {
                None => {
                    self.scroll = Scroller::default();
                    self.menu = None;
                }
                Some(layout) if self.scroll.slide.target > layout.max_scroll => {
                    self.scroll.slide.go(layout.max_scroll, 0.0, now, omega)
                }
                Some(_) => {}
            }
        }
        self.autoscroll(cx, scene, kit, now);
        if let Some(Target::Drag(drag)) = self.touch.as_mut().map(|t| &mut t.target) {
            drag.unpinning.settled(now, crate::motion::SETTLED);
        }
        if let Some((_, _, size)) = &mut self.ghost
            && size.settled(now, crate::motion::SETTLED)
        {
            self.ghost = None;
        }
        if let Some((_, wider)) = &mut self.width {
            wider.tick(now, crate::motion::SETTLED_PX);
        }
        self.shifts.retain(|_, (x, y)| {
            let moving = x.tick(now, crate::motion::SETTLED_PX);
            y.tick(now, crate::motion::SETTLED_PX) || moving
        });
        self.track(cx, scene, kit, now);
    }

    /// Icons whose place changed keep where they are drawn and spring to the new place.
    fn track(&mut self, cx: &Cx, scene: &Scene, kit: &mut DockKit, now: Instant) {
        let omega = cx.config.spring_omega;
        let Some(layout) = self.layout(cx, scene, kit) else {
            self.placed.clear();
            self.shifts.clear();
            self.width = None;
            self.ghost = None;
            return;
        };
        let mut placed = HashMap::new();
        let tiles = layout.tiles.iter().map(|(r, item)| (*r, item.key.as_str()));
        let drop = layout.drop.map(|(r, _)| (r, DROP_KEY));
        for (rect, key) in tiles.chain(layout.separators.iter().copied()).chain(drop) {
            let x = rect.loc.x + layout.scroll;
            if let Some(&old) = self.placed.get(key)
                && old != x
            {
                self.shifts.entry(key.to_owned()).or_default().0.shift(
                    (old - x) as f64,
                    now,
                    omega,
                );
            }
            placed.insert(key.to_owned(), x);
        }
        self.shifts.retain(|key, _| placed.contains_key(key));
        self.placed = placed;
        let w = layout.backdrop.size.w;
        match &mut self.width {
            Some((old, wider)) if *old != w => {
                wider.shift((*old - w) as f64, now, omega);
                *old = w;
            }
            Some(_) => {}
            None => self.width = Some((w, Motion::Still)),
        }
    }

    /// While a lifted icon is held near an end of an overflowing row, the row scrolls under it,
    /// faster the closer it is.
    fn autoscroll(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, now: Instant) {
        let Some(DockTouch {
            track: TouchTrack { last, .. },
            target: Target::Drag(drag),
            ..
        }) = &self.touch
        else {
            return;
        };
        let (pos, scrolled_at) = (*last, drag.scrolled_at);
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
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
        let from = self.scroll.value(now);
        let room = if depth < 0.0 {
            from > 0.0
        } else {
            depth > 0.0 && from < layout.max_scroll
        };
        let at = room.then_some(now);
        if room {
            let dt = scrolled_at.map_or(0.0, |t| now.duration_since(t).as_secs_f64().min(0.05));
            self.scroll.slide =
                Slide::at((from + depth * AUTOSCROLL * dt).clamp(0.0, layout.max_scroll));
        }
        if let Some(Target::Drag(drag)) = self.touch.as_mut().map(|t| &mut t.target) {
            drag.scrolled_at = at;
        }
        if room {
            self.drag_to(cx, scene, kit, pos);
        }
    }

    /// `shown`: the shell has the dock up, which it springs to on the next tick.
    pub fn animating(&self, shown: bool) -> bool {
        let spring = |m: &Motion| matches!(m, Motion::Spring { .. });
        self.press.as_ref().is_some_and(|(_, s)| spring(&s.motion))
            || self.scroll.slide.is_springing()
            || !self.shifts.is_empty()
            || self.width.as_ref().is_some_and(|(_, m)| m.is_moving())
            || self.ghost.is_some()
            || self.hide.target() != 0.0
            || self.hide.is_moving()
            || self.shown.is_moving()
            || (self.shown.is_open() != shown && !self.shown.is_held())
            || self.menu_fade.is_moving()
            || self
                .drag()
                .is_some_and(|d| d.scrolled_at.is_some() || spring(&d.unpinning.motion))
    }

    fn press(&mut self, cx: &mut Cx, key: Option<String>, size: f64) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        if let Some(key) = key
            && self.press.as_ref().is_none_or(|(k, _)| *k != key)
        {
            self.press = Some((key, Slide::at(1.0)));
        }
        if let Some((_, slide)) = &mut self.press {
            slide.go(size, 0.0, now, omega);
        }
        cx.redraw();
    }

    /// Touches that start on the dock are the dock's, and so is every touch while its menu is
    /// open; any other touch closes a dock shown over the cell view and goes on to the app.
    pub fn claims(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        event: TouchEvent,
    ) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let pos = cx.at(x, y);
                if self.touch.is_some() {
                    return false;
                }
                let track = TouchTrack::new(slot, pos, cx.config.velocity_window_us);
                let now = Instant::now();
                let from = self.scroll.value(now);
                if self.menu.is_some()
                    && let Some(layout) = self.layout(cx, scene, kit)
                {
                    let target = match self.menu(cx, &layout) {
                        Some((panel, _, rows)) if panel.to_f64().contains(pos) => Target::Menu(
                            rows.into_iter()
                                .find(|(r, _)| r.to_f64().contains(pos))
                                .map(|(_, c)| c),
                        ),
                        _ => {
                            self.menu = None;
                            Target::Menu(None)
                        }
                    };
                    self.touch = Some(DockTouch {
                        track,
                        from,
                        target,
                    });
                    cx.redraw();
                    return true;
                }
                self.menu = None;
                let Some(hit) = self.item_at(cx, scene, kit, pos) else {
                    if scene.dock && scene.view == View::Cell {
                        cx.fx.push(Fx::DockShown(false));
                    }
                    return false;
                };
                let gliding = cx.mm(10.0);
                let (from, gliding) = self.scroll.grab(now, gliding);
                let target = match hit {
                    Some((_, item)) if !gliding => {
                        self.press(cx, Some(item.key.clone()), PRESSED);
                        let press = LongPress::arm(
                            cx.loop_handle,
                            LONG_PRESS,
                            cx.output.clone(),
                            |state, press, output| state.dock_held(&output, press),
                        );
                        Target::App {
                            key: item.key,
                            press,
                            held: false,
                        }
                    }
                    _ => Target::Backdrop,
                };
                self.touch = Some(DockTouch {
                    track,
                    from,
                    target,
                });
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => {
                self.touch.as_ref().is_some_and(|t| t.track.slot == slot)
            }
            TouchEvent::Frame | TouchEvent::Cancel => self.touch.is_some(),
        }
    }

    pub fn touch(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        t_us: u64,
        event: TouchEvent,
    ) {
        match event {
            TouchEvent::Motion { x, y, .. } => {
                let pos = cx.at(x, y);
                let threshold = cx.mm(cx.config.move_threshold_mm);
                match &mut self.touch {
                    Some(
                        touch @ DockTouch {
                            target: Target::Drag(_),
                            ..
                        },
                    ) => {
                        touch.track.last = pos;
                        self.drag_to(cx, scene, kit, pos);
                        return;
                    }
                    Some(DockTouch {
                        target:
                            Target::App {
                                key, held: true, ..
                            },
                        track,
                        ..
                    }) => {
                        track.last = pos;
                        if track.past(threshold) {
                            let (key, start) = (key.clone(), track.start);
                            self.lift(cx, scene, kit, &key, start, pos);
                            return;
                        }
                    }
                    _ => {}
                }
                let Some(max) = self.layout(cx, scene, kit).map(|l| l.max_scroll) else {
                    return;
                };
                let give = cx.viewport.size.w as f64 * crate::theme::DOCK_GIVE;
                let Some(touch) = &mut self.touch else { return };
                touch.track.last = pos;
                let d = touch.track.moved();
                let mut released = false;
                let held = matches!(touch.target, Target::App { held: true, .. });
                if !held && let Some(axis) = touch.track.lock_axis(threshold, Axis::Horizontal) {
                    released = matches!(touch.target, Target::App { .. });
                    if axis == Axis::Horizontal
                        && max > 0.0
                        && !matches!(touch.target, Target::Menu(_))
                    {
                        self.scroll.slide.hold(touch.from);
                    }
                }
                let (axis, from) = (touch.track.axis, touch.from);
                if axis == Some(Axis::Horizontal) && self.scroll.slide.is_held() {
                    let raw = from - d.x;
                    touch.track.velocity.push(t_us, raw);
                    self.scroll.fit(0.0, max, give).drag(raw);
                    cx.redraw();
                }
                if released {
                    self.press(cx, None, 1.0);
                }
                let menu = matches!(
                    self.touch.as_ref().map(|t| &t.target),
                    Some(Target::Menu(_))
                );
                if axis == Some(Axis::Vertical) && !menu && d.y > 2.0 * threshold {
                    self.touch = None;
                    if scene.view == View::Cell {
                        cx.fx.push(Fx::DockShown(false));
                    }
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.touch.take() else {
                    return;
                };
                if self.scroll.slide.is_held() {
                    self.scroll_release(cx, scene, kit, touch.track.velocity.velocity());
                }
                match touch.target {
                    Target::App {
                        key, held: false, ..
                    } if touch.track.axis.is_none() => {
                        self.press(cx, None, 1.0);
                        self.activate(cx, scene, kit, &key);
                    }
                    Target::App { .. } => self.press(cx, None, 1.0),
                    Target::Menu(Some(choice)) if touch.track.axis.is_none() => {
                        self.choose(cx, scene, kit, choice)
                    }
                    Target::Drag(drag) => self.drop(cx, scene, kit, *drag, touch.track.last, true),
                    _ => {}
                }
                cx.redraw();
            }
            TouchEvent::Cancel => {
                if let Some(touch) = self.touch.take() {
                    if let Target::Drag(drag) = touch.target {
                        self.drop(cx, scene, kit, *drag, touch.track.last, false);
                        return;
                    }
                    if self.scroll.slide.is_held() {
                        self.scroll_release(cx, scene, kit, 0.0);
                    }
                    self.press(cx, None, 1.0);
                }
            }
            _ => {}
        }
    }

    /// The held app comes out of the row under the finger; its menu closes.
    fn lift(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        key: &str,
        start: Point<f64, Logical>,
        pos: Point<f64, Logical>,
    ) {
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
        let Some((tile, item)) = layout.tiles.iter().find(|(_, i)| i.key == key).cloned() else {
            return;
        };
        if item.drawer.is_some() {
            return;
        }
        let (pinned, entry, from) = others_pinned(kit, &item);
        let now = Instant::now();
        self.scroll.slide = Slide::at(self.scroll.value(now).clamp(0.0, layout.max_scroll));
        self.menu = None;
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
            keep: false,
        };
        let Some(touch) = &mut self.touch else { return };
        touch.target = Target::Drag(Box::new(drag));
        touch.track.last = pos;
        self.placed.remove(key);
        self.press(cx, Some(key.to_owned()), LIFT);
        self.drag_to(cx, scene, kit, pos);
    }

    /// Home's app `app` held and moved comes here as if lifted from the row, the finger's
    /// `track` with it, `grab` from the finger to its corner: let go among the pinned apps it is
    /// pinned there. False when there is no dock to take it.
    fn adopt(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        track: TouchTrack,
        app: usize,
        grab: Point<f64, Logical>,
    ) -> bool {
        let Some(key) = kit.home.app(app).map(|a| a.id.clone()) else {
            return false;
        };
        let item = Item {
            key: key.clone(),
            app: Some(app),
            windows: Vec::new(),
            pinned: false,
            focused: false,
            drawer: None,
        };
        let (pinned, entry, from) = others_pinned(kit, &item);
        let drag = DockDrag {
            entry: entry.unwrap_or_else(|| key.clone()),
            item,
            slot: Some(from.unwrap_or(pinned.len())),
            pinned,
            from,
            grab,
            origin: 0.0,
            unpinning: Slide::at(0.0),
            scrolled_at: None,
            keep: true,
        };
        let now = Instant::now();
        let pos = track.last;
        self.menu = None;
        self.touch = Some(DockTouch {
            track,
            from: self.scroll.value(now),
            target: Target::Drag(Box::new(drag)),
        });
        // The row's start with the app in it, as it is wherever it lands.
        let Some(layout) = self.layout_now(cx, scene, kit) else {
            self.touch = None;
            return false;
        };
        if let Some(Target::Drag(drag)) = self.touch.as_mut().map(|t| &mut t.target) {
            drag.origin = (layout.backdrop.loc.x + PAD) as f64;
            drag.slot = drag.from;
        }
        self.press(cx, Some(key), LIFT);
        self.drag_to(cx, scene, kit, pos);
        true
    }

    /// Where the lifted icon would land: among the pinned apps by its center, or unpinned once it
    /// is past them or lifted clear of the dock. Over the overview, held over a tile or a cell it would
    /// open its app there instead.
    fn drag_to(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, pos: Point<f64, Logical>) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
        let scroll = self.scroll.value(now);
        let Some(Target::Drag(drag)) = self.touch.as_ref().map(|t| &t.target) else {
            return;
        };
        let corner = pos + drag.grab;
        let out = corner.y < (layout.backdrop.loc.y - TILE) as f64;
        let launchable = drag.item.app.is_some();
        let open = if out && launchable && scene.view == View::Overview {
            scene.tile_target(pos, None, || None)
        } else {
            None
        };
        let was_open = kit.target.as_ref().map(|t| t.landing.clone());
        let opening = open.is_some();
        if was_open != open.as_ref().map(|t| t.landing.clone()) && (opening || was_open.is_some()) {
            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tick));
        }
        *kit.target = open;
        let Some(Target::Drag(drag)) = self.touch.as_mut().map(|t| &mut t.target) else {
            return;
        };
        let k = ((corner.x - drag.origin + scroll) / (TILE + GAP) as f64)
            .round()
            .max(0.0) as usize;
        let slot = (!out && k <= drag.pinned.len())
            .then_some(k)
            .or(if drag.keep { drag.from } else { None });
        let (was, unpinning) = (
            drag.from.is_some() && drag.slot.is_none(),
            drag.from.is_some() && slot.is_none() && !opening,
        );
        drag.slot = slot;
        if was != unpinning {
            drag.unpinning
                .go(if unpinning { 1.0 } else { 0.0 }, 0.0, now, omega);
            let key = drag.item.key.clone();
            self.press(cx, Some(key), if unpinning { UNPINNING } else { LIFT });
            cx.fx.push(Fx::Cue(crate::feedback::Cue::Tick));
        }
        cx.redraw();
    }

    /// The lifted icon springs from under the finger into its place, or shrinks away where it was
    /// let go if it left the dock. Cancelled, it goes back where it was.
    fn drop(
        &mut self,
        cx: &mut Cx,
        scene: &Scene,
        kit: &mut DockKit,
        drag: DockDrag,
        pos: Point<f64, Logical>,
        commit: bool,
    ) {
        let (now, omega) = (Instant::now(), cx.config.spring_omega);
        let open = kit.target.take().filter(|_| commit).zip(drag.item.app);
        let slot = if commit && open.is_none() {
            drag.slot
        } else {
            drag.from
        };
        if slot != drag.from {
            self.pin(cx, kit, drag.outcome(slot));
        }
        if let Some((target, app)) = open {
            tracing::info!(app = drag.item.key, landing = ?target.landing, "dock open at");
            let mut size = Slide::at(self.size(&drag.item.key, now));
            size.go(0.5, 0.0, now, omega);
            let center = pos + drag.grab + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
            self.ghost = Some((drag.item, center, size));
            self.press = None;
            let middle = target.preview.loc + target.preview.size.downscale(2.0).to_point();
            cx.fx.push(Fx::OpenAt(
                app,
                target.landing,
                Rectangle::new(middle.to_i32_round(), (1, 1).into()),
            ));
            cx.redraw();
            return;
        }
        self.track(cx, scene, kit, now);
        let Some(layout) = self.layout(cx, scene, kit) else {
            self.press = None;
            return;
        };
        let corner = pos + drag.grab;
        let key = drag.item.key.clone();
        match layout.tiles.iter().find(|(_, i)| i.key == key) {
            Some((tile, _)) => {
                let mut x = Motion::Drag {
                    offset: corner.x - tile.loc.x as f64,
                };
                let mut y = Motion::Drag {
                    offset: corner.y - tile.loc.y as f64,
                };
                x.release(0.0, now, omega);
                y.release(0.0, now, omega);
                self.shifts.insert(key.clone(), (x, y));
                self.press(cx, Some(key), 1.0);
            }
            None => {
                let mut size = Slide::at(self.size(&key, now));
                size.go(0.5, 0.0, now, omega);
                let center = corner + Point::from((TILE as f64 / 2.0, TILE as f64 / 2.0));
                self.ghost = Some((drag.item, center, size));
                self.press = None;
            }
        }
        cx.redraw();
    }

    fn scroll_release(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, velocity: f64) {
        let Some(max) = self.layout(cx, scene, kit).map(|l| l.max_scroll) else {
            return;
        };
        let give = self.scroll.give;
        self.scroll
            .fit(0.0, max, give)
            .release(velocity, Instant::now(), cx.config);
        cx.redraw();
    }

    /// A press held long enough opens the app's menu.
    pub fn held(&mut self, cx: &mut Cx, press: LongPress) {
        let Some(DockTouch {
            target:
                Target::App {
                    key,
                    press: since,
                    held,
                },
            track: TouchTrack { axis: None, .. },
            ..
        }) = &mut self.touch
        else {
            return;
        };
        if *since != press {
            return;
        }
        *held = true;
        self.menu = Some(key.clone());
        cx.fx.push(Fx::Cue(crate::feedback::Cue::Tick));
        cx.redraw();
    }

    /// A running app's window comes to the front (its next one, if it is in front already); an
    /// app that is not running is launched; a drawer comes out, or goes away if it is out here.
    fn activate(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, key: &str) {
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
        let Some((tile, item)) = layout.tiles.iter().find(|(_, i)| i.key == key).cloned() else {
            return;
        };
        if let Some((drawer, _)) = item.drawer {
            cx.fx.push(Fx::DockShown(false));
            cx.fx.push(Fx::Drawer(drawer));
            return;
        }
        if item.windows.is_empty() {
            let Some(app) = item.app else { return };
            tracing::info!(app = item.key, "dock launch");
            if scene.view == View::Cell {
                cx.fx.push(Fx::DockShown(false));
            }
            cx.fx.push(Fx::Launch(app, Some(tile)));
            cx.redraw();
            return;
        }
        let active = scene.layout.active_window().cloned();
        let next = active
            .and_then(|a| item.windows.iter().position(|w| *w == a))
            .map_or(0, |i| (i + 1) % item.windows.len());
        cx.fx.push(Fx::DockShown(false));
        cx.fx.push(Fx::GoToWindow(item.windows[next].clone()));
    }

    fn choose(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, choice: Choice) {
        let Some(key) = self.menu.take() else { return };
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
        let Some((_, item)) = layout.tiles.iter().find(|(_, i)| i.key == key).cloned() else {
            return;
        };
        let mut pinned = kit.pinned.clone();
        match choice {
            Choice::CloseAll | Choice::Close => {
                for window in &item.windows {
                    window.toplevel().unwrap().send_close();
                }
                return;
            }
            Choice::TakeOut => {
                if let Some((drawer, _)) = item.drawer {
                    cx.fx.push(Fx::DockShown(false));
                    cx.fx.push(Fx::DrawerTakeOut(drawer));
                }
                return;
            }
            Choice::Pin => pinned.push(item.key.clone()),
            Choice::Unpin => pinned.retain(|p| {
                let (app, key) = dock_key(kit.home, p);
                !item.same(app, &key)
            }),
        }
        self.pin(cx, kit, pinned);
    }

    fn pin(&mut self, cx: &mut Cx, kit: &mut DockKit, pinned: Vec<String>) {
        kit.pinned = pinned.clone();
        cx.fx.push(Fx::Pin(pinned));
        cx.redraw();
    }
}

/// The app's name as home shows it, else the app_id's last part.
fn name(home: &mut Home, item: &Item) -> String {
    match item.app.and_then(|i| home.app(i)) {
        Some(app) => app.name.clone(),
        None => item
            .app_key()
            .rsplit('.')
            .next()
            .unwrap_or(item.app_key())
            .to_owned(),
    }
}

/// A drawer's front with its handle, its corner at `loc`.
fn drawer_mark<R>(
    paint: &mut crate::text::Paint,
    renderer: &mut R,
    loc: Point<i32, Logical>,
    scale: f64,
    alpha: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let handle = loc + Point::from(((MARK.0 - MARK_HANDLE.0) / 2, (MARK.1 - MARK_HANDLE.1) / 2));
    let mut mark: Vec<ShellElement<R>> = paint
        .rounded(MARK_HANDLE.into(), 1, pal().white, scale)
        .shell(renderer, handle, scale, alpha)
        .into_iter()
        .collect();
    mark.extend(
        paint
            .rounded(MARK.into(), 4, pal().panel_bg, scale)
            .shell(renderer, loc, scale, alpha),
    );
    mark
}

/// The icon (or its initial on the app's color) of size `k` around `center`, fading as it
/// shrinks below the pressed size.
fn icon<R>(
    home: &mut Home,
    draw: &mut Draw<R>,
    item: &Item,
    center: Point<f64, Logical>,
    k: f64,
    fade: f32,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Draw {
        renderer,
        paint,
        icons,
        scale,
    } = draw;
    let scale = *scale;
    let px = (TILE as f64 * scale).round() as u32;
    let radius = (RADIUS_SMALL as f64 * scale).round() as u32;
    let alpha = ((k - 0.5) / (PRESSED - 0.5)).clamp(0.0, 1.0) as f32 * fade;
    let side = (TILE as f64 * k).round() as i32;
    let loc = Point::from((
        (center.x - side as f64 / 2.0).round() as i32,
        (center.y - side as f64 / 2.0).round() as i32,
    ));
    let rect = Rectangle::<i32, Logical>::new(loc, (side, side).into());
    let name = name(home, item);
    let icon = match item.app.and_then(|i| home.app(i)) {
        Some(app) => app.icon.clone(),
        None if item.app_key().is_empty() => None,
        None => Some(icons.name_of(item.app_key())),
    };
    let icon = icon
        .as_deref()
        .and_then(|name| icons.rounded(name, px, radius).ready());
    let corner = (RADIUS_SMALL as f64 * k).round() as i32;
    let initial = Initial {
        name: &name,
        font: INITIAL_FONT,
        tile: Some((app_tile_color(Some(&name)), corner)),
    };
    draw::app_mark(
        paint,
        &mut **renderer,
        icon,
        Some(initial),
        rect,
        scale,
        alpha,
    )
}

/// The dock of a display, for the shell: drawn, ticked, handed fingers.
impl Subline {
    /// `f` with the dock of display `here`, its scene, what else it reads and the drawing tools.
    fn with_dock<T>(
        &mut self,
        here: &Here,
        f: impl FnOnce(
            &mut Dock,
            &mut Cx,
            &Scene,
            &mut DockKit,
            &mut crate::text::Paint,
            &mut crate::icons::Icons,
        ) -> T,
    ) -> T {
        let (keyboard, keyboard_up, edge) =
            (self.osk.reveal(self.frame), self.osk.is_up(), self.edge);
        let pinned = self.settings.dock_pinned.clone();
        let windows: Vec<Window> = self.all_windows().cloned().collect();
        let drawers = self.drawers_listed();
        self.parts(here, |p| {
            let Desk {
                dock,
                tiles,
                shell,
                camera,
                motion,
                cells,
                comings,
                grid_cells,
                overview,
                ..
            } = &mut *p.desk;
            let scene = Scene::new(
                &p.cx,
                p.cx.stamp,
                p.cx.layout,
                p.cx.settings,
                p.drag,
                shell,
                camera,
                motion,
                cells,
                comings,
                grid_cells,
                overview,
                p.space,
                p.dialogs,
            );
            let lifted = tiles.lifted_window_at();
            let mut kit = DockKit {
                home: &mut *p.home,
                windows,
                drawers,
                lifted,
                pinned,
                keyboard,
                keyboard_up,
                edge,
                target: &mut tiles.dock_target,
            };
            f(
                dock,
                &mut p.cx,
                &scene,
                &mut kit,
                &mut *p.paint,
                &mut *p.icons,
            )
        })
    }

    /// How much of the dock at hand shows.
    pub fn dock_fade(&self, now: Instant) -> f64 {
        self.scene()
            .map_or(1.0, |scene| self.desk().dock.fade(&scene, now))
    }

    /// The dock at hand fades with the cells moving.
    pub fn dock_fade_tick(&mut self, now: Instant) {
        let omega = self.recognizer.config.spring_omega;
        let Some(here) = self.here_at_hand() else {
            return;
        };
        let stamp = self.layout_stamp();
        let Subline {
            displays,
            grids,
            settings,
            drag,
            space,
            dialogs,
            ..
        } = self;
        let Desk {
            dock,
            shell,
            camera,
            motion,
            cells,
            comings,
            grid_cells,
            overview,
            ..
        } = &mut *displays.list[here.display].desk;
        let scene = Scene::new(
            &here,
            stamp,
            grids.get(here.grid),
            settings,
            *drag,
            shell,
            camera,
            motion,
            cells,
            comings,
            grid_cells,
            overview,
            space,
            dialogs,
        );
        dock.fade_tick(&scene, now, omega);
    }

    pub fn dock_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        self.with_dock(here, |dock, cx, scene, kit, paint, icons| {
            dock.render(
                cx,
                scene,
                kit,
                &mut Draw {
                    renderer,
                    paint,
                    icons,
                    scale,
                },
            )
        })
    }

    /// The handle and the keyboard's hint along display `here`'s edges.
    pub fn hint_elements(&mut self, here: &Here, scale: f64) -> Vec<SolidColorRenderElement> {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            let edge = kit.edge.is_some();
            let mut hints: Vec<SolidColorRenderElement> = dock
                .handle_element(cx, scene, edge, scale)
                .into_iter()
                .collect();
            hints.extend(dock.keyboard_hint_element(cx, scene, kit.keyboard_up, edge, scale));
            hints
        })
    }

    pub fn dock_claims(&mut self, here: &Here, event: TouchEvent) -> bool {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            dock.claims(cx, scene, kit, event)
        })
    }

    /// The dock at hand shows at `pos`.
    pub fn dock_covers(&mut self, here: &Here, pos: Point<f64, Logical>) -> bool {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            dock.item_at(cx, scene, kit, pos).is_some()
        })
    }

    /// For IPC: where the dock at hand shows each drawer it lists, from 0, and the place to drop
    /// a lifted tile, from the display's corner.
    pub fn dock_drawers_state(&mut self) -> (Vec<(usize, [i32; 4])>, Option<[i32; 4]>) {
        let Some(here) = self.here_at_hand() else {
            return Default::default();
        };
        self.with_dock(&here, |dock, cx, scene, kit, _, _| {
            let Some(layout) = dock.layout(cx, scene, kit) else {
                return Default::default();
            };
            let rect = |r: Rectangle<i32, Logical>| {
                [
                    r.loc.x - cx.viewport.loc.x,
                    r.loc.y - cx.viewport.loc.y,
                    r.size.w,
                    r.size.h,
                ]
            };
            let listed = layout
                .tiles
                .iter()
                .filter_map(|(r, item)| Some((item.drawer.as_ref()?.0, rect(*r))))
                .collect();
            (listed, layout.drop.map(|(r, _)| rect(r)))
        })
    }

    /// A press away from a dock up over the cell view of the display under `at` puts it down, as a
    /// finger's does.
    pub fn dock_away_over_cell_view(&mut self, at: Point<f64, Logical>) {
        let Some(output) = self.output_at(at) else {
            return;
        };
        self.with_display(&output, |s| {
            let shell = &s.desk().shell;
            if shell.dock && shell.view == View::Cell {
                s.desk_mut().shell.dock = false;
                s.request_redraw();
            }
        });
    }

    /// A press there is the dock's: over it or its open menu.
    pub fn dock_takes(&mut self, here: &Here, pos: Point<f64, Logical>) -> bool {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            dock.covers(cx, scene, kit, pos)
        })
    }

    pub fn dock_wheel(&mut self, here: &Here, delta: Point<f64, Logical>) {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            dock.wheel(cx, scene, kit, delta)
        });
    }

    pub fn dock_secondary(&mut self, here: &Here, pos: Point<f64, Logical>) {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            dock.secondary(cx, scene, kit, pos)
        });
    }

    pub fn dock_touch(&mut self, here: &Here, t_us: u64, event: TouchEvent) {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            dock.touch(cx, scene, kit, t_us, event)
        });
    }

    /// How far the dock at hand is up over the cell view.
    pub fn dock_up(&self, now: Instant) -> f64 {
        match self.edge {
            Some(crate::gesture::EdgePull {
                action: subline_gesture::EdgeAction::DockHome,
                progress,
                ..
            }) if !self.desk().shell.dock => raised(&self.recognizer.config, progress),
            _ => self.desk().dock.shown.value(now).clamp(0.0, 1.0),
        }
    }

    /// The pull from the bottom edge let go at `progress`, going at `velocity` (progress/s): a
    /// dock it held goes on to where the shell has it at the finger's speed.
    pub fn dock_release(&mut self, progress: f64, velocity: f64) {
        let config = &self.recognizer.config;
        let velocity = crate::gesture::carried(|p| Some(raised(config, p)), progress, velocity);
        let (now, omega, shown) = (Instant::now(), config.spring_omega, self.desk().shell.dock);
        let dock = &mut self.desk_mut().dock;
        if dock.shown.is_held() {
            dock.shown.go(shown, velocity, now, omega);
        }
    }

    pub fn dock_tick(&mut self, here: &Here, now: Instant) {
        self.with_dock(here, |dock, cx, scene, kit, _, _| {
            dock.tick(cx, scene, kit, now)
        });
    }

    /// A press on display `output`'s dock held long enough.
    /// The dock's pinned apps from now on, written to the settings.
    pub fn dock_pin(&mut self, pinned: Vec<String>) {
        tracing::info!(?pinned, "dock pinned");
        self.settings.dock_pinned = pinned.clone();
        if let Err(err) =
            crate::settings::change(|text| subline_config::edit_dock_pinned(text, &pinned))
        {
            tracing::warn!(%err, "dock: the pinned apps are not saved");
        }
        self.request_redraw();
    }

    /// The finger holding home's app `app` takes it to the dock at hand; false if there is none.
    pub fn dock_adopt(
        &mut self,
        track: TouchTrack,
        app: usize,
        icon: Rectangle<i32, Logical>,
    ) -> bool {
        let Some(here) = self.here_at_hand() else {
            return false;
        };
        // Held where the finger holds it on home, at the dock's size.
        let k = TILE as f64 / icon.size.w.max(1) as f64;
        let grab = (icon.loc.to_f64() - track.start).upscale(k);
        let taken = self.with_dock(&here, |dock, cx, scene, kit, _, _| {
            dock.adopt(cx, scene, kit, track, app, grab)
        });
        if taken {
            self.cue(crate::feedback::Cue::Tick);
        }
        taken
    }

    fn dock_held(&mut self, output: &smithay::output::Output, press: LongPress) {
        let Some(here) = self.displays.index(output).and_then(|i| self.here(i)) else {
            return;
        };
        self.parts(&here, |p| p.desk.dock.held(&mut p.cx, press));
    }
}
