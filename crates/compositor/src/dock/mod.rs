//! The dock: pinned apps, then the running ones, then the drawers no edge opens, on a rounded
//! panel floating over the bottom.

mod draw;
mod hints;
mod layout;
mod touch;

use layout::DockLayout;

use std::{collections::HashMap, rc::Rc, time::Instant};

use smithay::{
    backend::renderer::element::solid::SolidColorBuffer,
    desktop::Window,
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::{Axis, TouchEvent};
use subline_ipc::View;

use crate::theme::{SPACE_L, SPACE_M};
use crate::{
    displays::Desk,
    home::Home,
    motion::{Motion, Reveal, Scroller, Slide},
    render::ShellElement,
    scene::Scene,
    state::Subline,
    surfaces::{Cx, Draw, Fx, Here, Memo},
    touch::{LongPress, TouchTrack},
};

const TILE: i32 = 52;

/// A rectangle for IPC: x, y, width and height from the display's corner.
type IpcRect = [i32; 4];

/// From the screen's bottom to the dock's: its margin, or the bottom edge's band where that is
/// taller, so that what shows as the dock is the dock's to touch.
fn lift(band: i32) -> i32 {
    SPACE_L.max(band)
}

/// From the screen's bottom to the dock's top.
pub fn height(band: i32) -> i32 {
    lift(band) + TILE + 2 * SPACE_M
}

const DROP_KEY: &str = "\0drop";
const PRESSED: f64 = 0.9;
/// How far into a cell move, as a share of the screen, the dock is gone.
const FADE_SPAN: f64 = 0.15;
/// Against the spring's own: out quickly, back in gently.
const FADE_OUT: f64 = 2.0;
const FADE_IN: f64 = 0.6;

#[derive(Default)]
pub struct Dock {
    touch: Option<DockTouch>,
    /// Logical px the row is scrolled left by.
    scroll: Scroller,
    /// The pressed (or last pressed) app and its icon's size, 1 at rest.
    press: Option<(String, Slide)>,
    menu: Option<AppMenu>,
    menu_fade: crate::draw::MenuFade<String>,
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

struct AppMenu {
    key: String,
    page: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Choice {
    Window(u64),
    NextPage(usize),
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
    pub target: &'a mut Option<crate::tiles::DropTarget>,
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
        Self::go_to(cx, &item.windows[next]);
    }

    fn go_to(cx: &mut Cx, window: &Window) {
        cx.fx.push(Fx::DockShown(false));
        cx.fx.push(Fx::GoToWindow(window.clone()));
    }

    fn choose(&mut self, cx: &mut Cx, scene: &Scene, kit: &mut DockKit, choice: Choice) {
        let Some(mut menu) = self.menu.take() else {
            return;
        };
        let Some(layout) = self.layout(cx, scene, kit) else {
            return;
        };
        let Some((_, item)) = layout
            .tiles
            .iter()
            .find(|(_, i)| i.key == menu.key)
            .cloned()
        else {
            return;
        };
        let mut pinned = kit.pinned.clone();
        match choice {
            Choice::Window(id) => {
                if let Some(window) = item
                    .windows
                    .iter()
                    .find(|w| crate::state::window_id(w) == id)
                {
                    Self::go_to(cx, window);
                }
                return;
            }
            Choice::NextPage(page) => {
                menu.page = page;
                self.menu = Some(menu);
                return;
            }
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
        let (keyboard, keyboard_up, edge) = (
            self.osk.reveal(self.frame),
            self.osk.is_up(),
            self.gestures.edge,
        );
        let pinned = self.settings.dock_pinned.clone();
        let windows: Vec<Window> = self.all_windows().cloned().collect();
        let drawers = self.drawers_listed();
        self.parts(here, |p| {
            let Desk {
                dock,
                tiles,
                shell,
                scene: scenery,
                ..
            } = &mut *p.desk;
            let scene = Scene::of(&p.cx, shell, scenery, p.drag, p.space, p.dialogs);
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
            gestures,
            space,
            dialogs,
            ..
        } = self;
        let Desk {
            dock,
            shell,
            scene: scenery,
            ..
        } = &mut *displays.list[here.display].desk;
        let scene = Scene::new(
            &here,
            stamp,
            grids.get(here.grid),
            settings,
            gestures.drag,
            shell,
            scenery,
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

    /// The dock at hand's place to drop a lifted tile, on screen.
    pub fn dock_drop_place(&mut self) -> Option<Rectangle<f64, Logical>> {
        let here = self.here_at_hand()?;
        self.with_dock(&here, |dock, cx, scene, kit, _, _| {
            Some(dock.layout(cx, scene, kit)?.drop?.0.to_f64())
        })
    }

    /// For IPC: where the dock at hand shows each drawer it lists, from 0, and the place to drop
    /// a lifted tile, from the display's corner.
    pub fn dock_drawers_state(&mut self) -> (Vec<(usize, IpcRect)>, Option<IpcRect>) {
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
        match self.gestures.edge {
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

    /// A press on display `output`'s dock held long enough.
    fn dock_held(&mut self, output: &smithay::output::Output, press: LongPress) {
        let Some(here) = self.displays.index(output).and_then(|i| self.here(i)) else {
            return;
        };
        self.parts(&here, |p| p.desk.dock.held(&mut p.cx, press));
    }
}
