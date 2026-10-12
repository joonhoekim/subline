use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    desktop::Window,
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::{Axis, TouchEvent, VelocityTracker, projected, rubber_band};
use subline_ipc::View;

use crate::{
    motion::{Motion, Slide},
    ipc::ipc_window,
    render::ShellElement,
    state::Subline,
    text::Block,
};

const LABEL_H: i32 = 36;
const LABEL_ICON: i32 = 20;
const LABEL_PAD: i32 = 8;
const TITLE_FONT: f32 = 13.0;
const CLOSE_D: i32 = 24;
const CLOSE_INSET: i32 = (LABEL_H - CLOSE_D) / 2;
/// The least a button takes for a finger, whatever is drawn.
const TARGET_MM: f64 = 9.0;
const CLOSE_FONT: f32 = 18.0;
const WS_CLOSE_D: i32 = 32;
const WS_MARGIN: i32 = 8;
const WS_ROW_H: i32 = 44;
const WS_ROW_GAP: i32 = 6;
const WS_PAD: i32 = 6;
const WS_TEXT_GAP: i32 = 10;
const WS_ROW_MIN_W: i32 = 180;
const WS_ROW_MAX_W: i32 = 220;
const WS_FONT: f32 = 16.0;
/// A display's name before its row of grid buttons.
const DISPLAY_W: i32 = 84;
const DISPLAY_FONT: f32 = 13.0;
const LONG_PRESS: Duration = Duration::from_millis(500);
const HINT_TIME: Duration = Duration::from_millis(1500);
const WHITE: [u8; 4] = [235, 235, 235, 255];
// Premultiplied.
const BUTTON_BG: [u8; 4] = [24, 24, 26, 220];
const RAISED_BG: [u8; 4] = [66, 67, 72, 240];
const CLOSING: [u8; 4] = [192, 48, 48, 255];
const CURRENT_BG: [u8; 4] = [52, 92, 150, 235];
const EMPTY_CELL: [u8; 4] = [40, 42, 48, 255];
const CELL_RADIUS: i32 = 12;
/// A grid too big to fit at this is panned instead.
const WHOLE_MIN_ZOOM: f64 = 0.1;

#[derive(Debug, Clone)]
pub struct ShellTouch {
    slot: u32,
    start: Point<f64, Logical>,
    last: Point<f64, Logical>,
    axis: Option<Axis>,
    base: f64,
    velocity: VelocityTracker,
    /// A grid pans both ways: the other axis' start and speed.
    cross: Option<(f64, VelocityTracker)>,
    target: Target,
    /// Home being pulled up over an empty cell's content, or back down: where the raise started.
    raise: Option<f64>,
    pressed: Instant,
}

#[derive(Debug, Clone)]
enum Target {
    Empty,
    Tile(Window),
    TileClose(Window),
    Workspace(usize),
    /// An empty grid cell.
    Cell(usize),
    /// One of the grids' buttons.
    Grid(usize),
    /// The button that makes a new grid here.
    NewGrid,
    /// A grid's button being dragged to another display's row.
    GridDrag(usize),
    Settings,
    WorkspaceClose { index: usize, windows: Vec<Window>, at: Instant, done: bool },
}

pub(crate) struct WorkspaceRow {
    pub index: usize,
    pub windows: Vec<Window>,
    title: String,
    pub row: Rectangle<i32, Logical>,
    close: Rectangle<f64, Logical>,
    hit: Rectangle<f64, Logical>,
    current: bool,
}

/// A grid's button; `new` is the one that makes grid `grid`.
pub(crate) struct Chip {
    pub grid: usize,
    pub new: bool,
    pub rect: Rectangle<i32, Logical>,
}

#[derive(Debug, Default)]
pub struct Overview {
    /// How far the whole view is panned off the grid's middle, in screen pixels.
    pan: (Slide, Slide),
    /// A close button let go too soon: its row's fill going back.
    hint: Option<(usize, Instant, Slide)>,
}

impl Subline {
    pub fn shell_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, x, y } if self.shell_touch.is_none() => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let window = self.recognizer.config.velocity_window_us;
                let target = self.overview_target(pos);
                let pressed = Instant::now();
                if let Target::WorkspaceClose { at, .. } = target {
                    let _ = self.loop_handle.insert_source(Timer::from_duration(LONG_PRESS), move |_, _, state| {
                        state.workspace_close_held(at);
                        TimeoutAction::Drop
                    });
                }
                if let Target::Tile(_) = target {
                    let _ = self.loop_handle.insert_source(Timer::from_duration(LONG_PRESS), move |_, _, state| {
                        state.overview_tile_held(pressed);
                        TimeoutAction::Drop
                    });
                }
                self.shell_touch = Some(ShellTouch {
                    slot,
                    start: pos,
                    last: pos,
                    axis: None,
                    base: 0.0,
                    velocity: VelocityTracker::new(window),
                    cross: None,
                    target,
                    raise: None,
                    pressed,
                });
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let Some(mut touch) = self.shell_touch.take().filter(|t| t.slot == slot) else { return };
                touch.last = pos;
                let d = pos - touch.start;
                let home = self.shell.view == View::Home;
                let moved = d.x.hypot(d.y) > self.mm(self.recognizer.config.move_threshold_mm);
                if let Target::Grid(grid) = touch.target
                    && moved
                    && self.screens.list.len() > 1
                {
                    touch.target = Target::GridDrag(grid);
                }
                if let Target::GridDrag(_) = touch.target {
                    self.request_redraw();
                    self.shell_touch = Some(touch);
                    return;
                }
                if touch.axis.is_none() && moved {
                    let axis = if d.x.abs() >= d.y.abs() { Axis::Horizontal } else { Axis::Vertical };
                    touch.axis = Some(axis);
                    touch.target = Target::Empty;
                    if home && axis == Axis::Vertical && let Some(base) = self.empty_drag_begin(d.y > 0.0) {
                        touch.raise = Some(base);
                    } else if home {
                        touch.base = self.home_drag_begin();
                    } else if self.shell.whole {
                        let now = Instant::now();
                        touch.base = self.whole_pan_slide(axis).value(now);
                        let base = self.whole_pan_slide(other(axis)).value(now);
                        touch.cross = Some((base, VelocityTracker::new(self.recognizer.config.velocity_window_us)));
                    } else {
                        let motion = self.motion_mut(axis);
                        touch.base = motion.value(Instant::now());
                        *motion = Motion::Drag { offset: touch.base };
                        if self.ribbon.grid().is_some() {
                            let motion = self.motion_mut(other(axis));
                            let base = motion.value(Instant::now());
                            *motion = Motion::Drag { offset: base };
                            touch.cross = Some((base, VelocityTracker::new(self.recognizer.config.velocity_window_us)));
                        }
                    }
                }
                if let Some(base) = touch.raise {
                    touch.velocity.push(t_us, d.y);
                    self.empty_drag(base, d.y);
                } else if home {
                    if touch.axis == Some(Axis::Vertical) {
                        touch.velocity.push(t_us, d.y);
                        self.home_drag(touch.base, d.y);
                    }
                } else if let Some(axis) = touch.axis
                    && self.shell.whole
                {
                    touch.velocity.push(t_us, along(axis, d));
                    self.whole_pan_hold(axis, touch.base + along(axis, d));
                    if let Some((base, velocity)) = &mut touch.cross {
                        velocity.push(t_us, along(other(axis), d));
                        let base = *base;
                        self.whole_pan_hold(other(axis), base + along(other(axis), d));
                    }
                    self.request_redraw();
                } else if let Some(axis) = touch.axis {
                    let moved = along(axis, d) / self.pan_zoom(axis, Instant::now());
                    touch.velocity.push(t_us, moved);
                    if let Motion::Drag { offset } = self.motion_mut(axis) {
                        *offset = touch.base + moved;
                    }
                    if let Some((base, velocity)) = &mut touch.cross {
                        let across = along(other(axis), d) / self.pan_zoom(other(axis), Instant::now());
                        velocity.push(t_us, across);
                        if let Motion::Drag { offset } = self.motion_mut(other(axis)) {
                            *offset = *base + across;
                        }
                    }
                    self.relayout();
                }
                self.shell_touch = Some(touch);
            }
            TouchEvent::Up { slot } => {
                let Some(touch) = self.shell_touch.take().filter(|t| t.slot == slot) else { return };
                match (&touch.axis, &touch.target) {
                    (_, Target::GridDrag(grid)) => {
                        if let Some((display, _, _)) = self.grid_rows().into_iter().find(|(_, band, _)| band.to_f64().contains(touch.last)) {
                            self.give_grid(*grid, display);
                        }
                        self.request_redraw();
                    }
                    (None, _) => self.shell_tap(touch.last, touch.target),
                    _ if touch.raise.is_some() => self.empty_drag_end(touch.velocity.velocity()),
                    (Some(Axis::Vertical), _) if self.shell.view == View::Home => self.home_drag_end(touch.velocity.velocity()),
                    (Some(_), _) if self.shell.view == View::Home => {}
                    (Some(axis), _) if self.shell.whole => {
                        if let Some((_, velocity)) = &touch.cross {
                            self.whole_pan_release(other(*axis), velocity.velocity());
                        }
                        self.whole_pan_release(*axis, touch.velocity.velocity());
                    }
                    (Some(axis), _) => {
                        let now = Instant::now();
                        let d = touch.last - touch.start;
                        if let Some((_, velocity)) = &touch.cross {
                            self.shell_pan_end(other(*axis), along(other(*axis), d) / self.pan_zoom(other(*axis), now), velocity.velocity());
                        }
                        self.shell_pan_end(*axis, along(*axis, d) / self.pan_zoom(*axis, now), touch.velocity.velocity());
                    }
                }
            }
            TouchEvent::Cancel => match self.shell_touch.take() {
                Some(ShellTouch { raise: Some(_), .. }) => self.empty_drag_end(0.0),
                _ => {}
            },
            _ => {}
        }
    }

    fn overview_target(&self, pos: Point<f64, Logical>) -> Target {
        if self.shell.view != View::Overview {
            return Target::Empty;
        }
        if self.settings_row().is_some_and(|r| r.to_f64().contains(pos)) {
            return Target::Settings;
        }
        if let Some(chip) = self.grid_chips().into_iter().find(|c| c.rect.to_f64().contains(pos)) {
            return if chip.new { Target::NewGrid } else { Target::Grid(chip.grid) };
        }
        for row in self.workspace_rows() {
            if !row.windows.is_empty() && row.hit.contains(pos) {
                return Target::WorkspaceClose { index: row.index, windows: row.windows, at: Instant::now(), done: false };
            }
            if row.row.to_f64().contains(pos) {
                return Target::Workspace(row.index);
            }
        }
        let tiles = self.overview_tiles();
        if self.settings.flag("overview.labels")
            && let Some((window, _)) = tiles.iter().find(|(_, r)| self.tile_close(*r).1.contains(pos))
        {
            return Target::TileClose(window.clone());
        }
        if let Some((window, _)) = tiles.into_iter().find(|(_, r)| r.contains(pos)) {
            return Target::Tile(window);
        }
        match self.empty_cells().into_iter().find(|(_, r)| r.contains(pos)) {
            Some((index, _)) => Target::Cell(index),
            None => Target::Empty,
        }
    }

    fn shell_tap(&mut self, pos: Point<f64, Logical>, target: Target) {
        match target {
            Target::TileClose(window) => {
                window.toplevel().unwrap().send_close();
                return;
            }
            Target::Tile(window) => {
                self.ribbon.focus_window(&window);
            }
            Target::WorkspaceClose { index, at, done, .. } => {
                if !done {
                    let now = Instant::now();
                    let mut fill = Slide::at(hold_fraction(at, now));
                    fill.go(0.0, 0.0, now, self.recognizer.config.spring_omega);
                    self.overview.hint = Some((index, now + HINT_TIME, fill));
                    self.wake_at(now + HINT_TIME);
                }
                return;
            }
            Target::Settings => {
                self.set_view(View::Ribbon);
                self.relayout();
                self.open_settings();
                return;
            }
            Target::Workspace(index) => {
                if self.ribbon.focus_workspace_at(index) {
                    self.relayout();
                }
                return;
            }
            Target::Cell(index) => {
                self.ribbon.focus_workspace_at(index);
            }
            Target::Grid(grid) => {
                self.show_grid(grid);
                return;
            }
            Target::NewGrid => {
                self.show_new_grid();
                return;
            }
            Target::GridDrag(_) => return,
            Target::Empty => {}
        }
        if self.shell.view == View::Home {
            if self.empty_shown() {
                if self.empty_content() == crate::empty::Content::Cover && self.cover_hint().is_some_and(|r| r.to_f64().contains(pos)) {
                    self.empty_raise(true, 0.0);
                }
                return;
            }
            if let Some(app) = self.home_app_at(pos) {
                self.home_launch(app);
                return;
            }
            if self.home_search_tap(pos) {
                return;
            }
            if self.empty_applies() {
                self.empty_raise(false, 0.0);
                return;
            }
        }
        self.set_view(View::Ribbon);
        self.relayout();
    }

    /// A pan can carry over several columns, workspaces or cells: the overview is for going far.
    /// `along_now` and `velocity` are in the ribbon's own pixels.
    fn shell_pan_end(&mut self, axis: Axis, along_now: f64, velocity: f64) {
        let config = &self.recognizer.config;
        let (decel, omega, fraction) = (config.projection_decel_s, config.spring_omega, config.commit_fraction);
        let mut remaining = projected(along_now, velocity, decel);
        let towards = if remaining < 0.0 { 1 } else { -1 };
        loop {
            let step = match axis {
                Axis::Horizontal => match self.ribbon.neighbor_column_width(towards) {
                    Some(width) => width.pixels(self.extent(axis) as i32) as f64,
                    None => break,
                },
                Axis::Vertical if self.ribbon.has_neighbor_workspace(towards) => self.extent(axis),
                Axis::Vertical => break,
            };
            if remaining.abs() < step * fraction {
                break;
            }
            self.ribbon.go(axis == Axis::Horizontal, towards);
            remaining -= step * -(towards as f64);
        }
        self.motion_mut(axis).release(velocity, Instant::now(), omega);
        self.relayout();
    }

    /// A tile held still is lifted to be put elsewhere; the finger is the lifted tile's now.
    fn overview_tile_held(&mut self, at: Instant) {
        let Some(ShellTouch { target: Target::Tile(window), axis: None, pressed, slot, last, .. }) = &self.shell_touch else { return };
        if *pressed != at || self.shell.view != View::Overview {
            return;
        }
        let (window, slot, last) = (window.clone(), *slot, *last);
        self.shell_touch = None;
        self.tiles_lift(slot, window, last);
    }

    fn workspace_close_held(&mut self, at: Instant) {
        let Some(ShellTouch { target: Target::WorkspaceClose { windows, at: since, done, .. }, axis: None, .. }) = &mut self.shell_touch
        else {
            return;
        };
        if *since != at || *done {
            return;
        }
        *done = true;
        for window in windows.iter() {
            window.toplevel().unwrap().send_close();
        }
        self.overview.hint = None;
        self.haptic("tick");
        self.request_redraw();
    }

    pub fn overview_tick(&mut self, now: Instant) {
        self.overview.pan.0.settled(now, crate::motion::SETTLED_PX);
        self.overview.pan.1.settled(now, crate::motion::SETTLED_PX);
        if self.overview.hint.as_ref().is_some_and(|(_, until, _)| *until <= now) {
            self.overview.hint = None;
        }
    }

    pub fn overview_animating(&self) -> bool {
        self.overview.pan.0.motion.is_moving()
            || self.overview.pan.1.motion.is_moving()
            || self.workspace_close_progress().is_some_and(|p| p < 1.0)
            || self.overview.hint.as_ref().is_some_and(|(_, _, fill)| fill.motion.is_moving())
    }

    fn workspace_close_progress(&self) -> Option<f64> {
        match &self.shell_touch {
            Some(ShellTouch { target: Target::WorkspaceClose { done: true, .. }, .. }) => Some(1.0),
            Some(ShellTouch { target: Target::WorkspaceClose { at, .. }, .. }) => Some(hold_fraction(*at, self.frame)),
            _ => None,
        }
    }

    /// The current row is where a swipe would land while one is held. A grid's cells are listed
    /// row by row, a gap between the grid's rows; a list too long for the screen goes on in
    /// another column beside it.
    pub(crate) fn workspace_rows(&self) -> Vec<WorkspaceRow> {
        let Some(view) = self.view().filter(|_| self.settings.flag("overview.list")) else { return Vec::new() };
        let workspaces = self.ribbon.workspaces();
        let titles: Vec<String> = (0..workspaces.len()).map(|i| self.cell_name(i)).collect();
        let text_w = titles.iter().map(|t| text_width(t)).max().unwrap_or(0);
        let width = (WS_PAD + WS_CLOSE_D + WS_TEXT_GAP + text_w + 2 * WS_PAD).clamp(WS_ROW_MIN_W, WS_ROW_MAX_W);
        let n = workspaces.len() as i32;
        let room = view.size.h - crate::strip::STRIP_H - 2 * (WS_ROW_H + 3 * WS_ROW_GAP);
        let per_column = ((room + WS_ROW_GAP) / (WS_ROW_H + WS_ROW_GAP)).max(1);
        let group = match self.ribbon.grid() {
            Some((_, columns)) if n <= per_column => columns,
            _ => usize::MAX,
        };
        let gaps = |i: usize| (i / group) as i32 * 2 * WS_ROW_GAP;
        let shown = n.min(per_column);
        let height = shown * WS_ROW_H + (shown - 1).max(0) * WS_ROW_GAP + gaps(workspaces.len().saturating_sub(1));
        let top = view.loc.y + crate::strip::STRIP_H + (view.size.h - crate::strip::STRIP_H - height) / 2;
        let landing = match self.drag {
            Some(drag) if self.ribbon.grid().is_some() => {
                let (dx, dy) = if drag.axis == Axis::Horizontal { (drag.landing, 0) } else { (0, drag.landing) };
                self.ribbon.cell_beside(dx, dy)
            }
            Some(drag) if drag.axis == Axis::Vertical => self.ribbon.active_workspace().checked_add_signed(drag.landing),
            _ => None,
        };
        let current = landing.unwrap_or(self.ribbon.active_workspace()).min(workspaces.len().saturating_sub(1));
        workspaces
            .iter()
            .zip(titles)
            .enumerate()
            .map(|(i, (ws, title))| {
                let (column, line) = (i as i32 / per_column, i as i32 % per_column);
                let y = top + line * (WS_ROW_H + WS_ROW_GAP) + gaps(i);
                let row = Rectangle::new((view.loc.x + WS_MARGIN + column * (width + WS_MARGIN), y).into(), (width, WS_ROW_H).into());
                let close = Rectangle::new((row.loc.x + WS_PAD, y + (WS_ROW_H - WS_CLOSE_D) / 2).into(), (WS_CLOSE_D, WS_CLOSE_D).into()).to_f64();
                let mut hit = around(close, self.mm(TARGET_MM));
                hit.loc.x = hit.loc.x.max(view.loc.x as f64);
                let windows = ws.columns().iter().map(|c| c.window.clone()).collect();
                WorkspaceRow { index: i, windows, title, row, close, hit, current: i == current }
            })
            .collect()
    }

    /// A row of grid buttons for each display, this one's first, under the list's settings row
    /// (or, without the list, at the bottom left beside the dock and up from there). This
    /// display's row ends with a button for a new grid. A tap shows that grid on its display,
    /// a tile let go on a button goes into that grid, and a button dragged onto another
    /// display's row gives the grid to that display. With several displays each row starts
    /// with the display's name.
    pub(crate) fn grid_rows(&self) -> Vec<(usize, Rectangle<i32, Logical>, Vec<Chip>)> {
        let (Some(view), Some(here)) = (self.view().filter(|_| self.shell.view == View::Overview), self.current_index()) else { return Vec::new() };
        let count = self.screens.list.len() as i32;
        let bottom = view.loc.y + view.size.h;
        let step = WS_ROW_H + WS_ROW_GAP;
        let (x, y, down) = match self.settings_row() {
            Some(settings) => (settings.loc.x, (settings.loc.y + WS_ROW_H + 3 * WS_ROW_GAP).min(bottom - WS_MARGIN - count * step + WS_ROW_GAP), true),
            None => (view.loc.x + WS_MARGIN, bottom - (crate::dock::DOCK_H + WS_ROW_H) / 2, false),
        };
        let named = if count > 1 { DISPLAY_W + WS_ROW_GAP } else { 0 };
        std::iter::once(here)
            .chain((0..self.screens.list.len()).filter(|&i| i != here))
            .enumerate()
            .map(|(r, display)| {
                let y = if down { y + r as i32 * step } else { y - r as i32 * step };
                let new = self.next_grid().filter(|_| display == here);
                let chips: Vec<Chip> = self
                    .grids_of_screen(display)
                    .into_iter()
                    .map(|g| (g, false))
                    .chain(new.map(|g| (g, true)))
                    .enumerate()
                    .map(|(n, (grid, new))| Chip { grid, new, rect: Rectangle::new((x + named + n as i32 * step, y).into(), (WS_ROW_H, WS_ROW_H).into()) })
                    .collect();
                let width = (named + chips.len().max(1) as i32 * step - WS_ROW_GAP).max(WS_ROW_MAX_W);
                (display, Rectangle::new((x, y).into(), (width, WS_ROW_H).into()), chips)
            })
            .collect()
    }

    pub(crate) fn grid_chips(&self) -> Vec<Chip> {
        self.grid_rows().into_iter().flat_map(|(_, _, chips)| chips).collect()
    }

    fn settings_row(&self) -> Option<Rectangle<i32, Logical>> {
        if self.shell.view != View::Overview {
            return None;
        }
        let last = self.workspace_rows().pop()?.row;
        Some(Rectangle::new((last.loc.x, last.loc.y + WS_ROW_H + 3 * WS_ROW_GAP).into(), last.size))
    }

    /// Content only, no shadows, front to back.
    pub(crate) fn overview_tiles(&self) -> Vec<(Window, Rectangle<f64, Logical>)> {
        self.space.elements().rev().filter(|w| !self.dialogs.contains(w) && self.laid_out_here(w)).filter_map(|w| Some((w.clone(), self.tile_rect(w)?))).collect()
    }

    pub(crate) fn tile_rect(&self, window: &Window) -> Option<Rectangle<f64, Logical>> {
        let geometry = self.space.element_geometry(window)?.to_f64();
        Some(self.zoomed(geometry, self.cell_center(window, geometry), Instant::now()))
    }

    /// `rect` of the laid-out space as the camera shows it, moved apart with the cell whose
    /// center is `anchor`.
    pub(crate) fn zoomed(&self, rect: Rectangle<f64, Logical>, anchor: Point<f64, Logical>, now: Instant) -> Rectangle<f64, Logical> {
        let Some(view) = self.view() else { return rect };
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let zoom = self.camera.zoom(now);
        Rectangle::new(center + (rect.loc - center).upscale(zoom) + self.spread_offset(anchor, now), rect.size.upscale(zoom))
    }

    /// The center of the cell (or column) a window is laid out in, in the space.
    pub fn cell_center(&self, window: &Window, geometry: Rectangle<f64, Logical>) -> Point<f64, Logical> {
        let cell = self.cells.iter().find(|(w, _)| w == window).map_or(geometry, |(_, c)| c.to_f64());
        cell.loc + cell.size.downscale(2.0).to_point()
    }

    /// How far the spreading moves what is anchored at `anchor`.
    pub fn spread_offset(&self, anchor: Point<f64, Logical>, now: Instant) -> Point<f64, Logical> {
        let Some(view) = self.view() else { return Point::default() };
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let zoom = self.camera.zoom(now);
        let (x, y) = self.spread_zoom(now);
        Point::from(((anchor.x - center.x) * (x - zoom), (anchor.y - center.y) * (y - zoom))) + self.whole_shift(now)
    }

    /// The area the whole grid is fitted into: right of the workspace list, between the strip
    /// (and the top tiles' labels) and the dock; what is turned off leaves its room.
    fn whole_area(&self) -> Option<Rectangle<f64, Logical>> {
        let view = self.view()?.to_f64();
        let list = self.workspace_rows().iter().map(|r| r.row.loc.x + r.row.size.w).max().map_or(view.loc.x, f64::from);
        let labels = if self.settings.flag("overview.labels") { LABEL_H } else { 0 };
        let margin = WS_MARGIN as f64;
        let (left, top) = (list + margin, view.loc.y + (crate::strip::STRIP_H + labels) as f64 + margin);
        let (right, bottom) = (view.loc.x + view.size.w - margin, view.loc.y + view.size.h - crate::dock::DOCK_H as f64 - margin);
        Some(Rectangle::new((left, top).into(), (right - left, bottom - top).into()))
    }

    /// The zoom at which the whole grid fits beside the list, when that is further out than the
    /// overview. Never below `WHOLE_MIN_ZOOM`: past that the grid is panned.
    pub fn whole_zoom(&self) -> Option<f64> {
        let (rows, columns) = self.ribbon.grid()?;
        let area = self.whole_area()?;
        let (r, c) = (rows as f64, columns as f64);
        let (w, h) = (self.extent(Axis::Horizontal), self.extent(Axis::Vertical));
        // Each gap is fixed plus in proportion to the zoom.
        let gap = |axis| (self.spread_gap(axis, 0.0), self.spread_gap(axis, 1.0) - self.spread_gap(axis, 0.0));
        let ((gx, gx_zoom), (gy, gy_zoom)) = (gap(Axis::Horizontal), gap(Axis::Vertical));
        let fit_x = (area.size.w - (c - 1.0) * gx) / (c * w + (c - 1.0) * gx_zoom);
        let fit_y = (area.size.h - (r - 1.0) * gy) / (r * h - self.strip_reserve() as f64 + (r - 1.0) * gy_zoom);
        let zoom = fit_x.min(fit_y).max(WHOLE_MIN_ZOOM);
        (zoom < self.overview_zoom() - 0.02).then_some(zoom)
    }

    /// How far the whole grid at its zoom overflows the area, each way from the middle.
    fn whole_overflow(&self) -> (f64, f64) {
        let (Some((rows, columns)), Some(area), Some(zoom)) = (self.ribbon.grid(), self.whole_area(), self.whole_zoom()) else {
            return (0.0, 0.0);
        };
        let (r, c) = (rows as f64, columns as f64);
        let w = c * self.extent(Axis::Horizontal) * zoom + (c - 1.0) * self.spread_gap(Axis::Horizontal, zoom);
        let h = (r * self.extent(Axis::Vertical) - self.strip_reserve() as f64) * zoom + (r - 1.0) * self.spread_gap(Axis::Vertical, zoom);
        (((w - area.size.w) / 2.0).max(0.0), ((h - area.size.h) / 2.0).max(0.0))
    }

    /// Zooming out past the overview brings the grid's middle to the area's, plus the pan;
    /// whichever cell is current, the whole view holds still.
    fn whole_shift(&self, now: Instant) -> Point<f64, Logical> {
        let (Some(whole), Some(area), Some(view)) = (self.whole_zoom(), self.whole_area(), self.view()) else { return Point::default() };
        let overview = self.overview_zoom();
        let t = ((overview - self.camera.zoom(now)) / (overview - whole)).clamp(0.0, 1.0);
        let (Some(first), Some(last)) = (self.grid_cells.first(), self.grid_cells.last()) else { return Point::default() };
        if t == 0.0 {
            return Point::default();
        }
        let middle = |r: Rectangle<f64, Logical>| r.loc + r.size.downscale(2.0).to_point();
        let grid = (middle(first.to_f64()) + middle(last.to_f64())).downscale(2.0);
        let center = middle(view.to_f64());
        let (x, y) = self.spread_zoom(now);
        let drawn = center + Point::from(((grid.x - center.x) * x, (grid.y - center.y) * y));
        let pan = Point::from((self.overview.pan.0.value(now), self.overview.pan.1.value(now)));
        (middle(area) + pan - drawn).upscale(t)
    }

    pub fn whole_pan_reset(&mut self) {
        self.overview.pan = (Slide::at(0.0), Slide::at(0.0));
    }

    fn whole_pan_slide(&mut self, axis: Axis) -> &mut Slide {
        match axis {
            Axis::Horizontal => &mut self.overview.pan.0,
            Axis::Vertical => &mut self.overview.pan.1,
        }
    }

    fn whole_pan_range(&self, axis: Axis) -> f64 {
        let (x, y) = self.whole_overflow();
        match axis {
            Axis::Horizontal => x,
            Axis::Vertical => y,
        }
    }

    /// The fingers move the grid; past its edges it gives like the ribbon's ends.
    fn whole_pan_hold(&mut self, axis: Axis, value: f64) {
        let range = self.whole_pan_range(axis);
        let over = value - value.clamp(-range, range);
        let give = self.extent(axis) * 0.1;
        self.whole_pan_slide(axis).hold(value - over + rubber_band(over, give));
    }

    fn whole_pan_release(&mut self, axis: Axis, velocity: f64) {
        let config = &self.recognizer.config;
        let (decel, omega) = (config.projection_decel_s, config.spring_omega);
        let range = self.whole_pan_range(axis);
        let now = Instant::now();
        let slide = self.whole_pan_slide(axis);
        let target = projected(slide.value(now), velocity, decel).clamp(-range, range);
        let velocity = if range > 0.0 { velocity } else { 0.0 };
        slide.go(target, velocity, now, omega);
        self.request_redraw();
    }

    /// Zoomed out, workspaces sit further apart than the ribbon's gap to make room for the label
    /// rows, and a grid's cells sideways too; in step with the zoom so that entering the
    /// overview stays one motion. The zoom (horizontal, vertical) at which they are spaced.
    fn spread_zoom(&self, now: Instant) -> (f64, f64) {
        let zoom = self.camera.zoom(now);
        let spread = ((1.0 - zoom) / (1.0 - self.overview_zoom())).clamp(0.0, 1.0);
        let at = |axis| zoom + spread * self.spread_gap(axis, zoom) / self.extent(axis);
        (at(Axis::Horizontal), at(Axis::Vertical))
    }

    /// The gap the overview at `zoom` opens beyond the laid-out one. Without label rows a grid's
    /// cells stand as far apart sideways as the strip keeps them up and down.
    fn spread_gap(&self, axis: Axis, zoom: f64) -> f64 {
        match (axis, self.ribbon.grid().is_some(), self.settings.flag("overview.labels")) {
            (Axis::Horizontal, false, _) => 0.0,
            (_, _, true) => self.mm(TARGET_MM),
            (Axis::Horizontal, true, false) => self.strip_reserve() as f64 * zoom,
            (Axis::Vertical, _, false) => 0.0,
        }
    }

    fn pan_zoom(&self, axis: Axis, now: Instant) -> f64 {
        let (x, y) = self.spread_zoom(now);
        match axis {
            Axis::Horizontal => x,
            Axis::Vertical => y,
        }
    }

    /// The grid's empty cells as the overview shows them.
    pub(crate) fn empty_cells(&self) -> Vec<(usize, Rectangle<f64, Logical>)> {
        let now = Instant::now();
        let workspaces = self.ribbon.workspaces();
        self.grid_cells
            .iter()
            .enumerate()
            .filter(|(i, _)| workspaces.get(*i).is_some_and(|ws| ws.columns().is_empty()))
            .map(|(i, cell)| {
                let cell = cell.to_f64();
                (i, self.zoomed(cell, cell.loc + cell.size.downscale(2.0).to_point(), now))
            })
            .collect()
    }

    fn tile_close(&self, tile: Rectangle<f64, Logical>) -> (Rectangle<f64, Logical>, Rectangle<f64, Logical>) {
        let d = CLOSE_D as f64;
        let circle = Rectangle::new(
            (tile.loc.x + tile.size.w - CLOSE_INSET as f64 - d, tile.loc.y - LABEL_H as f64 + CLOSE_INSET as f64).into(),
            (d, d).into(),
        );
        let mut hit = around(circle, self.mm(TARGET_MM));
        hit.loc.y = hit.loc.y.min(tile.loc.y - hit.size.h);
        (circle, hit)
    }

    fn overview_alpha(&self) -> f32 {
        let now = self.frame;
        let zoom = self.camera.zoom(now);
        (((1.0 - zoom) / (1.0 - self.overview_zoom())).clamp(0.0, 1.0) * self.camera.presence(now)) as f32
    }

    /// In over the first 10 mm of a workspace move, out over the last; a grid's cells move
    /// sideways too.
    fn workspace_move_alpha(&self) -> f32 {
        let now = self.frame;
        let sideways = if self.ribbon.grid().is_some() { self.motion.0.value(now).abs() } else { 0.0 };
        ((self.motion.1.value(now).abs().max(sideways) / self.mm(10.0)).min(1.0) * self.camera.presence(now)) as f32
    }

    pub fn overview_elements<R>(&mut self, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let alpha = self.overview_alpha();
        let shown = alpha.max(self.workspace_move_alpha());
        let Some(view) = self.view() else { return Vec::new() };
        if shown < 0.01 {
            return Vec::new();
        }
        let screen = view.to_f64();
        let mut elements = Vec::new();
        let progress = self.workspace_close_progress();
        let held_index = match &self.shell_touch {
            Some(ShellTouch { target: Target::WorkspaceClose { index, .. }, .. }) => Some(*index),
            _ => None,
        };
        let hint = self.overview.hint.as_ref().map(|(i, _, fill)| (*i, fill.value(self.frame)));
        for row in self.workspace_rows() {
            let held = progress.filter(|_| held_index == Some(row.index));
            let hinted = hint.filter(|(i, _)| *i == row.index).map(|(_, fill)| fill);
            let room = row.row.size.w - (WS_PAD + WS_CLOSE_D + WS_TEXT_GAP) - WS_PAD;
            let title = self.paint.fit(&row.title, WS_FONT, room);
            let block = Block { width: 0, lines: 1, bold: row.current };
            let label = self.paint.block(&title, WS_FONT, WHITE, scale, block);
            let text_at = Point::from((row.row.loc.x + WS_PAD + WS_CLOSE_D + WS_TEXT_GAP, row.row.loc.y + (WS_ROW_H - label.size.h) / 2));
            elements.extend(label.element(renderer, text_at, scale, shown).map(ShellElement::Memory));
            if !row.windows.is_empty() {
                let circle = row.close.to_i32_round();
                let cross = self.paint.label("×", CLOSE_FONT + 4.0, WHITE, scale);
                let loc = circle.loc + Point::from(((circle.size.w - cross.size.w) / 2, (circle.size.h - cross.size.h) / 2));
                elements.extend(cross.element(renderer, loc, scale, shown).map(ShellElement::Memory));
                let disc = self.paint.rounded(circle.size, WS_CLOSE_D / 2, RAISED_BG, scale);
                elements.extend(disc.element(renderer, circle.loc, scale, shown).map(ShellElement::Memory));
            }
            if let Some(p) = held.or(hinted) {
                elements.extend(crate::render::progress_fill(&mut self.paint, renderer, row.row, WS_ROW_H / 2, CLOSING, p, scale, shown));
            }
            let bg = self.paint.rounded(row.row.size, WS_ROW_H / 2, if row.current { CURRENT_BG } else { BUTTON_BG }, scale);
            elements.extend(bg.element(renderer, row.row.loc, scale, shown).map(ShellElement::Memory));
        }
        if alpha < 0.01 {
            return elements;
        }
        let dragged = match &self.shell_touch {
            Some(ShellTouch { target: Target::GridDrag(grid), last, .. }) => Some((*grid, *last)),
            _ => None,
        };
        let rows = self.grid_rows();
        let mut chips: Vec<(usize, bool, Rectangle<i32, Logical>)> = Vec::new();
        if let Some((grid, at)) = dragged {
            let size = Size::from((WS_ROW_H, WS_ROW_H));
            chips.push((grid, false, Rectangle::new(at.to_i32_round() - Point::from((WS_ROW_H / 2, WS_ROW_H / 2)), size)));
        }
        chips.extend(rows.iter().flat_map(|(_, _, c)| c).filter(|c| dragged.is_none_or(|(g, _)| g != c.grid || c.new)).map(|c| (c.grid, c.new, c.rect)));
        for (grid, new, chip) in chips {
            let text = if new { "+".to_owned() } else { (grid + 1).to_string() };
            let label = self.paint.block(&text, WS_FONT + 2.0, WHITE, scale, Block { width: 0, lines: 1, bold: !new && grid == self.grid });
            let at = chip.loc + Point::from(((chip.size.w - label.size.w) / 2, (chip.size.h - label.size.h) / 2 - if new { 0 } else { 3 }));
            elements.extend(label.element(renderer, at, scale, alpha).map(ShellElement::Memory));
            if !new && self.grid_ref(grid).windows().next().is_some() {
                let dot = self.paint.rounded((6, 6).into(), 3, WHITE, scale);
                let at = chip.loc + Point::from(((chip.size.w - 6) / 2, chip.size.h - 11));
                elements.extend(dot.element(renderer, at, scale, alpha).map(ShellElement::Memory));
            }
            let bg = match (new, grid == self.grid, self.screen_of_grid(grid).is_some()) {
                (false, true, _) => CURRENT_BG,
                (false, false, true) => RAISED_BG,
                _ => BUTTON_BG,
            };
            let shape = self.paint.rounded(chip.size, CELL_RADIUS, bg, scale);
            elements.extend(shape.element(renderer, chip.loc, scale, alpha).map(ShellElement::Memory));
        }
        if self.screens.list.len() > 1 {
            for (display, band, _) in &rows {
                let name = self.paint.fit(&self.screens.list[*display].output.name(), DISPLAY_FONT, DISPLAY_W - 2 * WS_PAD);
                let label = self.paint.label(&name, DISPLAY_FONT, WHITE, scale);
                let at = band.loc + Point::from(((DISPLAY_W - label.size.w) / 2, (WS_ROW_H - label.size.h) / 2));
                elements.extend(label.element(renderer, at, scale, alpha).map(ShellElement::Memory));
                let over = dragged.is_some_and(|(_, at)| band.to_f64().contains(at));
                let tag = self.paint.rounded((DISPLAY_W, WS_ROW_H).into(), WS_ROW_H / 2, BUTTON_BG, scale);
                elements.extend(tag.element(renderer, band.loc, scale, alpha).map(ShellElement::Memory));
                if dragged.is_some() {
                    let fill = self.paint.rounded(band.size + Size::from((2 * WS_PAD, 2 * WS_PAD)), WS_ROW_H / 2 + WS_PAD, if over { RAISED_BG } else { BUTTON_BG }, scale);
                    elements.extend(fill.element(renderer, band.loc - Point::from((WS_PAD, WS_PAD)), scale, alpha).map(ShellElement::Memory));
                }
            }
        }
        if let Some(row) = self.settings_row() {
            let label = self.paint.label("설정", WS_FONT, WHITE, scale);
            let text_at = Point::from((row.loc.x + WS_PAD + WS_CLOSE_D + WS_TEXT_GAP, row.loc.y + (WS_ROW_H - label.size.h) / 2));
            elements.extend(label.element(renderer, text_at, scale, alpha).map(ShellElement::Memory));
            let icon = Rectangle::new((row.loc.x + WS_PAD + (WS_CLOSE_D - 20) / 2, row.loc.y + (WS_ROW_H - 20) / 2).into(), (20, 20).into());
            if let Some(i) = self.icons.named("preferences-system-symbolic", (20.0 * scale).round() as u32).ready() {
                elements.extend(i.element(renderer, icon, scale, alpha).map(ShellElement::Memory));
            }
            let bg = self.paint.rounded(row.size, WS_ROW_H / 2, BUTTON_BG, scale);
            elements.extend(bg.element(renderer, row.loc, scale, alpha).map(ShellElement::Memory));
        }
        let zoom = self.camera.zoom(self.frame);
        let fit_zoom = if self.shell.view == View::Overview { self.camera_target().0 } else { self.overview_zoom() };
        // Drawn once at the size the zoom settles on and stretched on the way there.
        let settled = view.size.to_f64().upscale(fit_zoom).to_i32_round::<i32>();
        for (_, cell) in self.empty_cells() {
            if !cell.overlaps(screen) {
                continue;
            }
            let cell = cell.to_i32_round::<i32>();
            let slot = self.paint.rounded(settled, CELL_RADIUS, EMPTY_CELL, scale);
            elements.extend(slot.element_sized(renderer, cell.loc, cell.size, scale, alpha).map(ShellElement::Memory));
        }
        if !self.settings.flag("overview.labels") {
            return elements;
        }
        for (window, tile) in self.overview_tiles() {
            if !tile.overlaps(screen) {
                continue;
            }
            let row = Rectangle::new(tile.loc - Point::from((0.0, LABEL_H as f64)), (tile.size.w, LABEL_H as f64).into()).to_i32_round::<i32>();
            let circle = self.tile_close(tile).0.to_i32_round();
            let cross = self.paint.label("×", CLOSE_FONT, WHITE, scale);
            let loc = circle.loc + Point::from(((circle.size.w - cross.size.w) / 2, (circle.size.h - cross.size.h) / 2));
            elements.extend(cross.element(renderer, loc, scale, alpha).map(ShellElement::Memory));
            let disc = self.paint.rounded(circle.size, CLOSE_D / 2, RAISED_BG, scale);
            elements.extend(disc.element(renderer, circle.loc, scale, alpha).map(ShellElement::Memory));

            // Fitted to the tile as the overview shows it, so the cut holds still while the
            // camera moves.
            let info = ipc_window(&window);
            let title_x = LABEL_PAD + LABEL_ICON + LABEL_PAD / 2;
            let room = (tile.size.w * fit_zoom / zoom) as i32 - title_x - (LABEL_H - CLOSE_INSET);
            let text = info.title.or(info.app_id.clone()).unwrap_or_default();
            if room > TITLE_FONT as i32 && !text.is_empty() {
                let title = self.paint.fit(&text, TITLE_FONT, room);
                let label = self.paint.label(&title, TITLE_FONT, WHITE, scale);
                let loc = row.loc + Point::from((title_x, (LABEL_H - label.size.h) / 2));
                elements.extend(label.element(renderer, loc, scale, alpha).map(ShellElement::Memory));
            }
            let icon = Rectangle::new(row.loc + Point::from((LABEL_PAD, (LABEL_H - LABEL_ICON) / 2)), (LABEL_ICON, LABEL_ICON).into());
            let px = (LABEL_ICON as f64 * scale).round() as u32;
            match info.app_id.as_deref().and_then(|id| self.icons.get(id, px).ready()) {
                Some(i) => elements.extend(i.element(renderer, icon, scale, alpha).map(ShellElement::Memory)),
                None => {
                    let color = crate::dock::app_color(info.app_id.as_deref()).map(|c| (c * 255.0) as u8);
                    let tile = self.paint.rounded(icon.size, LABEL_ICON / 4, color, scale);
                    elements.extend(tile.element(renderer, icon.loc, scale, alpha).map(ShellElement::Memory));
                }
            }
        }
        elements
    }
}

fn hold_fraction(at: Instant, now: Instant) -> f64 {
    (now.saturating_duration_since(at).as_secs_f64() / LONG_PRESS.as_secs_f64()).min(1.0)
}

fn around(rect: Rectangle<f64, Logical>, side: f64) -> Rectangle<f64, Logical> {
    let size: Size<f64, Logical> = (rect.size.w.max(side), rect.size.h.max(side)).into();
    let center = rect.loc + rect.size.downscale(2.0).to_point();
    Rectangle::new(center - size.downscale(2.0).to_point(), size)
}

fn other(axis: Axis) -> Axis {
    match axis {
        Axis::Horizontal => Axis::Vertical,
        Axis::Vertical => Axis::Horizontal,
    }
}

fn along(axis: Axis, d: Point<f64, Logical>) -> f64 {
    match axis {
        Axis::Horizontal => d.x,
        Axis::Vertical => d.y,
    }
}

/// An estimate that holds still: wide for Hangul, narrower for Latin.
fn text_width(text: &str) -> i32 {
    (text.chars().map(|c| if c.is_ascii() { 0.6 } else { 1.0 }).sum::<f64>() * WS_FONT as f64).ceil() as i32
}
