//! A grid cell's tiles by touch. The lines between tiles are the shell's: dragged they move the
//! split, held they lift the tile under the finger, tapped twice they maximize the focused tile.
//! A lifted tile (also lifted by a long press in the overview) follows the finger and lands on
//! another tile, a cell or a column's place. Windows moved by hand spring from where they were.

use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer,
        element::{
            Kind,
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::WaylandSurfaceRenderElement,
            utils::RescaleRenderElement,
        },
    },
    desktop::{Space, Window, WindowSurfaceType},
    utils::{Logical, Point, Rectangle, Size},
};
use smithay::backend::renderer::element::AsRenderElements;
use subline_gesture::{TouchEvent, VelocityTracker, projected};
use subline_ipc::View;

use crate::theme::{LONG_PRESS, RADIUS_SMALL};
use crate::{
    bsp::{Dir, Seam},
    geom::ToSmithay,
    motion::{Motion, SETTLED_PX, Slide},
    render::ShellElement,
    displays::Desk,
    overview::Scene,
    layout::{Landing, Layout},
    state::Subline,
    surfaces::{Draw, Here},
    touch::LongPress,
};
use crate::look::{Role, role};

/// A line's place for the finger, whatever is drawn.
const SEAM_MM: f64 = 9.0;
const LINE: i32 = 2;
const SNAP_SETTLED: f64 = 0.0005;
const DOUBLE_TAP: Duration = Duration::from_millis(350);
/// Held this close to the screen's edge, a lifted tile takes the grid along to the next cell.
const EDGE_MM: f64 = 8.0;
const LIFT: f64 = 1.03;
/// Within this much of a tile's middle (a fraction of its size each way) it trades places.
const MIDDLE: f64 = 0.25;
const COLUMN_MARK: f64 = 8.0;
const PREVIEW_ALPHA: f64 = 0.35;
const SHADOW_SPREAD: f64 = 10.0;
/// Held up, a tile lets the place it would land show through.
const LIFTED_ALPHA: f32 = 0.85;
/// Premultiplied: the place a lifted tile left, as the overview draws an empty cell.
/// A window from the dock waits this long to come to its place.
const OPEN_WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Tiles {
    touch: Option<TileTouch>,
    /// A line let go, springing to the nearest sixth: cell, split, ratio.
    snap: Option<(usize, usize, Slide)>,
    last_tap: Option<(Instant, Point<f64, Logical>)>,
    /// Windows put by hand, drawn this far (screen px) from their place while they spring there,
    /// and a dropped one at the size it was held up at while it settles.
    shifts: Vec<(Window, Motion, Motion, Slide)>,
    /// A window carried into the next cell, drawn over the cells sliding under it.
    carried: Option<Window>,
    /// Where a dock icon held over the overview would open its app.
    pub dock_target: Option<Target>,
    /// A window opened from the dock onto a place goes there when it comes.
    pending: Option<(Instant, Landing<Window>)>,
    line: Option<SolidColorBuffer>,
}

struct TileTouch {
    slot: u32,
    start: Point<f64, Logical>,
    last: Point<f64, Logical>,
    kind: Held,
}

enum Held {
    Seam(SeamDrag),
    Lift(Lift),
}

struct SeamDrag {
    cell: usize,
    seam: Seam,
    base: f64,
    press: LongPress,
    moved: bool,
    clamped: bool,
    velocity: VelocityTracker,
}

struct Lift {
    window: Window,
    /// From the finger to the tile's corner, and the tile's size, on screen when lifted.
    grab: Point<f64, Logical>,
    size: Size<f64, Logical>,
    scale: Slide,
    target: Option<Target>,
    /// Off the screen's edges since the last slide to the next cell.
    armed: bool,
    velocity: (VelocityTracker, VelocityTracker),
}

/// Where a drop would land, and the place to show for it on screen.
#[derive(Clone)]
pub struct Target {
    pub landing: Landing<Window>,
    pub preview: Rectangle<f64, Logical>,
    /// Another grid, the window going there instead.
    pub grid: Option<usize>,
}

impl Tiles {
    /// The window a finger has lifted, if any.
    pub fn lifted(&self) -> Option<&Window> {
        match &self.touch {
            Some(TileTouch { kind: Held::Lift(lift), .. }) => Some(&lift.window),
            _ => None,
        }
    }

    /// How far from its place `window` is drawn while it springs there.
    pub fn shift(&self, window: &Window, now: Instant) -> Point<f64, Logical> {
        self.shifts.iter().find(|(w, ..)| w == window).map_or_else(Point::default, |(_, x, y, _)| (x.value(now), y.value(now)).into())
    }

    /// How fast `window` springs to its place, screen px per second.
    fn shift_velocity(&self, window: &Window, now: Instant) -> Point<f64, Logical> {
        self.shifts.iter().find(|(w, ..)| w == window).map_or_else(Point::default, |(_, x, y, _)| (x.velocity(now), y.velocity(now)).into())
    }

    /// How big `window` is drawn while it settles from being held up, 1 at rest.
    pub fn scale(&self, window: &Window, now: Instant) -> f64 {
        self.shifts.iter().find(|(w, ..)| w == window).map_or(1.0, |(.., scale)| scale.value(now))
    }

    pub fn settling(&self, now: Instant) -> Vec<subline_ipc::Settling> {
        let thrown = |m: &Motion| match m {
            Motion::Spring { spring, thrown: true, .. } => spring.velocity.round() as i32,
            _ => 0,
        };
        self.shifts
            .iter()
            .map(|(w, x, y, scale)| subline_ipc::Settling { id: crate::state::window_id(w), scale: (scale.value(now) * 1000.0).round() as u32, thrown: [thrown(x), thrown(y)] })
            .collect()
    }

    pub fn carried(&self) -> Option<&Window> {
        self.carried.as_ref()
    }
}

impl Subline {
    /// What a tile must give each window: its app's minimum size, or the user's floor if larger.
    pub fn tile_needs(&self) -> impl Fn(&Window) -> (i32, i32) + 'static {
        let floor = (self.settings.number("tiles.min_width") as i32, self.settings.number("tiles.min_height") as i32);
        move |w| {
            let (app, _) = crate::pip::limits(w);
            (app.0.max(floor.0), app.1.max(floor.1))
        }
    }

    /// A new window, its minimum size just told, that its cell cannot fit goes to the next empty
    /// cell round the grid, or else into a new grid; the view follows it.
    pub fn tiles_overflow(&mut self, window: &Window) {
        if !self.settings.flag("tiles.overflow") || self.session.awaiting() > 0 {
            return;
        }
        let Some((cell, _)) = self.layout().locate(window) else { return };
        if !self.layout().cramped(cell, self.tile_needs()) {
            return;
        }
        match self.layout().empty_cell_after(cell) {
            Some(to) => {
                tracing::debug!(from = cell, to, "window overflows to a cell");
                let width = crate::layout::ColumnWidth::Full;
                self.layout_mut().place(window, to, 0, width, false);
                self.layout_mut().focus_window(window);
                self.home_gives_way();
                self.relayout();
            }
            None => {
                let Some(grid) = self.next_grid() else { return };
                tracing::debug!(grid, "window overflows to a new grid");
                self.move_window_to_grid(window, grid);
                if self.grid_of_window(window) == Some(grid) {
                    self.show_grid(grid);
                    self.layout_mut().focus_window(window);
                    self.relayout();
                }
            }
        }
    }

    pub fn lifting(&self) -> bool {
        self.lifted().is_some()
    }

    pub fn lifted(&self) -> Option<&Window> {
        self.desk().tiles.lifted()
    }

    /// How far from its place `window` is drawn while it springs there.
    pub fn tile_shift(&self, window: &Window) -> Point<f64, Logical> {
        self.desk().tiles.shift(window, self.frame)
    }

    /// In grid mode on the ribbon at rest, the line under `pos` of the current cell's: the
    /// nearest whose finger-wide band holds it.
    pub fn seam_at(&self, pos: Point<f64, Logical>) -> Option<(usize, Seam)> {
        if self.desk().shell.view != View::Ribbon || self.layout().grid().is_none() || self.drag.is_some() || self.edge.is_some() {
            return None;
        }
        let moving = self.desk().motion.0.is_moving() || self.desk().motion.1.is_moving();
        if moving || self.desk().camera.zoom(Instant::now()) < 0.999 || self.over_popup(pos) || self.fullscreen_over(pos) {
            return None;
        }
        let cell = self.layout().active_workspace();
        let origin = self.desk().grid_cells.get(cell)?.loc.to_f64();
        let half = self.mm(SEAM_MM) / 2.0;
        self.layout()
            .seams(cell)
            .into_iter()
            .filter_map(|seam| {
                let a = seam.area;
                let (along, across, from, len) = match seam.side_by_side {
                    true => (pos.y - origin.y, pos.x - origin.x, a.y, a.h),
                    false => (pos.x - origin.x, pos.y - origin.y, a.x, a.w),
                };
                let off = (across - seam.at as f64).abs();
                (off <= half && along >= from as f64 && along < (from + len) as f64).then_some((off, seam))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, seam)| (cell, seam))
    }

    fn over_popup(&self, pos: Point<f64, Logical>) -> bool {
        let over_dialog = self.dialogs.iter().any(|d| self.space.element_geometry(d).is_some_and(|g| g.to_f64().contains(pos)));
        over_dialog
            || self.space.elements().any(|w| {
                let Some(origin) = self.space.element_location(w).map(|l| l - w.geometry().loc) else { return false };
                w.surface_under(pos - origin.to_f64(), WindowSurfaceType::POPUP).is_some()
            })
    }

    /// Touches starting on a line between tiles are the shell's, and so is a lifted tile's.
    pub fn tiles_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                if self.desk().tiles.touch.is_some() {
                    return false;
                }
                let Some(pos) = self.denormalized(x, y) else { return false };
                let Some((cell, seam)) = self.seam_at(pos) else { return false };
                let Some(base) = self.layout_mut().seam_ratio(cell, seam.split) else { return false };
                self.desk_mut().tiles.snap = None;
                let velocity = VelocityTracker::new(self.recognizer.config.velocity_window_us);
                let press = LongPress::arm(&self.loop_handle, LONG_PRESS, (), |state, press, ()| state.seam_held(press));
                let drag = SeamDrag { cell, seam, base, press, moved: false, clamped: false, velocity };
                self.desk_mut().tiles.touch = Some(TileTouch { slot, start: pos, last: pos, kind: Held::Seam(drag) });
                self.request_redraw();
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self.desk().tiles.touch.as_ref().is_some_and(|t| t.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.desk().tiles.touch.is_some(),
        }
    }

    pub fn tiles_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Motion { x, y, .. } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                let Some(touch) = &mut self.desk_mut().tiles.touch else { return };
                touch.last = pos;
                let d = pos - touch.start;
                match &mut touch.kind {
                    Held::Lift(lift) => {
                        lift.velocity.0.push(t_us, pos.x);
                        lift.velocity.1.push(t_us, pos.y);
                        self.lift_move(pos);
                    }
                    Held::Seam(drag) => {
                        if !drag.moved && d.x.hypot(d.y) > threshold {
                            drag.moved = true;
                        }
                        if !drag.moved {
                            return;
                        }
                        let along = if drag.seam.side_by_side { d.x } else { d.y };
                        drag.velocity.push(t_us, along);
                        let len = if drag.seam.side_by_side { drag.seam.area.w } else { drag.seam.area.h } as f64;
                        let ratio = drag.base + along / len;
                        let min = crate::bsp::MIN_SHARE;
                        let clamped = !(min..=1.0 - min).contains(&ratio);
                        let tick = clamped != drag.clamped;
                        drag.clamped = clamped;
                        let (cell, split) = (drag.cell, drag.seam.split);
                        if tick {
                            self.haptic("tick");
                        }
                        if self.layout_mut().set_seam_ratio(cell, split, ratio) {
                            self.relayout_soon();
                        }
                    }
                }
            }
            TouchEvent::Up { .. } => {
                let Some(touch) = self.desk_mut().tiles.touch.take() else { return };
                match touch.kind {
                    Held::Lift(mut lift) => {
                        lift.velocity.0.push(t_us, touch.last.x);
                        lift.velocity.1.push(t_us, touch.last.y);
                        let velocity = (lift.velocity.0.velocity(), lift.velocity.1.velocity()).into();
                        self.lift_drop(lift, touch.last, velocity, true)
                    }
                    Held::Seam(drag) if drag.moved => {
                        let d = touch.last - touch.start;
                        let along = if drag.seam.side_by_side { d.x } else { d.y };
                        self.seam_release(&drag, along, drag.velocity.velocity());
                    }
                    Held::Seam(_) => self.seam_tap(touch.last),
                }
                self.request_redraw();
            }
            TouchEvent::Cancel => {
                let Some(touch) = self.desk_mut().tiles.touch.take() else { return };
                match touch.kind {
                    Held::Lift(lift) => self.lift_drop(lift, touch.last, Point::default(), false),
                    Held::Seam(drag) if drag.moved => {
                        let d = touch.last - touch.start;
                        self.seam_release(&drag, if drag.seam.side_by_side { d.x } else { d.y }, 0.0);
                    }
                    Held::Seam(_) => {}
                }
                self.request_redraw();
            }
            _ => {}
        }
    }

    /// The line springs to the nearest sixth of its split from where the fingers' speed takes it.
    fn seam_release(&mut self, drag: &SeamDrag, along: f64, velocity: f64) {
        let config = &self.recognizer.config;
        let (decel, omega) = (config.projection_decel_s, config.spring_omega);
        let len = if drag.seam.side_by_side { drag.seam.area.w } else { drag.seam.area.h } as f64;
        let Some(now_ratio) = self.layout_mut().seam_ratio(drag.cell, drag.seam.split) else { return };
        let min = crate::bsp::MIN_SHARE;
        let aim = (drag.base + projected(along, velocity, decel) / len).clamp(min, 1.0 - min);
        let target = ((aim * 6.0).round() / 6.0).clamp(min, 1.0 - min);
        let mut slide = Slide::at(now_ratio);
        let inside = (min..=1.0 - min).contains(&(drag.base + along / len));
        slide.go(target, if inside { velocity / len } else { 0.0 }, Instant::now(), omega);
        self.desk_mut().tiles.snap = Some((drag.cell, drag.seam.split, slide));
        self.request_redraw();
    }

    /// Two taps on a line maximize the focused tile.
    fn seam_tap(&mut self, pos: Point<f64, Logical>) {
        let now = Instant::now();
        let near = self.mm(SEAM_MM);
        match self.desk_mut().tiles.last_tap.take() {
            Some((at, last)) if now.duration_since(at) < DOUBLE_TAP && (pos - last).x.hypot((pos - last).y) < near => {
                self.tiles_maximize();
            }
            _ => self.desk_mut().tiles.last_tap = Some((now, pos)),
        }
    }

    fn seam_held(&mut self, press: LongPress) {
        let Some(TileTouch { slot, start, kind: Held::Seam(drag), .. }) = &self.desk().tiles.touch else { return };
        if drag.press != press || drag.moved {
            return;
        }
        let (slot, start) = (*slot, *start);
        let Some(window) = self.window_at(start).filter(|w| self.layout().windows().any(|r| r == w)) else { return };
        self.desk_mut().tiles.last_tap = None;
        self.tiles_lift(slot, window, start);
    }

    /// The tile comes up under the finger at `pos`, keeping where the finger holds it.
    pub fn tiles_lift(&mut self, slot: u32, window: Window, pos: Point<f64, Logical>) {
        let Some(rect) = self.tile_rect(&window) else { return };
        let rect = Rectangle::new(rect.loc + self.tile_shift(&window), rect.size);
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let mut scale = Slide::at(self.desk().tiles.scale(&window, now));
        scale.go(LIFT, 0.0, now, omega);
        self.desk_mut().tiles.shifts.retain(|(w, ..)| *w != window);
        let window_us = self.recognizer.config.velocity_window_us;
        let velocity = (VelocityTracker::new(window_us), VelocityTracker::new(window_us));
        let lift = Lift { window, grab: rect.loc - pos, size: rect.size, scale, target: None, armed: true, velocity };
        self.desk_mut().tiles.touch = Some(TileTouch { slot, start: pos, last: pos, kind: Held::Lift(lift) });
        self.haptic("tick");
        self.lift_move(pos);
    }

    fn lift_move(&mut self, pos: Point<f64, Logical>) {
        let Some(window) = self.lifted().cloned() else { return };
        if self.desk().shell.view == View::Ribbon {
            self.lift_edge(pos);
        }
        let target = self.tile_target(pos, Some(&window));
        let Some(TileTouch { kind: Held::Lift(lift), .. }) = &mut self.desk_mut().tiles.touch else { return };
        let changed = lift.target.as_ref().map(|t| (&t.landing, t.grid)) != target.as_ref().map(|t| (&t.landing, t.grid));
        lift.target = target;
        if changed {
            self.haptic("tick");
        }
        self.request_redraw();
    }

    /// Held at the screen's edge on the ribbon, the grid slides to the cell beyond it, as a
    /// swipe would; it does again only after the finger has left the edges.
    fn lift_edge(&mut self, pos: Point<f64, Logical>) {
        let Some(view) = self.viewport().map(|v| v.to_f64()) else { return };
        let edge = self.mm(EDGE_MM);
        let top = view.loc.y + self.insets().top as f64;
        let toward = if pos.x < view.loc.x + edge {
            Some((true, -1))
        } else if pos.x > view.loc.x + view.size.w - edge {
            Some((true, 1))
        } else if pos.y < top + edge {
            Some((false, -1))
        } else if pos.y > view.loc.y + view.size.h - edge {
            Some((false, 1))
        } else {
            None
        };
        let Some(TileTouch { kind: Held::Lift(lift), .. }) = &mut self.desk_mut().tiles.touch else { return };
        let Some((horizontal, delta)) = toward else {
            lift.armed = true;
            return;
        };
        if !lift.armed {
            return;
        }
        lift.armed = false;
        if self.layout_mut().go(horizontal, delta) {
            self.haptic("tick");
            self.relayout();
        }
    }

    /// Let go: the tile lands where it was held over, or goes back to its place, at the finger's
    /// speed and settling to its size.
    fn lift_drop(&mut self, lift: Lift, pos: Point<f64, Logical>, velocity: Point<f64, Logical>, commit: bool) {
        let target = if commit { self.tile_target(pos, Some(&lift.window)) } else { None };
        if let Some(grid) = target.as_ref().and_then(|t| t.grid) {
            self.move_window_to_grid(&lift.window, grid);
            return;
        }
        let landing = target.map(|t| t.landing);
        let now = Instant::now();
        let s = lift.scale.value(now);
        let mut before = self.drawn_tiles();
        before.retain(|(w, ..)| *w != lift.window);
        before.push((lift.window.clone(), pos + lift.grab.upscale(s), velocity));
        let landed = landing.is_some_and(|l| self.layout_mut().drop_window(&lift.window, &l));
        tracing::debug!(landed, "tile dropped");
        if !landed {
            self.layout_mut().focus_window(&lift.window);
        }
        self.relayout();
        self.shell_changed();
        let mut scale = lift.scale;
        scale.aim(1.0, now, self.recognizer.config.spring_omega);
        self.desk_mut().tiles.shifts.push((lift.window, Motion::Still, Motion::Still, scale));
        self.tiles_spring_from(before);
    }

    /// The focused tile fills its cell, or goes back, springing from where it was.
    pub fn tiles_maximize(&mut self) {
        let before = self.drawn_tiles();
        if self.layout_mut().toggle_maximize() {
            self.relayout();
            self.tiles_spring_from(before);
        }
    }

    /// The focused window moved by `step`; one carried into another cell stays where it was
    /// drawn while the cells slide, and springs to its tile with them. Whether the layout
    /// changed and is still to be laid out.
    pub fn tiles_carry(&mut self, step: impl FnOnce(&mut Layout<Window>) -> bool) -> bool {
        let carry = self.settings.flag("moves.carry") && self.layout().grid().is_some() && self.desk().shell.view == View::Ribbon;
        let cell = self.layout().active_workspace();
        let was = self.layout().active_window().filter(|_| carry).and_then(|w| Some((w.clone(), self.tile_rect(w)?.loc + self.tile_shift(w))));
        if !step(self.layout_mut()) {
            return false;
        }
        let Some((window, at)) = was.filter(|(w, _)| self.layout().active_workspace() != cell && self.layout().active_window() == Some(w)) else { return true };
        self.relayout();
        self.tiles_spring_from(vec![(window.clone(), at, Point::default())]);
        let tiles = &mut self.desk_mut().tiles;
        tiles.carried = tiles.shifts.iter().any(|(w, ..)| *w == window).then_some(window);
        false
    }

    /// `change` adds a window to `grid` or takes one away and lays out anew; the other windows
    /// of the display showing it spring from where they were drawn to their new places (their
    /// sizes are the apps' to redraw). Not while a restored session's windows come back one by
    /// one into their saved places.
    pub fn tiles_change<T>(&mut self, grid: usize, change: impl FnOnce(&mut Self) -> T) -> T {
        let display = self.display_of_grid(grid).filter(|_| self.session.awaiting() == 0);
        let before = display.map(|i| {
            self.with_display_at(i, |s| {
                let lifted = s.lifted().cloned();
                let mut before = s.drawn_tiles();
                before.retain(|(w, ..)| Some(w) != lifted.as_ref());
                before
            })
        });
        let out = change(self);
        if let (Some(i), Some(before)) = (display, before)
            && i < self.displays.list.len()
        {
            self.with_display_at(i, |s| s.tiles_spring_from(before));
        }
        out
    }

    /// Every window's corner as drawn now, and how fast it moves.
    fn drawn_tiles(&self) -> Vec<(Window, Point<f64, Logical>, Point<f64, Logical>)> {
        let now = Instant::now();
        let tiles = &self.desk().tiles;
        self.layout().windows().filter_map(|w| Some((w.clone(), self.tile_rect(w)?.loc + self.tile_shift(w), tiles.shift_velocity(w, now)))).collect()
    }

    /// Windows whose place changed are drawn where they were and spring to the new place,
    /// keeping their speed.
    fn tiles_spring_from(&mut self, before: Vec<(Window, Point<f64, Logical>, Point<f64, Logical>)>) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        for (window, was, velocity) in before {
            let Some(rect) = self.tile_rect(&window) else { continue };
            let d = was - rect.loc;
            let tiles = &mut self.desk_mut().tiles;
            let scale = tiles.shifts.iter().find(|(w, ..)| *w == window).map_or(Slide::at(1.0), |(.., scale)| *scale);
            tiles.shifts.retain(|(w, ..)| *w != window);
            if d.x.abs().max(d.y.abs()) < SETTLED_PX && velocity.x.abs().max(velocity.y.abs()) < SETTLED_PX * omega && !scale.motion.is_moving() {
                continue;
            }
            let (mut x, mut y) = (Motion::Drag { offset: d.x }, Motion::Drag { offset: d.y });
            x.release(velocity.x, now, omega);
            y.release(velocity.y, now, omega);
            tiles.shifts.push((window, x, y, scale));
        }
        self.request_redraw();
    }

    /// What is under `pos` on the display at hand to drop `lifted` on.
    pub fn tile_target(&self, pos: Point<f64, Logical>, lifted: Option<&Window>) -> Option<Target> {
        let here = self.current_index()?;
        self.scene()?.tile_target(pos, lifted, || Some(self.grid_facts(here)))
    }

    /// A window from the dock, launched to go to `landing` when it comes.
    pub fn tiles_open(&mut self, app: usize, landing: Landing<Window>) {
        self.desk_mut().tiles.pending = Some((Instant::now(), landing));
        self.app_launch(app, None);
    }

    /// Where a new window goes, if the dock sent it somewhere.
    pub fn tiles_take_pending(&mut self) -> Option<Landing<Window>> {
        self.desk_mut().tiles.pending.take().filter(|(at, _)| at.elapsed() < OPEN_WAIT).map(|(_, l)| l)
    }
}

impl Tiles {
    /// The shifts spring on and a lifted tile grows; a line let go springs to its sixth. What
    /// the line's split is to become, if anything: cell, split, ratio, and whether it is there.
    pub fn tick(&mut self, now: Instant) -> Option<(usize, usize, f64, bool)> {
        self.shifts.retain_mut(|(_, x, y, scale)| {
            let moving = x.tick(now, SETTLED_PX) | y.tick(now, SETTLED_PX);
            !scale.settled(now, crate::motion::SETTLED) || moving
        });
        if self.carried.as_ref().is_some_and(|c| !self.shifts.iter().any(|(w, ..)| w == c)) {
            self.carried = None;
        }
        if let Some(TileTouch { kind: Held::Lift(lift), .. }) = &mut self.touch {
            lift.scale.settled(now, crate::motion::SETTLED);
        }
        let (cell, split, slide) = self.snap.as_mut()?;
        let (cell, split, target) = (*cell, *split, slide.target);
        let done = slide.settled(now, SNAP_SETTLED);
        let ratio = if done { target } else { slide.value(now) };
        if done {
            self.snap = None;
        }
        Some((cell, split, ratio, done))
    }

    /// The line still springing, put where it is going at once: cell, split, ratio.
    pub fn snap_now(&mut self) -> Option<(usize, usize, f64)> {
        self.snap.take().map(|(cell, split, slide)| (cell, split, slide.target))
    }

    pub fn animating(&self) -> bool {
        !self.shifts.is_empty() || self.snap.is_some() || matches!(&self.touch, Some(TileTouch { kind: Held::Lift(l), .. }) if l.scale.motion.is_moving())
    }

    /// The touched line, the lifted tile with its shadow, and where it (or a dock icon) would land.
    pub fn render<R>(&mut self, scene: &Scene, draw: &mut Draw<R>, blurred: Option<&crate::wallpaper::Blurred>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let now = scene.frame;
        let Draw { renderer, paint, scale, .. } = draw;
        let (renderer, paint, scale) = (&mut **renderer, &mut **paint, *scale);
        let mut elements = Vec::new();
        let [r, g, b] = scene.settings.focus_border_color();
        let lifted = match &self.touch {
            Some(TileTouch { last, kind: Held::Lift(lift), .. }) => Some((lift.window.clone(), *last, lift.grab, lift.size, lift.scale.value(now), lift.target.clone())),
            _ => None,
        };
        let hole = lifted.as_ref().and_then(|(window, .., s, _)| Some((scene.tile_rect(window)?, ((s - 1.0) / (LIFT - 1.0)).clamp(0.0, 1.0) as f32)));
        if let Some((window, last, grab, size, s, _)) = &lifted {
            let rect = Rectangle::new(*last + grab.upscale(*s), size.upscale(*s));
            elements.extend(lifted_elements(scene.space, renderer, window, rect, lifted_alpha(*s), scale));
            let spread = SHADOW_SPREAD * ((s - 1.0) / (LIFT - 1.0)).clamp(0.0, 1.0);
            let shadow = Rectangle::new(rect.loc + Point::from((-spread / 2.0, spread / 2.0)), (rect.size.w + spread, rect.size.h + spread).into()).to_i32_round::<i32>();
            let baked = size.to_i32_round::<i32>();
            elements.extend(paint.rounded(baked, RADIUS_SMALL, role(Role::WindowsShadow), scale).shell_sized(renderer, shadow.loc, shadow.size, scale, 1.0));
        }
        let target = lifted.and_then(|l| l.5).or_else(|| self.dock_target.clone());
        if let Some(target) = target {
            let rect = target.preview.to_i32_round::<i32>();
            let a = PREVIEW_ALPHA;
            let color = [(r as f64 * a) as u8, (g as f64 * a) as u8, (b as f64 * a) as u8, (255.0 * a) as u8];
            let radius = RADIUS_SMALL.min(rect.size.w / 2).min(rect.size.h / 2);
            elements.extend(paint.rounded(rect.size, radius, color, scale).shell(renderer, rect.loc, scale, 1.0));
        }
        if let Some(line) = self.seam_line(scene) {
            let buffer = self.line.get_or_insert_with(|| SolidColorBuffer::new((1, 1), [0.0; 4]));
            buffer.update(line.size, [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]);
            elements.push(ShellElement::Solid(SolidColorRenderElement::from_buffer(buffer, line.loc.to_physical_precise_round(scale), scale, 1.0, Kind::Unspecified)));
        }
        // The place left looks like an empty cell, coming in as the tile lifts; a cell's own
        // name or pattern is not for it.
        if let Some((hole, shown)) = hole {
            let chosen = match scene.settings.choice("overview.lifted_style") {
                "follow" => scene.settings.choice("overview.empty_style"),
                own => own,
            };
            let style = match crate::empty_art::Style::of(chosen) {
                crate::empty_art::Style::Cover | crate::empty_art::Style::Pattern => crate::empty_art::Style::Translucent,
                style => style,
            };
            let pane = crate::empty_art::Pane { style, index: 0, settled: hole.size.to_i32_round(), resting: !self.animating(), blurred };
            elements.extend(pane.elements(paint, renderer, scene.settings, scene.viewport, hole, scale, shown));
        }
        elements
    }

    /// The line being dragged, or springing into place, on screen.
    fn seam_line(&self, scene: &Scene) -> Option<Rectangle<i32, Logical>> {
        let (cell, split) = match (&self.touch, &self.snap) {
            (Some(TileTouch { kind: Held::Seam(drag), .. }), _) => (drag.cell, drag.seam.split),
            (_, Some((cell, split, _))) => (*cell, *split),
            _ => return None,
        };
        let seam = scene.layout.seams(cell).into_iter().find(|s| s.split == split)?;
        let origin = scene.grid_cells.get(cell)?.loc;
        let a = seam.area;
        Some(match seam.side_by_side {
            true => Rectangle::new((origin.x + seam.at - LINE / 2, origin.y + a.y).into(), (LINE, a.h).into()),
            false => Rectangle::new((origin.x + a.x, origin.y + seam.at - LINE / 2).into(), (a.w, LINE).into()),
        })
    }
}

/// How opaque a tile held up to `scale` is drawn.
pub fn lifted_alpha(scale: f64) -> f32 {
    1.0 - (1.0 - LIFTED_ALPHA) * ((scale - 1.0) / (LIFT - 1.0)).clamp(0.0, 1.0) as f32
}

fn lifted_elements<R>(space: &Space<Window>, renderer: &mut R, window: &Window, rect: Rectangle<f64, Logical>, alpha: f32, scale: f64) -> Vec<ShellElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Send + 'static,
{
    let Some(geometry) = space.element_geometry(window) else { return Vec::new() };
    let zoom = rect.size.w / geometry.size.w.max(1) as f64;
    let scale = smithay::utils::Scale::from(scale);
    let target = rect.loc - window.geometry().loc.to_f64().upscale(zoom);
    let origin = target.to_physical_precise_round(scale);
    window
        .render_elements::<WaylandSurfaceRenderElement<R>>(renderer, origin, scale, alpha)
        .into_iter()
        .map(|e| ShellElement::Window(RescaleRenderElement::from_element(e, origin, zoom)))
        .collect()
}

/// The tiles of a display, for the frame.
impl Subline {
    /// Display `here`'s tiles move on; a line springing into place moves its split, and the
    /// grid is laid out anew.
    pub fn tiles_tick(&mut self, here: &Here, now: Instant) {
        let Some((cell, split, ratio, done)) = self.displays.list[here.display].desk.tiles.tick(now) else { return };
        if self.grids.get_mut(here.grid).set_seam_ratio(cell, split, ratio) || done {
            self.relayout();
        }
    }

    pub fn tiles_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        self.parts(here, |p| {
            let Desk { tiles, shell, camera, motion, cells, grid_cells, overview, wallpaper, .. } = &mut *p.desk;
            let scene = Scene::new(&p.cx, p.cx.stamp, p.cx.layout, p.cx.settings, p.drag, shell, camera, motion, cells, grid_cells, overview, p.space, p.dialogs);
            tiles.render(&scene, &mut crate::surfaces::draw!(p, renderer, scale), wallpaper.blurred.as_deref())
        })
    }
}

impl Scene<'_> {
    /// What is under `pos` to drop `lifted` (a new window from the dock if none) on: a tile, by
    /// the part of it held over; an empty cell; a row of the overview's workspace list. Nothing
    /// over the tile itself, the strip, or the dock.
    pub fn tile_target(&self, pos: Point<f64, Logical>, lifted: Option<&Window>, facts: impl FnOnce() -> Option<crate::overview::GridFacts>) -> Option<Target> {
        let view = self.viewport.to_f64();
        if self.view == View::Home || pos.y < view.loc.y + self.insets.top as f64 {
            return None;
        }
        if lifted.is_some()
            && let Some(chip) = self.grid_rows(facts).iter().flat_map(|(_, _, chips)| chips.iter()).find(|c| c.rect.to_f64().contains(pos)).cloned()
        {
            return (chip.grid != self.grid).then(|| Target { landing: Landing::Into(0), preview: chip.rect.to_f64(), grid: Some(chip.grid) });
        }
        if self.dock && pos.y > view.loc.y + view.size.h - crate::dock::DOCK_H as f64 {
            return None;
        }
        let layout = self.layout;
        let grid = layout.grid().is_some();
        let from = lifted.and_then(|w| layout.locate(w));
        if self.view == View::Overview {
            for row in self.workspace_rows().iter() {
                if !row.row.to_f64().contains(pos) {
                    continue;
                }
                let landing = match grid {
                    true if from.is_some_and(|(cell, _)| cell == row.index) => return None,
                    true => Landing::Into(row.index),
                    false => Landing::Column { workspace: row.index, column: row.windows.len() },
                };
                return Some(Target { landing, preview: row.row.to_f64(), grid: None });
            }
        }
        for (window, rect) in self.overview_tiles() {
            if !rect.contains(pos) {
                continue;
            }
            if Some(&window) == lifted {
                return None;
            }
            let (u, v) = ((pos.x - rect.loc.x) / rect.size.w, (pos.y - rect.loc.y) / rect.size.h);
            if !grid {
                let (workspace, at) = layout.locate(&window)?;
                let after = u >= 0.5;
                let column = at + after as usize;
                if from.is_some_and(|(ws, i)| ws == workspace && (column == i || column == i + 1)) {
                    return None;
                }
                let x = if after { rect.loc.x + rect.size.w } else { rect.loc.x };
                let mark = Rectangle::new((x - COLUMN_MARK / 2.0, rect.loc.y).into(), (COLUMN_MARK, rect.size.h).into());
                return Some(Target { landing: Landing::Column { workspace, column }, preview: mark, grid: None });
            }
            let middle = (u - 0.5).abs() < MIDDLE && (v - 0.5).abs() < MIDDLE;
            let landing = match (middle, lifted) {
                (true, Some(_)) => Landing::Swap(window),
                (true, None) => Landing::Share(window),
                (false, _) => {
                    let sides = [(u, Dir::Left), (1.0 - u, Dir::Right), (v, Dir::Up), (1.0 - v, Dir::Down)];
                    let side = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, d)| d)?;
                    Landing::Beside(window, side)
                }
            };
            let (cell, place) = layout.drop_rect(lifted, &landing)?;
            return Some(Target { preview: self.cell_place(cell, place)?, landing, grid: None });
        }
        let (cell, rect) = self.empty_cells().into_iter().find(|(_, r)| r.contains(pos))?;
        if from.is_some_and(|(c, _)| c == cell) {
            return None;
        }
        Some(Target { landing: Landing::Into(cell), preview: rect, grid: None })
    }

    /// A place in cell `cell` (cell coordinates) where the camera shows it.
    fn cell_place(&self, cell: usize, place: crate::bsp::Rect) -> Option<Rectangle<f64, Logical>> {
        let cell_rect = self.grid_cells.get(cell)?.to_f64();
        let place = place.to_f64().to_smithay();
        let rect = Rectangle::new(cell_rect.loc + place.loc, place.size);
        Some(self.zoomed(rect, cell_rect.loc + cell_rect.size.downscale(2.0).to_point(), Instant::now()))
    }
}
