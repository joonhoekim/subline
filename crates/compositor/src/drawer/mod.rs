//! Drawers: places that each hold one window out of the grids. A drawer comes out over
//! a display's windows from one of its edges (an edge zone pulls it, a key or the dock opens
//! it) and goes away again without its app ending. A tile is put into one and taken out again;
//! an empty one out takes the next new window. The shell draws a bar on top of it: the
//! window's title and the buttons that take it out to a tile, maximize it, hide it and close
//! its window.

mod draw;
mod place;
mod touch;

use std::time::Instant;

use smithay::{
    desktop::{Window, WindowSurfaceType},
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{IsAlive, Logical, Point, Rectangle},
};
use subline_config::bind::{Bound, Opens};
use subline_gesture::EdgeZone;
use subline_ipc::View;
use subline_motion::{Reveal, SETTLED_PX, Slide};

pub use place::{Bounds, DrawerEdge, Place};

use crate::state::{Subline, parent_of, window_id};

/// The bar's height and a button's width: the overview's least for a button.
const BAR_MM: f64 = 8.0;
const BUTTON_MM: f64 = 9.0;
/// Between two buttons, so a finger meaning one does not land on the next.
const BUTTON_GAP_MM: f64 = 2.0;
/// How far a drawer is drawn out before it counts as showing.
const SHOWN: f64 = 0.002;
/// How long a drawer that opened something waits for the window: it takes no later one, and
/// does not open the thing again sooner.
const ASKED_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Whose a drawer is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Key {
    /// An edge zone's: the zone's binding says what it opens.
    Zone(EdgeZone),
    /// A key's binding's own, by the binding as written.
    Bound(String),
    /// Nobody's: filled on the spot, and listed in the dock.
    #[default]
    Loose,
}

impl Key {
    /// As the session writes it.
    fn name(&self) -> String {
        match self {
            Key::Zone(zone) => format!("zone:{}", zone.name()),
            Key::Bound(text) => format!("bound:{text}"),
            Key::Loose => String::new(),
        }
    }

    fn named(name: &str) -> Self {
        match (
            name.strip_prefix("zone:").and_then(EdgeZone::from_name),
            name.strip_prefix("bound:"),
        ) {
            (Some(zone), _) => Key::Zone(zone),
            (None, Some(text)) => Key::Bound(text.to_owned()),
            _ => Key::Loose,
        }
    }
}

/// A window drawer `drawer` waits for until `until`.
struct Awaiting {
    drawer: usize,
    by: By,
    until: Instant,
}

enum By {
    /// The last session's window of this app.
    App(String),
    /// The window of what `open` started as process `pid`, which will have id `id`.
    Opened { id: u64, pid: u32 },
}

#[derive(Default)]
pub struct Drawers {
    slots: Vec<Slot>,
    /// The one opened or filled last: what the keys without a number act on.
    recent: Option<usize>,
    /// Keys go to it (a drawer's window), until a press elsewhere or the focus moving.
    pub keys: Option<Window>,
    fingers: Vec<touch::Finger>,
    /// The drawer an edge pull holds, and how far a finger travels to bring it out.
    pull: Option<(usize, f64)>,
    /// The command that opens each kind's default app, once looked up.
    defaults: Vec<(&'static str, Option<String>)>,
    /// The windows drawers await: back from the last session, or opened into them.
    awaited: Vec<Awaiting>,
}

#[derive(Default)]
pub struct Slot {
    key: Key,
    pub window: Option<Window>,
    /// When it last opened what it opens and has no window yet.
    asked: Option<Instant>,
    /// What it is drawn on.
    ground: Option<smithay::backend::renderer::element::solid::SolidColorBuffer>,
    /// The display it is out on, or was out on last.
    output: Option<Output>,
    edge: DrawerEdge,
    /// 0 away, 1 out.
    shown: Reveal,
    maximized: bool,
    /// 0 its own size, 1 maximized.
    full: Slide,
    /// Away: told it is suspended, and out of the space.
    paused: bool,
    /// What the window was last asked for.
    size: Option<(i32, i32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerButton {
    TakeOut,
    Maximize,
    Hide,
    Close,
}

impl DrawerButton {
    /// Left to right: closing the app alone at the bar's start, apart from what handles the
    /// drawer; hiding, done most, in the corner.
    pub const ALL: [DrawerButton; 4] = [
        DrawerButton::Close,
        DrawerButton::TakeOut,
        DrawerButton::Maximize,
        DrawerButton::Hide,
    ];

    pub fn name(self) -> &'static str {
        match self {
            DrawerButton::TakeOut => "take-out",
            DrawerButton::Maximize => "maximize",
            DrawerButton::Hide => "hide",
            DrawerButton::Close => "close",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }
}

/// What of a drawer lies at a point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Bar(Option<DrawerButton>),
    /// Its window, or the empty place for one.
    Body,
}

impl Slot {
    /// Out, or on its way out.
    fn out(&self) -> bool {
        self.shown.is_open() || self.shown.is_held()
    }

    fn showing(&self, now: Instant) -> bool {
        self.output.is_some()
            && (self.out() || self.shown.is_moving() || self.shown.value(now) > SHOWN)
    }

    fn moving(&self) -> bool {
        self.shown.is_held() || self.shown.is_moving() || self.full.motion.is_moving()
    }
}

impl Drawers {
    pub fn windows(&self) -> impl Iterator<Item = &Window> {
        self.slots.iter().filter_map(|s| s.window.as_ref())
    }

    pub fn has(&self, window: &Window) -> bool {
        self.windows().any(|w| w == window)
    }

    pub fn slot_of(&self, window: &Window) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.window.as_ref() == Some(window))
    }

    pub fn slot_is_empty(&self, i: usize) -> bool {
        self.slots[i].window.is_none()
    }

    /// There is a drawer the state lists as `n`.
    pub fn is(&self, n: usize) -> bool {
        (1..=self.slots.len()).contains(&n)
    }

    /// An edge zone's pull holds a drawer.
    pub fn pulling(&self) -> bool {
        self.pull.is_some()
    }

    pub fn animating(&self) -> bool {
        !self.fingers.is_empty() || self.slots.iter().any(Slot::moving)
    }

    /// The drawers that hold a window, by number from 0.
    pub fn held(&self) -> impl Iterator<Item = (usize, &Window)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((i, s.window.as_ref()?)))
    }
}

impl Subline {
    fn drawer_bounds(&self, output: &Output) -> Option<Bounds> {
        let view = self.space.output_geometry(output)?;
        let a = self.insets_of(output).area(view.size.w, view.size.h);
        let mm = self.px_per_mm(output);
        Some(Bounds {
            view: (view.size.w as f64, view.size.h as f64),
            area: subline_geom::Rect::new(a.x as f64, a.y as f64, a.w as f64, a.h as f64),
            place: if self.settings.choice("drawer.place") == "center" {
                Place::Center
            } else {
                Place::Edge
            },
            ratio: self.settings.number("drawer.ratio"),
            min: (mm * self.settings.number("drawer.min_mm")).round(),
            gap: (mm * self.settings.number("drawer.gap_mm")).round(),
            bar: (mm * BAR_MM).round(),
        })
    }

    /// The least the window of drawer `i` draws at.
    fn drawer_least(&self, i: usize) -> (i32, i32) {
        self.drawers.slots[i]
            .window
            .as_ref()
            .map_or((0, 0), |w| crate::pip::limits(w).0)
    }

    /// Where drawer `i` is drawn with its bar, from its display's corner.
    fn drawer_drawn(&self, i: usize, now: Instant) -> Option<Rectangle<f64, Logical>> {
        let slot = &self.drawers.slots[i];
        let bounds = self.drawer_bounds(slot.output.as_ref()?)?;
        let r = bounds.drawn(
            slot.edge,
            slot.shown.value(now).clamp(0.0, 1.0),
            slot.full.value(now).clamp(0.0, 1.0),
            self.drawer_least(i),
        );
        Some(Rectangle::new((r.x, r.y).into(), (r.w, r.h).into()))
    }

    /// As `drawer_drawn`, in the space; and its window's part.
    fn drawer_drawn_in_space(
        &self,
        i: usize,
        now: Instant,
    ) -> Option<(Rectangle<i32, Logical>, Rectangle<i32, Logical>)> {
        let slot = &self.drawers.slots[i];
        let output = slot.output.as_ref()?;
        let view = self.space.output_geometry(output)?;
        let bounds = self.drawer_bounds(output)?;
        let mut rect = self.drawer_drawn(i, now)?.to_i32_round();
        rect.loc += view.loc;
        let bar = bounds.bar as i32;
        let body = Rectangle::new(
            (rect.loc.x, rect.loc.y + bar).into(),
            (rect.size.w, (rect.size.h - bar).max(1)).into(),
        );
        Some((rect, body))
    }

    /// Where drawer `i` rests while out.
    fn drawer_rest(&self, i: usize) -> Option<Rectangle<i32, Logical>> {
        let slot = &self.drawers.slots[i];
        let bounds = self.drawer_bounds(slot.output.as_ref()?)?;
        let r = bounds.rest(slot.edge, slot.maximized, self.drawer_least(i));
        Some(Rectangle::new(
            (r.x.round() as i32, r.y.round() as i32).into(),
            (r.w.round() as i32, r.h.round() as i32).into(),
        ))
    }

    /// The bar's buttons of a drawer lying at `rect`, left to right, each as wide as a finger:
    /// close at its start, the others at its end, the title between.
    fn drawer_buttons(
        &self,
        output: &Output,
        rect: Rectangle<i32, Logical>,
    ) -> Vec<(DrawerButton, Rectangle<i32, Logical>)> {
        let mm = self.px_per_mm(output);
        let (w, gap, bar) = (
            (mm * BUTTON_MM).round() as i32,
            (mm * BUTTON_GAP_MM).round() as i32,
            (mm * BAR_MM).round() as i32,
        );
        let n = DrawerButton::ALL.len() as i32 - 1;
        let left = rect.loc.x + rect.size.w - n * w - (n - 1) * gap;
        let at = |x: i32| Rectangle::new((x, rect.loc.y).into(), (w, bar).into());
        DrawerButton::ALL
            .into_iter()
            .enumerate()
            .map(|(k, b)| {
                (
                    b,
                    if b == DrawerButton::Close {
                        at(rect.loc.x)
                    } else {
                        at(left + (k as i32 - 1) * (w + gap))
                    },
                )
            })
            .collect()
    }

    /// Drawers take fingers and the pointer on display `output`: nothing modal up, no overview.
    fn drawer_live(&self, output: &Output) -> bool {
        self.modal().is_none()
            && self
                .displays
                .get(output)
                .is_some_and(|d| d.desk.shell.view != View::Overview)
    }

    /// The drawer drawn at `pos` and what of it lies there. A popup of its window counts as its
    /// body wherever it reaches.
    pub fn drawer_at(&self, pos: Point<f64, Logical>) -> Option<(usize, Part)> {
        let now = self.frame;
        let here = self.output_at(pos)?;
        let mut shown: Vec<usize> = (0..self.drawers.slots.len())
            .filter(|&i| {
                self.drawers.slots[i].showing(now)
                    && self.drawers.slots[i].output.as_ref() == Some(&here)
                    && self.drawer_live(&here)
            })
            .collect();
        shown.sort_by_key(|&i| !self.drawers.slots[i].out());
        shown.into_iter().find_map(|i| {
            let slot = &self.drawers.slots[i];
            let (rect, body) = self.drawer_drawn_in_space(i, now)?;
            let reaches = |w: &Window, kinds| {
                self.surface_origin(w)
                    .is_some_and(|origin| w.surface_under(pos - origin.to_f64(), kinds).is_some())
            };
            if slot
                .window
                .as_ref()
                .is_some_and(|w| reaches(w, WindowSurfaceType::POPUP))
                || self
                    .drawer_dialogs(i)
                    .iter()
                    .any(|d| reaches(d, WindowSurfaceType::ALL))
            {
                return Some((i, Part::Body));
            }
            if !rect.to_f64().contains(pos) {
                return None;
            }
            if body.to_f64().contains(pos) {
                return Some((i, Part::Body));
            }
            let button = self
                .drawer_buttons(slot.output.as_ref()?, rect)
                .into_iter()
                .find(|(_, r)| r.to_f64().contains(pos))
                .map(|(b, _)| b);
            Some((i, Part::Bar(button)))
        })
    }

    /// The window of the drawer drawn at `pos`, its bar too.
    pub fn drawer_window_at(&self, pos: Point<f64, Logical>) -> Option<Window> {
        self.drawer_at(pos)
            .and_then(|(i, _)| self.drawers.slots[i].window.clone())
    }

    /// Every drawer's window and the dialogs over them: drawn by the drawers, not with the grids'
    /// windows.
    pub fn drawers_windows(&self) -> Vec<Window> {
        (0..self.drawers.slots.len())
            .flat_map(|i| {
                self.drawers.slots[i]
                    .window
                    .iter()
                    .cloned()
                    .chain(self.drawer_dialogs(i))
            })
            .collect()
    }

    /// `window` is a drawer's, or a dialog over one's: the drawers place, draw and hit-test it.
    pub fn drawer_owns(&self, window: &Window) -> bool {
        self.drawers.has(window)
            || (self.dialogs.contains(window)
                && parent_of(window).is_some_and(|p| {
                    self.drawers
                        .windows()
                        .any(|w| w.toplevel().unwrap().wl_surface() == &p)
                }))
    }

    /// The display the drawer holding `window`, or the window `window` is a dialog over, is out
    /// on, while it is.
    pub fn drawer_display(&self, window: &Window) -> Option<usize> {
        let parent = parent_of(window).filter(|_| self.dialogs.contains(window));
        let i = self.drawers.slot_of(window).or_else(|| {
            self.drawers
                .held()
                .find(|(_, w)| Some(w.toplevel().unwrap().wl_surface()) == parent.as_ref())
                .map(|(i, _)| i)
        })?;
        let slot = &self.drawers.slots[i];
        slot.output
            .as_ref()
            .filter(|_| slot.out())
            .and_then(|o| self.displays.index(o))
    }

    /// The dialogs over the window of drawer `i`, the one in front last.
    fn drawer_dialogs(&self, i: usize) -> Vec<Window> {
        let Some(surface) = self.drawers.slots[i]
            .window
            .as_ref()
            .map(|w| w.toplevel().unwrap().wl_surface().clone())
        else {
            return Vec::new();
        };
        self.dialogs
            .iter()
            .filter(|d| parent_of(d).as_ref() == Some(&surface))
            .cloned()
            .collect()
    }

    /// The client surface of a drawer at `pos`: a dialog over its window, a popup, the window
    /// where its body shows it.
    pub fn drawer_surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let (i, part) = self.drawer_at(pos)?;
        if part != Part::Body {
            return None;
        }
        let window = self.drawers.slots[i].window.as_ref()?;
        let under = |w: &Window, kinds| {
            let origin = self.surface_origin(w)?.to_f64();
            w.surface_under(pos - origin, kinds)
                .map(|(s, p)| (s, p.to_f64() + origin))
        };
        self.drawer_dialogs(i)
            .iter()
            .rev()
            .find_map(|d| under(d, WindowSurfaceType::ALL))
            .or_else(|| under(window, WindowSurfaceType::POPUP))
            .or_else(|| {
                under(
                    window,
                    WindowSurfaceType::TOPLEVEL | WindowSurfaceType::SUBSURFACE,
                )
            })
    }

    /// The drawer that is `key`'s, made when it has none yet. A loose one is always a new one.
    fn drawer_of(&mut self, key: Key) -> usize {
        if let Some(i) = self
            .drawers
            .slots
            .iter()
            .position(|s| s.key == key && key != Key::Loose)
        {
            return i;
        }
        self.drawers.slots.push(Slot {
            key,
            ..Default::default()
        });
        self.drawers.slots.len() - 1
    }

    /// The drawer of edge zone `zone`.
    pub fn drawer_of_zone(&mut self, zone: EdgeZone) -> usize {
        self.drawer_of(Key::Zone(zone))
    }

    /// The drawer a key bound to `bound` (a `drawer…` binding) opens: the zone's it names, or
    /// one of the binding's own.
    pub fn drawer_of_bound(&mut self, bound: &Bound) -> Option<usize> {
        match bound {
            Bound::DrawerAt(zone) => Some(self.drawer_of(Key::Zone(*zone))),
            Bound::Drawer(_) => Some(self.drawer_of(Key::Bound(bound.to_string()))),
            _ => None,
        }
    }

    /// What drawer `i` opens when it comes out empty: what its zone is bound to, or its own
    /// binding, says.
    fn drawer_opens(&self, i: usize) -> Opens {
        let bound = match &self.drawers.slots[i].key {
            Key::Zone(zone) => self.edge_bounds[zone.edge as usize][zone.zone as usize].clone(),
            Key::Bound(text) => Bound::parse(text),
            Key::Loose => None,
        };
        match bound {
            Some(Bound::Drawer(opens)) => opens,
            _ => Opens::Nothing,
        }
    }

    /// The command that opens `opens`, if it opens anything and the app for it is found. The
    /// default app of a kind is looked up once and kept until the installed apps change.
    pub fn opens_command(&mut self, opens: &Opens) -> Option<String> {
        let terminal = |s: &Self| crate::terminal::find(s.settings.text("launch.terminal"));
        let kind = match opens {
            Opens::Nothing => return None,
            Opens::Terminal(command) => {
                return terminal(self)
                    .map(|t| t.command(Some(command.as_str()).filter(|c| !c.is_empty())));
            }
            Opens::Spawn(command) => return Some(command.clone()),
            Opens::Files => "inode/directory",
            Opens::Browser => "x-scheme-handler/https",
        };
        if let Some((_, command)) = self.drawers.defaults.iter().find(|(k, _)| *k == kind) {
            return command.clone();
        }
        let command = subline_desktop::default_app(kind).and_then(|(_, entry)| {
            let exec = crate::home::strip_field_codes(entry.get("Exec")?);
            if entry.flag("Terminal") {
                terminal(self).map(|t| t.command(Some(&exec)))
            } else {
                Some(exec)
            }
        });
        self.drawers.defaults.push((kind, command.clone()));
        command
    }

    /// The installed apps or what opens what changed: the default apps are looked up anew.
    pub fn opens_forget(&mut self) {
        self.drawers.defaults.clear();
    }

    /// Something opens drawer `i` now: its zone is bound to a drawer, or a key is bound to it.
    /// A drawer whose binding went holds its window where nothing brings it out.
    fn drawer_opened_by(&self, i: usize) -> bool {
        let keyed = |text: &str| {
            self.input
                .keys
                .bindings
                .iter()
                .any(|b| b.bound.to_string() == text)
        };
        match &self.drawers.slots[i].key {
            Key::Zone(zone) => {
                matches!(
                    self.edge_bounds[zone.edge as usize][zone.zone as usize],
                    Some(Bound::Drawer(_))
                ) || keyed(&format!("drawer:{}", zone.name()))
            }
            Key::Bound(text) => keyed(text),
            Key::Loose => false,
        }
    }

    /// The edge drawer `i` comes from: its zone's, else the settings'.
    fn drawer_edge(&self, i: usize) -> DrawerEdge {
        let zone = match &self.drawers.slots[i].key {
            Key::Zone(zone) => Some(zone.edge),
            _ => None,
        };
        match zone {
            Some(subline_gesture::Edge::Left) => DrawerEdge::Left,
            Some(subline_gesture::Edge::Right) => DrawerEdge::Right,
            Some(subline_gesture::Edge::Top) => DrawerEdge::Top,
            Some(subline_gesture::Edge::Bottom) => DrawerEdge::Bottom,
            None => {
                DrawerEdge::named(self.settings.choice("drawer.side")).unwrap_or(DrawerEdge::Top)
            }
        }
    }

    /// The size the window of drawer `i` has while the drawer is out and at rest.
    fn drawer_size(&self, i: usize) -> Option<(i32, i32)> {
        let bounds = self.drawer_bounds(self.drawers.slots[i].output.as_ref()?)?;
        let rest = self.drawer_rest(i)?;
        Some((rest.size.w.max(1), (rest.size.h - bounds.bar as i32).max(1)))
    }

    /// The size the window of drawer `i` is asked for, its states, and whether it is suspended.
    fn drawer_configure(&mut self, i: usize) {
        let Some(window) = self.drawers.slots[i].window.clone() else {
            return;
        };
        // A window whose tile is still drawn leaving for the drawer keeps its size till it is gone.
        let leaving = !self.drawers.slots[i].showing(Instant::now())
            && self
                .displays
                .list
                .iter()
                .any(|d| d.desk.tiles.stows(&window));
        let size = self.drawer_size(i).filter(|_| !leaving);
        let (keys, paused) = (
            self.drawers.keys.as_ref() == Some(&window),
            self.drawers.slots[i].paused,
        );
        let toplevel = window.toplevel().unwrap();
        toplevel.with_pending_state(|state| {
            if let Some(size) = size {
                state.size = Some(size.into());
            }
            for s in [
                xdg_toplevel::State::TiledLeft,
                xdg_toplevel::State::TiledRight,
                xdg_toplevel::State::TiledTop,
                xdg_toplevel::State::TiledBottom,
            ] {
                state.states.set(s);
            }
            state.states.unset(xdg_toplevel::State::Fullscreen);
            for (s, on) in [
                (xdg_toplevel::State::Activated, keys),
                (xdg_toplevel::State::Suspended, paused),
            ] {
                if on {
                    state.states.set(s);
                } else {
                    state.states.unset(s);
                }
            }
        });
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        if let Some(size) = size {
            self.drawers.slots[i].size = Some(size);
        }
        if let Some(output) = self.drawers.slots[i].output.clone() {
            let scale = output.current_scale().fractional_scale();
            window.with_surfaces(|_, states| {
                smithay::wayland::fractional_scale::with_fractional_scale(states, |f| {
                    f.set_preferred_scale(scale)
                })
            });
        }
    }

    /// Drawer `i` out on the display at hand, from the edge it has there; another out on that
    /// display goes away. Empty, it opens what it opens and waits for the window.
    pub fn drawer_open(&mut self, i: usize) {
        let Some(output) = self.current_output().cloned() else {
            return;
        };
        if self.desk().shell.view == View::Overview {
            self.set_view(View::Cell);
        }
        self.drawer_ready(i, &output);
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.drawers.slots[i].shown.aim(true, now, omega);
        self.drawer_opened(i);
    }

    /// Drawer `i` is on display `output`, away, about to come out there.
    fn drawer_ready(&mut self, i: usize, output: &Output) {
        let edge = self.drawer_edge(i);
        let slot = &mut self.drawers.slots[i];
        if slot.output.as_ref() != Some(output)
            || slot.edge != edge
            || !slot.showing(Instant::now())
        {
            slot.shown = Reveal::at(0.0);
        }
        slot.output = Some(output.clone());
        slot.edge = edge;
        slot.paused = false;
        self.drawer_configure(i);
    }

    /// Drawer `i` is on its way out: the others on its display go, it has the keys, and an
    /// empty one opens what it opens.
    fn drawer_opened(&mut self, i: usize) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let output = self.drawers.slots[i].output.clone();
        for (k, slot) in self.drawers.slots.iter_mut().enumerate() {
            if k != i && slot.output == output && slot.out() {
                slot.shown.aim(false, now, omega);
            }
        }
        self.drawers.recent = Some(i);
        let window = self.drawers.slots[i].window.clone();
        tracing::debug!(
            drawer = i + 1,
            edge = self.drawers.slots[i].edge.name(),
            window = window.as_ref().map(window_id),
            "drawer out"
        );
        let now = Instant::now();
        let opens = self.drawer_opens(i);
        if opens == Opens::Nothing {
            self.drawers.slots[i].asked = None;
        }
        if window.is_none()
            && opens != Opens::Nothing
            && self.drawers.slots[i]
                .asked
                .is_none_or(|at| now.duration_since(at) > ASKED_WAIT)
        {
            match self.opens_command(&opens) {
                Some(command) => {
                    self.drawers.slots[i].asked = Some(now);
                    self.launch(&command, None);
                }
                None => {
                    tracing::warn!(%opens, "drawer: no app to open");
                    self.cue(crate::feedback::Cue::Refused);
                }
            }
        }
        self.relayout();
        self.drawer_give_keys(window);
    }

    /// Keys to `window`, a drawer's, from whatever had them: picture in picture and a layer
    /// surface clicked give them up. None: back to the cell view.
    pub(super) fn drawer_give_keys(&mut self, window: Option<Window>) {
        let mut changed = self.drawer_take_keys(window.clone());
        if window.is_some() {
            changed |= self.pip_take_keys(None);
            changed |= self.key_focus.layer.take().is_some();
        }
        if changed {
            self.keyboard_focus_update();
        }
    }

    /// Drawer `i` goes away; its window stays in it.
    pub fn drawer_close(&mut self, i: usize) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let slot = &mut self.drawers.slots[i];
        if !slot.out() {
            return;
        }
        slot.shown.aim(false, now, omega);
        tracing::debug!(drawer = i + 1, "drawer away");
        self.drawer_keys_back(i);
        self.relayout();
    }

    /// The window of drawer `i`, going away, has the keys no more, and the on-screen keyboard
    /// it was typed into with goes.
    fn drawer_keys_back(&mut self, i: usize) {
        if self.drawers.keys.is_some() && self.drawers.keys == self.drawers.slots[i].window {
            self.drawer_take_keys(None);
        }
        self.osk_aim();
    }

    /// Out on the display at hand it goes away; otherwise it comes out there.
    pub fn drawer_toggle(&mut self, i: usize) {
        let here = self.current_output().cloned();
        if self.drawers.slots[i].out() && self.drawers.slots[i].output == here {
            self.drawer_close(i);
        } else {
            self.drawer_open(i);
        }
    }

    /// The drawer opened or filled last out or away; with none yet, an empty one of nobody's
    /// comes out.
    pub fn drawer_toggle_recent(&mut self) {
        let i = self
            .drawers
            .recent
            .filter(|&i| i < self.drawers.slots.len())
            .unwrap_or_else(|| self.drawer_free());
        self.drawer_toggle(i);
    }

    /// `window`, a tile of some grid, goes into drawer `i`.
    pub fn drawer_put_window(&mut self, i: usize, window: &Window) {
        if self.grid_of_window(window).is_none() || self.drawers.has(window) {
            return;
        }
        self.fullscreen_forget(window);
        self.remove_window_anywhere(window);
        self.drawer_hold(i, window);
    }

    /// `window`, in no grid, held by drawer `i`; the window it held goes to a tile.
    fn drawer_hold(&mut self, i: usize, window: &Window) {
        let was = self.drawers.slots[i].window.take();
        tracing::debug!(
            drawer = i + 1,
            window = window_id(window),
            swapped = was.as_ref().map(window_id),
            "window into a drawer"
        );
        self.space.unmap_elem(window);
        if let Some(was) = &was {
            self.drawer_to_tile(was);
        }
        let slot = &mut self.drawers.slots[i];
        slot.window = Some(window.clone());
        slot.size = None;
        slot.asked = None;
        slot.paused = !slot.showing(Instant::now());
        self.drawers.recent = Some(i);
        self.drawer_configure(i);
        self.shell_changed();
        self.relayout();
        if self.drawers.slots[i].out() {
            self.drawer_give_keys(Some(window.clone()));
        }
    }

    /// `window` is in a drawer that is not on screen.
    pub fn drawer_hides(&self, window: &Window) -> bool {
        self.drawers
            .slot_of(window)
            .is_some_and(|i| !self.drawers.slots[i].showing(Instant::now()))
    }

    /// `window`'s tile, dropped on the dock, has gone from the screen: the window is asked its
    /// drawer's size now.
    pub fn drawer_stowed(&mut self, window: &Window) {
        if let Some(i) = self.drawers.slot_of(window) {
            self.drawer_configure(i);
        }
    }

    /// The drawers the dock lists: those with a window that nothing opens (no edge zone and no
    /// key, or none any more), so nothing else tells they are there.
    pub fn drawers_listed(&self) -> Vec<(usize, Window)> {
        self.drawers
            .held()
            .filter(|(i, _)| !self.drawer_opened_by(*i))
            .map(|(i, w)| (i, w.clone()))
            .collect()
    }

    /// Where a tile put away without saying where goes: an empty drawer out on the display at
    /// hand, whoever's; else an empty one of nobody's, a new one when there is none.
    pub fn drawer_free(&mut self) -> usize {
        let here = self.current_output().cloned();
        let now = Instant::now();
        // Not one waiting for its own window: what it opened, or one back from the last session.
        let free = |i: usize, s: &Slot| {
            s.window.is_none()
                && s.asked.is_none_or(|at| now.duration_since(at) > ASKED_WAIT)
                && !self
                    .drawers
                    .awaited
                    .iter()
                    .any(|a| a.drawer == i && a.until > now)
        };
        let slots = || self.drawers.slots.iter().enumerate();
        let out = slots()
            .find(|(i, s)| free(*i, s) && s.shown.is_open() && s.output == here)
            .map(|(i, _)| i);
        out.or_else(|| {
            slots()
                .find(|(i, s)| free(*i, s) && s.key == Key::Loose && !s.showing(now))
                .map(|(i, _)| i)
        })
        .unwrap_or_else(|| self.drawer_of(Key::Loose))
    }

    /// The window of the drawer that has the keys comes out to a tile; with no such drawer the
    /// focused tile goes into a free one.
    pub fn drawer_put_or_take_out(&mut self) {
        if let Some(i) = self
            .drawers
            .keys
            .as_ref()
            .and_then(|w| self.drawers.slot_of(w))
        {
            self.drawer_take_out(i);
            return;
        }
        let Some(window) = self
            .layout()
            .active_window()
            .cloned()
            .filter(|w| parent_of(w).is_none())
        else {
            self.cue(crate::feedback::Cue::Refused);
            return;
        };
        let i = self.drawer_free();
        self.drawer_put_window(i, &window);
    }

    /// `window`, no drawer's any more, is a tile of the grid at hand and draws again.
    fn drawer_to_tile(&mut self, window: &Window) {
        let toplevel = window.toplevel().unwrap();
        toplevel.with_pending_state(|state| state.states.unset(xdg_toplevel::State::Suspended));
        let grid = self.grid_at_hand();
        self.tiles_change(grid, |s| s.layout_mut().add_window(window.clone()));
        self.home_gives_way();
    }

    /// The window of drawer `i` becomes a tile of the cell at hand, on the display the drawer is
    /// out on or, away, the display at hand; the drawer, empty, goes away.
    pub fn drawer_take_out(&mut self, i: usize) -> bool {
        let Some(window) = self.drawers.slots[i].window.take() else {
            return false;
        };
        tracing::debug!(
            drawer = i + 1,
            window = window_id(&window),
            "window out of a drawer"
        );
        self.drawers.slots[i].size = None;
        if self.drawers.keys.as_ref() == Some(&window) {
            self.drawers.keys = None;
        }
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let output = self.drawers.slots[i]
            .output
            .clone()
            .filter(|o| self.drawers.slots[i].out() && self.displays.index(o).is_some());
        self.drawers.slots[i].shown.aim(false, now, omega);
        match output {
            Some(output) => {
                self.focus_output(&output);
                self.drawer_to_tile(&window);
            }
            None => self.drawer_to_tile(&window),
        }
        self.set_view(View::Cell);
        self.relayout();
        true
    }

    /// The drawer's own maximize: all of the work area but a gap, or back to its size.
    pub fn drawer_maximize(&mut self, i: usize) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let slot = &mut self.drawers.slots[i];
        slot.maximized = !slot.maximized;
        slot.full
            .aim(if slot.maximized { 1.0 } else { 0.0 }, now, omega);
        self.drawer_configure(i);
        self.relayout();
    }

    /// What a button of the bar of drawer `i` does; false if the drawer is not out.
    pub fn drawer_button(&mut self, i: usize, button: DrawerButton) -> bool {
        if !self.drawers.slots[i].out() {
            return false;
        }
        tracing::debug!(drawer = i + 1, button = button.name(), "drawer button");
        match button {
            DrawerButton::TakeOut => {
                if !self.drawer_take_out(i) {
                    self.cue(crate::feedback::Cue::Refused);
                }
            }
            DrawerButton::Maximize => self.drawer_maximize(i),
            DrawerButton::Hide => self.drawer_close(i),
            DrawerButton::Close => match self.drawers.slots[i].window.clone() {
                Some(window) => window.toplevel().unwrap().send_close(),
                None => self.drawer_close(i),
            },
        }
        true
    }

    /// The empty drawer out on the display at hand, waiting for a window: one that opened
    /// something waits only so long for it.
    pub fn drawer_waiting(&self) -> Option<usize> {
        let here = self.current_output()?;
        let now = Instant::now();
        self.drawers.slots.iter().position(|s| {
            s.window.is_none()
                && s.shown.is_open()
                && s.output.as_ref() == Some(here)
                && s.asked
                    .is_none_or(|at| now.duration_since(at) <= ASKED_WAIT)
        })
    }

    /// A new window goes into the empty drawer `i` instead of the grid.
    pub fn drawer_fill(&mut self, i: usize, window: &Window) {
        tracing::debug!(
            drawer = i + 1,
            window = window_id(window),
            "new window into the drawer out"
        );
        let slot = &mut self.drawers.slots[i];
        slot.window = Some(window.clone());
        slot.paused = false;
        self.drawers.recent = Some(i);
        self.drawers.slots[i].asked = None;
        self.drawer_configure(i);
        self.relayout();
        self.drawer_give_keys(Some(window.clone()));
    }

    /// `window` is no drawer's any more (it turned out a dialog, or picture in picture); true if
    /// it was one's.
    pub fn drawer_drop(&mut self, window: &Window) -> bool {
        let Some(i) = self.drawers.slot_of(window) else {
            return false;
        };
        self.drawers.slots[i].window = None;
        self.drawers.slots[i].size = None;
        if std::mem::take(&mut self.drawers.slots[i].paused) && window.alive() {
            let toplevel = window.toplevel().unwrap();
            let changed = toplevel
                .with_pending_state(|state| state.states.unset(xdg_toplevel::State::Suspended));
            if changed && toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        }
        if self.drawers.keys.as_ref() == Some(window) {
            self.drawers.keys = None;
        }
        self.drawers.fingers.retain(|f| f.drawer != i);
        true
    }

    /// The app's window went: true if it was a drawer's, which is empty now and goes away.
    pub fn drawer_gone(&mut self, surface: &WlSurface) -> bool {
        let Some(window) = self
            .drawers
            .windows()
            .find(|w| w.toplevel().unwrap().wl_surface() == surface)
            .cloned()
        else {
            return false;
        };
        let i = self.drawers.slot_of(&window).unwrap();
        self.drawer_drop(&window);
        self.space.unmap_elem(&window);
        self.emit(subline_ipc::Event::WindowClosed {
            id: window_id(&window),
        });
        self.launch_window_gone(window_id(&window));
        self.attention_drop(&window);
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.drawers.slots[i].shown.aim(false, now, omega);
        self.shell_changed();
        self.relayout();
        true
    }

    /// Keys to `window` (a drawer's), or back to the cell view; whether that changed.
    pub fn drawer_take_keys(&mut self, window: Option<Window>) -> bool {
        if self.drawers.keys == window {
            return false;
        }
        let was = std::mem::replace(&mut self.drawers.keys, window);
        for w in [was, self.drawers.keys.clone()].into_iter().flatten() {
            if let Some(i) = self.drawers.slot_of(&w) {
                self.drawer_configure(i);
            }
        }
        true
    }

    /// The surface keys go to: a dialog over the drawer's window before the window.
    pub fn drawer_keys_surface(&self) -> Option<WlSurface> {
        let window = self.drawers.keys.as_ref()?;
        let i = self.drawers.slot_of(window)?;
        Some(
            self.drawer_dialogs(i)
                .last()
                .unwrap_or(window)
                .toplevel()
                .unwrap()
                .wl_surface()
                .clone(),
        )
    }

    /// Each drawer in sight where it is drawn, over the grids' windows, its dialogs in its
    /// middle; the windows so placed. One whose display went goes away at once.
    pub fn drawers_place(&mut self) -> Vec<Window> {
        let now = self.frame;
        let omega = self.recognizer.config.spring_omega;
        for i in 0..self.drawers.slots.len() {
            // No drawer is out in the overview.
            let overview = self.drawers.slots[i]
                .output
                .as_ref()
                .and_then(|o| self.displays.get(o))
                .is_some_and(|d| d.desk.shell.view == View::Overview);
            if overview && self.drawers.slots[i].shown.is_open() {
                self.drawers.slots[i]
                    .shown
                    .aim(false, Instant::now(), omega);
                if self.drawers.keys.is_some() && self.drawers.keys == self.drawers.slots[i].window
                {
                    self.drawer_give_keys(None);
                }
                self.osk_aim();
            }
            let gone = self.drawers.slots[i]
                .output
                .as_ref()
                .is_some_and(|o| self.displays.index(o).is_none());
            if gone {
                let slot = &mut self.drawers.slots[i];
                slot.output = None;
                slot.shown = Reveal::at(0.0);
                if self.drawers.keys.is_some() && self.drawers.keys == self.drawers.slots[i].window
                {
                    self.drawers.keys = None;
                }
            }
        }
        self.drawers_pause_follow();
        let mut placed = Vec::new();
        for i in 0..self.drawers.slots.len() {
            let Some(window) = self.drawers.slots[i]
                .window
                .clone()
                .filter(|_| self.drawers.slots[i].showing(now))
            else {
                continue;
            };
            // The work area changed under it (the keyboard came up, the display turned).
            if self
                .drawer_size(i)
                .is_some_and(|size| Some(size) != self.drawers.slots[i].size)
            {
                self.drawer_configure(i);
            }
            let Some((_, body)) = self.drawer_drawn_in_space(i, now) else {
                continue;
            };
            self.space.map_element(window.clone(), body.loc, false);
            self.space.raise_element(&window, false);
            placed.push(window);
            for dialog in self.drawer_dialogs(i) {
                let size = dialog.geometry().size;
                let at = Point::from((
                    body.loc.x + ((body.size.w - size.w) / 2).max(0),
                    body.loc.y + ((body.size.h - size.h) / 2).max(0),
                ));
                self.space.map_element(dialog.clone(), at, false);
                self.space.raise_element(&dialog, false);
                placed.push(dialog);
            }
        }
        placed
    }

    /// A drawer away draws no more and leaves the space; one coming out draws again.
    fn drawers_pause_follow(&mut self) {
        let now = self.frame;
        for i in 0..self.drawers.slots.len() {
            let slot = &self.drawers.slots[i];
            let Some(window) = slot.window.clone() else {
                continue;
            };
            let want = !slot.showing(now);
            if slot.paused != want {
                self.drawers.slots[i].paused = want;
                tracing::debug!(drawer = i + 1, paused = want, "drawer drawing");
                self.drawer_configure(i);
                if want {
                    self.space.unmap_elem(&window);
                    for dialog in self.drawer_dialogs(i) {
                        self.space.unmap_elem(&dialog);
                    }
                }
            }
        }
    }

    /// The motion of the drawers let go, once a frame.
    pub fn drawers_tick(&mut self, now: Instant) {
        if !self
            .drawers
            .slots
            .iter()
            .any(|s| s.output.is_some() && (s.moving() || s.out()))
        {
            return;
        }
        for slot in &mut self.drawers.slots {
            slot.shown.settled(now, SETTLED_PX / 1000.0);
            slot.full.settled(now, SETTLED_PX / 1000.0);
        }
        self.drawers_place();
    }

    /// An edge zone bound to a drawer is pulled in: the drawer comes with the finger, unless it
    /// is out here already.
    pub fn drawer_pull_begin(&mut self, zone: EdgeZone) {
        self.drawers.pull = None;
        if !matches!(
            self.edge_bounds[zone.edge as usize][zone.zone as usize],
            Some(Bound::Drawer(_))
        ) {
            return;
        }
        let i = self.drawer_of_zone(zone);
        let Some(output) = self.current_output().cloned() else {
            return;
        };
        if !self.drawer_live(&output)
            || (self.drawers.slots[i].out()
                && self.drawers.slots[i].output.as_ref() == Some(&output))
        {
            return;
        }
        self.drawer_ready(i, &output);
        let Some(bounds) = self.drawer_bounds(&output) else {
            return;
        };
        let travel = bounds.travel(self.drawers.slots[i].edge, self.drawer_least(i));
        let slot = &mut self.drawers.slots[i];
        let from = slot.shown.value(Instant::now()).max(0.0);
        slot.shown.hold(from);
        self.drawers.pull = Some((i, travel));
        self.relayout();
    }

    /// The pull is `progress` of the display's height in.
    pub fn drawer_pull(&mut self, progress: f64) {
        let Some((i, travel)) = self.drawers.pull else {
            return;
        };
        let px = progress * self.extent(subline_gesture::Axis::Vertical);
        self.drawers.slots[i].shown.pull(px / travel, 0.05);
        self.drawers_place();
        self.request_redraw();
    }

    /// The pull let go of at `velocity` (progress/s), landing `open` or not. Whether a drawer
    /// was following it.
    pub fn drawer_pull_end(&mut self, open: bool, velocity: f64) -> bool {
        let Some((i, travel)) = self.drawers.pull.take() else {
            return false;
        };
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let velocity = velocity * self.extent(subline_gesture::Axis::Vertical) / travel;
        self.drawers.slots[i].shown.go(open, velocity, now, omega);
        if open {
            self.drawer_opened(i);
        } else {
            self.drawer_keys_back(i);
            self.relayout();
        }
        true
    }

    /// What the session keeps of the drawers: each one's app.
    pub fn drawers_saved(&self) -> Vec<subline_layout::session::SavedDrawer> {
        self.drawers
            .held()
            .filter_map(|(i, w)| {
                Some(subline_layout::session::SavedDrawer {
                    whose: self.drawers.slots[i].key.name(),
                    app_id: crate::state::window_app_id(w)?,
                    maximized: self.drawers.slots[i].maximized,
                })
            })
            .collect()
    }

    /// The last session's drawers: their apps are started again and their windows awaited back
    /// for a while, each to go into its drawer, away.
    pub fn drawers_restore(&mut self, saved: &[subline_layout::session::SavedDrawer]) {
        let until = Instant::now() + crate::session::RESTORE_WAIT;
        for d in saved {
            let Some(command) = crate::session::command_for(&d.app_id) else {
                continue;
            };
            let i = self.drawer_of(Key::named(&d.whose));
            tracing::info!(
                app_id = d.app_id,
                drawer = i + 1,
                "restore: a drawer's window"
            );
            self.drawers.slots[i].maximized = d.maximized;
            self.drawers.slots[i].full = Slide::at(if d.maximized { 1.0 } else { 0.0 });
            self.drawers.awaited.push(Awaiting {
                drawer: i,
                by: By::App(d.app_id.clone()),
                until,
            });
            self.launch_restored(&command);
        }
    }

    /// The edge zone of the drawer holding `window`, if it is a zone's.
    pub fn drawer_zone_of(&self, window: &Window) -> Option<EdgeZone> {
        let i = self.drawers.slot_of(window)?;
        match self.drawers.slots[i].key {
            Key::Zone(zone) => Some(zone),
            Key::Bound(_) | Key::Loose => None,
        }
    }

    /// The drawer of edge zone `zone`, if it neither holds nor awaits a window.
    pub fn drawer_empty_at(&mut self, zone: EdgeZone) -> Result<usize, String> {
        let i = self.drawer_of(Key::Zone(zone));
        let now = Instant::now();
        self.drawers.awaited.retain(|a| a.until > now);
        if self.drawers.slots[i].window.is_some()
            || self.drawers.awaited.iter().any(|a| a.drawer == i)
        {
            return Err(format!("the drawer of {} holds a window", zone.name()));
        }
        Ok(i)
    }

    /// Drawer `i` awaits the window of process `pid`, which is to have id `id`, for `wait`.
    pub fn drawer_await(&mut self, i: usize, id: u64, pid: u32, wait: std::time::Duration) {
        self.drawers.awaited.push(Awaiting {
            drawer: i,
            by: By::Opened { id, pid },
            until: Instant::now() + wait,
        });
    }

    /// `window` of `app_id` and process `pid`, at its first commit, is one a drawer awaits: it
    /// goes there, away, and has the id it was to have. Whether it was. With `any`, the window of
    /// no process in particular is taken by the drawer awaiting what was opened longest.
    pub fn drawer_back(
        &mut self,
        window: &Window,
        app_id: Option<&str>,
        pid: Option<u32>,
        any: bool,
    ) -> bool {
        let now = Instant::now();
        self.drawers.awaited.retain(|a| a.until > now);
        let free = |s: &Self, a: &Awaiting| s.drawers.slots[a.drawer].window.is_none();
        let Some(k) = self.drawers.awaited.iter().position(|a| {
            free(self, a)
                && match &a.by {
                    By::App(app) => Some(app.as_str()) == app_id,
                    By::Opened { pid: started, .. } => {
                        any || pid.is_some_and(|p| crate::launch::comes_of(p, *started))
                    }
                }
        }) else {
            return false;
        };
        let Awaiting { drawer: i, by, .. } = self.drawers.awaited.remove(k);
        if let By::Opened { id, .. } = by
            && !crate::state::window_id_take(window, id)
        {
            return false;
        }
        tracing::info!(app_id, drawer = i + 1, "awaited in its drawer");
        let recent = self.drawers.recent;
        self.drawer_hold(i, window);
        self.drawers.recent = recent;
        true
    }

    /// `window`, held by a drawer, is let go of to be put elsewhere: the drawer goes away and
    /// nothing else moves. Whether a drawer held it.
    pub fn drawer_let_go(&mut self, window: &Window) -> bool {
        let Some(i) = self.drawers.slot_of(window) else {
            return false;
        };
        self.drawers.slots[i].window = None;
        self.drawers.slots[i].size = None;
        if self.drawers.keys.as_ref() == Some(window) {
            self.drawers.keys = None;
        }
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        self.drawers.slots[i].shown.aim(false, now, omega);
        if let Some(toplevel) = window.toplevel() {
            toplevel.with_pending_state(|state| state.states.unset(xdg_toplevel::State::Suspended));
        }
        true
    }

    /// The drawer of edge zone `zone` takes `window`, a tile of some grid or another drawer's
    /// window, without coming out.
    pub fn drawer_put_at(&mut self, zone: EdgeZone, window: &Window) -> Result<(), String> {
        let i = self.drawer_empty_at(zone)?;
        if self.drawer_let_go(window) {
            self.drawer_hold(i, window);
        } else {
            self.drawer_put_window(i, window);
        }
        Ok(())
    }

    /// The pull ends without its finger lifting (the lock came): the drawer goes back.
    pub fn drawer_pull_drop(&mut self) {
        let Some((i, _)) = self.drawers.pull.take() else {
            return;
        };
        self.drawers.slots[i]
            .shown
            .aim(false, Instant::now(), self.recognizer.config.spring_omega);
        self.drawer_keys_back(i);
        self.relayout();
    }

    /// What IPC tells of each drawer that holds a window or is in sight.
    pub fn drawers_state(&self) -> Vec<subline_ipc::DrawerState> {
        let now = self.frame;
        let rect = |r: Rectangle<i32, Logical>| [r.loc.x, r.loc.y, r.size.w, r.size.h];
        (0..self.drawers.slots.len())
            .filter(|&i| {
                self.drawers.slots[i].window.is_some() || self.drawers.slots[i].showing(now)
            })
            .map(|i| {
                let slot = &self.drawers.slots[i];
                let showing = slot.showing(now);
                let drawn = self
                    .drawer_drawn(i, now)
                    .filter(|_| showing)
                    .map(|r| r.to_i32_round());
                let buttons = match (slot.out(), &slot.output, drawn) {
                    (true, Some(output), Some(drawn)) => self
                        .drawer_buttons(output, drawn)
                        .into_iter()
                        .map(|(b, r)| subline_ipc::ButtonRect {
                            name: b.name().to_owned(),
                            rect: rect(r),
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                subline_ipc::DrawerState {
                    drawer: i + 1,
                    window: slot.window.as_ref().map(crate::ipc::ipc_window),
                    open: slot.out(),
                    display: slot.output.as_ref().map(|o| o.name()),
                    edge: slot.edge.name().to_owned(),
                    rect: drawn.map_or([0; 4], rect),
                    rest: self
                        .drawer_rest(i)
                        .filter(|_| slot.out())
                        .map_or([0; 4], rect),
                    size: slot.size.map_or([0, 0], |(w, h)| [w, h]),
                    maximized: slot.maximized,
                    keys: slot.window.is_some() && self.drawers.keys == slot.window,
                    paused: slot.paused,
                    moving: slot.moving(),
                    bound: self.drawer_opened_by(i),
                    zone: match &slot.key {
                        Key::Zone(zone) => Some(zone.name().to_owned()),
                        _ => None,
                    },
                    dock: None,
                    recent: self.drawers.recent == Some(i),
                    buttons,
                }
            })
            .collect()
    }

    /// What `verify_invariants` finds wrong.
    #[cfg(debug_assertions)]
    pub fn drawers_broken(&self) -> Vec<String> {
        let mut broken = Vec::new();
        for (i, window) in self.drawers.held() {
            let id = window_id(window);
            if self.drawers.slots[..i]
                .iter()
                .any(|s| s.window.as_ref() == Some(window))
            {
                broken.push(format!("window {id} in two drawers"));
            }
            if self.grid_of_window(window).is_some() {
                broken.push(format!("window {id} both in a drawer and in a grid"));
            }
            if self.dialogs.contains(window)
                || self.fullscreen.contains(window)
                || self.pip.has(window)
            {
                broken.push(format!(
                    "window {id} both in a drawer and a dialog, fullscreen or picture in picture"
                ));
            }
        }
        if let Some(keys) = &self.drawers.keys
            && !self.drawers.has(keys)
        {
            broken.push(format!(
                "keys to window {}, which is in no drawer",
                window_id(keys)
            ));
        }
        for output in self.displays.outputs() {
            if self
                .drawers
                .slots
                .iter()
                .filter(|s| s.shown.is_open() && s.output.as_ref() == Some(&output))
                .count()
                > 1
            {
                broken.push(format!("two drawers out on {}", output.name()));
            }
        }
        broken
    }
}
