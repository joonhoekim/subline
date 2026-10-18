use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use smithay::{
    backend::renderer::{ImportAll, ImportMem, Renderer},
    desktop::{Space, Window},
    output::Output,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::{Axis, TouchEvent, VelocityTracker, projected};
use subline_i18n::tr;
use subline_ipc::View;

use crate::{theme::{FONT_BODY, FONT_LABEL, LONG_PRESS, RADIUS_SMALL}, look::pal};
use crate::{
    displays::Desk,
    geom::inside,
    gesture::Drag,
    layout::Layout,
    home::{HomeChoice, HomePan},
    ipc::ipc_window,
    motion::{Camera, Motion, Scroller, Slide},
    render::ShellElement,
    state::{Insets, Subline},
    surfaces::{Cx, Draw, Here, Memo, Stamp},
    text::Block,
    touch::{LongPress, TouchTrack, along, other},
};
use crate::look::{Role, role};

const LABEL_H: i32 = 36;
const LABEL_ICON: i32 = 20;
const LABEL_PAD: i32 = 8;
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
/// A display's name before its row of grid buttons.
const DISPLAY_W: i32 = 84;
const HINT_TIME: Duration = Duration::from_millis(1500);
// Premultiplied.
/// A grid too big to fit at this is panned instead.
const WHOLE_MIN_ZOOM: f64 = 0.1;

#[derive(Debug, Clone)]
pub struct ShellTouch {
    track: TouchTrack,
    base: f64,
    /// A grid pans both ways: the other axis' start and speed.
    cross: Option<(f64, VelocityTracker)>,
    target: Target,
    home: Option<HomePan>,
    /// Held on a tile it lifts it, on a workspace's close button it closes its windows.
    press: Option<LongPress>,
    /// The display it went down on.
    display: Option<Output>,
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
    WorkspaceClose { index: usize, windows: Vec<Window>, done: bool },
    /// An app on home by its icon; `held` once its menu opened.
    HomeApp { app: usize, icon: Rectangle<i32, Logical>, held: bool },
    /// On home's open menu, the choice under the finger if any; `None` outside it, which only
    /// closes it.
    HomeMenu(Option<Option<HomeChoice>>),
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
#[derive(Clone)]
pub(crate) struct Chip {
    pub grid: usize,
    pub new: bool,
    pub rect: Rectangle<i32, Logical>,
}

#[derive(Debug, Default)]
pub struct Overview {
    /// How far the whole view is panned off the grid's middle, in screen pixels.
    pan: (Scroller, Scroller),
    /// How far the overview's view stays off the current cell, in screen pixels.
    follow: (Slide, Slide),
    /// The view's size when `follow` was kept.
    follow_size: Size<i32, Logical>,
    /// A hand brought the view to the current cell: it lands there, nothing to keep.
    pub(crate) landing: bool,
    /// A close button let go too soon: its row's fill going back.
    hint: Option<(usize, Instant, Slide)>,
    rows: Memo<(), Rc<Vec<WorkspaceRow>>>,
    grids: Memo<(), Rc<Vec<GridRow>>>,
    /// Each empty cell's frosted glass as last baked, by its key: moving, a cell keeps it.
    frosted: std::cell::RefCell<Vec<(usize, u64)>>,
}

/// A display's row of grid buttons: the display, the row, its buttons.
pub(crate) type GridRow = (usize, Rectangle<i32, Logical>, Vec<Chip>);

impl Subline {
    pub fn shell_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, x, y } if self.shell_touch.is_none() => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let target = match self.desk().shell.view {
                    View::Home => self.home_target(pos),
                    _ => self.overview_target(pos),
                };
                let press = match target {
                    Target::WorkspaceClose { .. } => Some(LongPress::arm(&self.loop_handle, LONG_PRESS, (), |state, press, ()| state.workspace_close_held(press))),
                    Target::Tile(_) => Some(LongPress::arm(&self.loop_handle, LONG_PRESS, (), |state, press, ()| state.overview_tile_held(press))),
                    Target::HomeApp { .. } => Some(LongPress::arm(&self.loop_handle, LONG_PRESS, (), |state, press, ()| state.home_app_held(press))),
                    _ => None,
                };
                let track = TouchTrack::new(slot, pos, self.recognizer.config.velocity_window_us);
                let display = self.current_output().cloned();
                self.shell_touch = Some(ShellTouch { track, base: 0.0, cross: None, target, home: None, press, display });
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else { return };
                let Some(mut touch) = self.shell_touch.take().filter(|t| t.track.slot == slot) else { return };
                touch.track.last = pos;
                let d = touch.track.moved();
                let home = self.desk().shell.view == View::Home;
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                if let Target::Grid(grid) = touch.target
                    && touch.track.past(threshold)
                    && self.displays.list.len() > 1
                {
                    touch.target = Target::GridDrag(grid);
                }
                if let Target::GridDrag(_) = touch.target {
                    self.request_redraw();
                    self.shell_touch = Some(touch);
                    return;
                }
                // Moved on, the finger that opened an app's menu takes the app to the dock.
                if let Target::HomeApp { app, held: true, .. } = touch.target
                    && touch.track.past(threshold)
                    && let Some(icon) = self.home_lifted(app)
                    && self.dock_adopt(touch.track.clone(), app, icon)
                {
                    return;
                }
                // A menu holds the finger that opened it, and one on it, still.
                if let Target::HomeApp { held: true, .. } | Target::HomeMenu(_) = touch.target {
                    touch.track.lock_axis(threshold, Axis::Horizontal);
                    self.request_redraw();
                    self.shell_touch = Some(touch);
                    return;
                }
                if let Some(axis) = touch.track.lock_axis(threshold, Axis::Horizontal) {
                    touch.target = Target::Empty;
                    if home {
                        touch.home = Some(self.home_pan_begin(axis, d.y > 0.0));
                    } else if self.desk().shell.whole {
                        let now = Instant::now();
                        touch.base = self.whole_pan(axis).value(now);
                        let base = self.whole_pan(other(axis)).value(now);
                        touch.cross = Some((base, VelocityTracker::new(self.recognizer.config.velocity_window_us)));
                    } else {
                        let kept = self.follow_fold(axis);
                        let motion = self.motion_mut(axis);
                        touch.base = motion.value(Instant::now()) + kept;
                        *motion = Motion::Drag { offset: touch.base };
                        if self.layout().grid().is_some() {
                            let kept = self.follow_fold(other(axis));
                            let motion = self.motion_mut(other(axis));
                            let base = motion.value(Instant::now()) + kept;
                            *motion = Motion::Drag { offset: base };
                            touch.cross = Some((base, VelocityTracker::new(self.recognizer.config.velocity_window_us)));
                        }
                    }
                }
                if let Some(pan) = touch.home {
                    self.home_pan_move(pan, &mut touch.track, t_us);
                } else if home {
                } else if let Some(axis) = touch.track.axis
                    && self.desk().shell.whole
                {
                    touch.track.velocity.push(t_us, along(axis, d));
                    self.whole_pan_hold(axis, touch.base + along(axis, d));
                    if let Some((base, velocity)) = &mut touch.cross {
                        velocity.push(t_us, along(other(axis), d));
                        let base = *base;
                        self.whole_pan_hold(other(axis), base + along(other(axis), d));
                    }
                    self.request_redraw();
                } else if let Some(axis) = touch.track.axis {
                    let moved = along(axis, d) / self.pan_zoom(axis, Instant::now());
                    touch.track.velocity.push(t_us, moved);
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
                let Some(touch) = self.shell_touch.take().filter(|t| t.track.slot == slot) else { return };
                let velocity = touch.track.velocity.velocity();
                match (touch.track.axis, &touch.target) {
                    (_, Target::GridDrag(grid)) => {
                        if let Some(&(display, _, _)) = self.grid_rows().iter().find(|(_, band, _)| band.to_f64().contains(touch.track.last)) {
                            self.give_grid(*grid, display);
                        }
                        self.request_redraw();
                    }
                    (None, _) => self.shell_tap(touch.track.last, touch.target, touch.press),
                    _ if touch.home.is_some() => self.home_pan_end(touch.home.unwrap(), velocity),
                    (Some(_), _) if self.desk().shell.view == View::Home => {}
                    (Some(axis), _) if self.desk().shell.whole => {
                        if let Some((_, velocity)) = &touch.cross {
                            self.whole_pan_release(other(axis), velocity.velocity());
                        }
                        self.whole_pan_release(axis, velocity);
                    }
                    (Some(axis), _) => {
                        if let Some((_, velocity)) = &touch.cross {
                            self.shell_pan_end(other(axis), velocity.velocity());
                        }
                        self.shell_pan_end(axis, velocity);
                    }
                }
            }
            TouchEvent::Cancel => {
                if let Some(ShellTouch { home: Some(pan), .. }) = self.shell_touch.take() {
                    self.home_pan_end(pan, 0.0);
                }
            }
            _ => {}
        }
    }

    fn overview_target(&self, pos: Point<f64, Logical>) -> Target {
        if self.desk().shell.view != View::Overview {
            return Target::Empty;
        }
        if self.settings_row().is_some_and(|r| r.to_f64().contains(pos)) {
            return Target::Settings;
        }
        if let Some(chip) = self.grid_chips().into_iter().find(|c| c.rect.to_f64().contains(pos)) {
            return if chip.new { Target::NewGrid } else { Target::Grid(chip.grid) };
        }
        for row in self.workspace_rows().iter() {
            if !row.windows.is_empty() && row.hit.contains(pos) {
                return Target::WorkspaceClose { index: row.index, windows: row.windows.clone(), done: false };
            }
            if row.row.to_f64().contains(pos) {
                return Target::Workspace(row.index);
            }
        }
        let tiles = self.overview_tiles();
        if let Some((window, _)) = tiles.iter().find(|(_, r)| self.tile_close(*r).is_some_and(|(_, hit)| hit.contains(pos))) {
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

    fn shell_tap(&mut self, pos: Point<f64, Logical>, target: Target, press: Option<LongPress>) {
        match target {
            Target::TileClose(window) => {
                window.toplevel().unwrap().send_close();
                return;
            }
            Target::Tile(window) => {
                self.layout_mut().focus_window(&window);
            }
            Target::WorkspaceClose { index, done, .. } => {
                if !done && let Some(press) = press {
                    let now = Instant::now();
                    let mut fill = Slide::at(press.fraction(now));
                    fill.go(0.0, 0.0, now, self.recognizer.config.spring_omega);
                    self.desk_mut().overview.hint = Some((index, now + HINT_TIME, fill));
                    self.wake_at(now + HINT_TIME);
                }
                return;
            }
            Target::Settings => {
                self.set_view(View::Ribbon);
                self.relayout();
                self.open_settings(None);
                return;
            }
            Target::Workspace(index) => {
                if self.layout_mut().focus_workspace_at(index) {
                    self.relayout();
                }
                return;
            }
            Target::Cell(index) => {
                self.layout_mut().focus_workspace_at(index);
            }
            Target::Grid(grid) => {
                self.show_grid(grid);
                return;
            }
            Target::NewGrid => {
                self.show_new_grid();
                return;
            }
            Target::GridDrag(_) | Target::HomeApp { held: true, .. } | Target::HomeMenu(None | Some(None)) => return,
            Target::HomeMenu(Some(Some(choice))) => {
                self.home_menu_choose(choice);
                return;
            }
            Target::HomeApp { .. } | Target::Empty => {}
        }
        if self.desk().shell.view == View::Home && self.home_tap(pos) {
            return;
        }
        self.set_view(View::Ribbon);
        self.relayout();
    }

    /// A pan can carry over several columns, workspaces or cells: the overview is for going far.
    /// It lands by what is shown, not only by how far the finger went. `velocity` is in the
    /// ribbon's own pixels.
    fn shell_pan_end(&mut self, axis: Axis, velocity: f64) {
        let along_now = self.motion_mut(axis).value(Instant::now());
        let config = &self.recognizer.config;
        let (decel, omega, fraction) = (config.projection_decel_s, config.spring_omega, config.commit_fraction);
        let mut remaining = projected(along_now, velocity, decel);
        let towards = if remaining < 0.0 { 1 } else { -1 };
        loop {
            let step = match axis {
                Axis::Horizontal => match self.layout().neighbor_step(towards, self.extent(axis) as i32, self.work_area().map_or(1, |a| a.size.w)) {
                    Some(step) => step as f64,
                    None => break,
                },
                Axis::Vertical if self.layout().has_neighbor_workspace(towards) => self.extent(axis),
                Axis::Vertical => break,
            };
            if remaining.abs() < step * fraction {
                break;
            }
            self.layout_mut().go(axis == Axis::Horizontal, towards);
            remaining -= step * -(towards as f64);
        }
        self.motion_mut(axis).release(velocity, Instant::now(), omega);
        self.desk_mut().overview.landing = true;
        self.relayout();
    }

    /// A tile held still is lifted to be put elsewhere; the finger is the lifted tile's now.
    fn overview_tile_held(&mut self, press: LongPress) {
        let Some(ShellTouch { target: Target::Tile(window), track: TouchTrack { axis: None, slot, last, .. }, press: since, .. }) = &self.shell_touch else { return };
        if *since != Some(press) || self.desk().shell.view != View::Overview {
            return;
        }
        let (window, slot, last) = (window.clone(), *slot, *last);
        self.shell_touch = None;
        self.tiles_lift(slot, window, last);
    }

    /// What a finger lands on on home: the open menu (or away from it), else an app.
    fn home_target(&mut self, pos: Point<f64, Logical>) -> Target {
        if self.home_menu_is_open() {
            let hit = self.home_menu_hit(pos);
            if hit.is_none() {
                self.home_menu_close();
            }
            return Target::HomeMenu(hit);
        }
        match self.home_app_at(pos).filter(|_| !self.empty_shown()) {
            Some((app, icon)) => Target::HomeApp { app, icon, held: false },
            None => Target::Empty,
        }
    }

    fn home_app_held(&mut self, press: LongPress) {
        if self.desk().shell.view != View::Home {
            return;
        }
        let Some(ShellTouch { target: Target::HomeApp { app, icon, held }, track: TouchTrack { axis: None, .. }, press: since, .. }) = &mut self.shell_touch else { return };
        if *since != Some(press) || *held {
            return;
        }
        *held = true;
        let (app, icon) = (*app, *icon);
        self.home_menu_open(app, icon);
    }

    /// The choice a finger is on on home's menu, not moved.
    pub fn home_menu_pressed(&self) -> Option<HomeChoice> {
        match &self.shell_touch {
            Some(ShellTouch { target: Target::HomeMenu(Some(choice)), track: TouchTrack { axis: None, .. }, .. }) => *choice,
            _ => None,
        }
    }

    fn workspace_close_held(&mut self, press: LongPress) {
        let Some(ShellTouch { target: Target::WorkspaceClose { windows, done, .. }, track: TouchTrack { axis: None, .. }, press: since, .. }) = &mut self.shell_touch
        else {
            return;
        };
        if *since != Some(press) || *done {
            return;
        }
        *done = true;
        for window in windows.iter() {
            window.toplevel().unwrap().send_close();
        }
        self.desk_mut().overview.hint = None;
        self.haptic("tick");
        self.request_redraw();
    }
}

/// A display's grid as it shows now: laid out around the viewport, seen through the camera,
/// spread apart in the overview with the overview's lists beside it. Made for one display (the
/// one drawn, or the one at hand for a decision) and read only.
pub struct Scene<'a> {
    pub viewport: Rectangle<i32, Logical>,
    pub insets: Insets,
    pub px_per_mm: f64,
    pub frame: Instant,
    pub stamp: Stamp,
    pub view: View,
    pub whole: bool,
    /// The dock is called up.
    pub dock: bool,
    /// The grid it shows.
    pub grid: usize,
    pub layout: &'a Layout<Window>,
    pub settings: &'a subline_config::Settings,
    pub drag: Option<Drag>,
    pub camera: &'a Camera,
    /// The cells' motion along and across.
    pub motion: &'a (Motion, Motion),
    pub cells: &'a [(Window, Rectangle<i32, Logical>)],
    pub grid_cells: &'a [Rectangle<i32, Logical>],
    pub overview: &'a Overview,
    pub space: &'a Space<Window>,
    pub dialogs: &'a [Window],
}

/// What the overview's rows of grid buttons show: which display is this one, each display's
/// name and grids, and the number a new grid would get.
pub struct GridFacts {
    pub here: usize,
    pub names: Vec<String>,
    pub owned: Vec<Vec<usize>>,
    pub next: Option<usize>,
    /// Grids with windows, and grids a display shows.
    pub used: Vec<usize>,
    pub shown: Vec<usize>,
}

impl<'a> Scene<'a> {
    /// The scene of display `here` as laid out at `stamp`, from the parts of its shell.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        here: &Here,
        stamp: Stamp,
        layout: &'a Layout<Window>,
        settings: &'a subline_config::Settings,
        drag: Option<Drag>,
        shell: &crate::shell::Shell,
        camera: &'a Camera,
        motion: &'a (Motion, Motion),
        cells: &'a [(Window, Rectangle<i32, Logical>)],
        grid_cells: &'a [Rectangle<i32, Logical>],
        overview: &'a Overview,
        space: &'a Space<Window>,
        dialogs: &'a [Window],
    ) -> Self {
        Scene {
            viewport: here.viewport,
            insets: here.insets,
            px_per_mm: here.mm(1.0),
            frame: here.frame,
            stamp,
            view: shell.view,
            whole: shell.whole,
            dock: shell.dock,
            grid: here.grid,
            layout,
            settings,
            drag,
            camera,
            motion,
            cells,
            grid_cells,
            overview,
            space,
            dialogs,
        }
    }

    /// The scene of the display `cx` is made for, from its shell.
    pub fn of(cx: &Cx<'a>, desk: &'a Desk, drag: Option<Drag>, space: &'a Space<Window>, dialogs: &'a [Window]) -> Self {
        Self::new(cx, cx.stamp, cx.layout, cx.settings, drag, &desk.shell, &desk.camera, &desk.motion, &desk.cells, &desk.grid_cells, &desk.overview, space, dialogs)
    }
}

impl Scene<'_> {
    pub fn mm(&self, mm: f64) -> f64 {
        mm * self.px_per_mm
    }

    pub fn extent(&self, axis: Axis) -> f64 {
        match axis {
            Axis::Horizontal => self.viewport.size.w as f64,
            Axis::Vertical => self.viewport.size.h as f64,
        }
    }

    /// The overview is the ribbon (or the grid) seen from further away.
    pub fn overview_zoom(&self) -> f64 {
        self.settings.number("overview.zoom")
    }

    /// A grid's overview is its whole grid, no stage beyond it.
    pub fn overview_fits(&self) -> bool {
        self.settings.flag("overview.fit") && self.layout.grid().is_some()
    }

    /// The zoom the overview rests at: the whole grid's when the overview fits it.
    pub fn overview_rest(&self) -> f64 {
        match self.overview_fits() {
            true => self.whole_zoom().unwrap_or(self.overview_zoom()),
            false => self.overview_zoom(),
        }
    }

    /// The whole grid is a stage of its own beyond the overview.
    pub fn whole_stage(&self) -> bool {
        !self.overview_fits() && self.whole_zoom().is_some()
    }

    /// The visible space between neighbouring cells or workspaces in the overview.
    pub fn overview_gap(&self) -> f64 {
        let view = self.viewport.size;
        self.settings.number("overview.gap") * view.w.min(view.h) as f64
    }

    /// Tiles' label rows sit in the gap above them where it has room for them, else over their
    /// top; `overview.labels_at = "bottom"` puts them over their bottom always.
    pub fn labels_above(&self) -> bool {
        !self.labels_below() && self.overview_gap() >= LABEL_H as f64
    }

    fn labels_below(&self) -> bool {
        self.settings.choice("overview.labels_at") == "bottom"
    }

    /// Where the camera rests for the view: zoom and presence.
    pub fn camera_target(&self) -> (f64, f64) {
        match self.view {
            View::Ribbon => (1.0, 1.0),
            View::Overview if self.whole => (self.whole_zoom().unwrap_or(self.overview_zoom()), 1.0),
            View::Overview => (self.overview_rest(), 1.0),
            View::Home => (self.overview_zoom(), 0.0),
        }
    }

    /// Laid out around this display's view, not another's.
    pub fn laid_out_here(&self, window: &Window) -> bool {
        let Some(at) = self.space.element_location(window) else { return false };
        (at.x - self.viewport.loc.x).abs() < crate::displays::VIEW_STRIDE / 2
    }

    /// The current row is where a swipe would land while one is held. A grid's cells are listed
    /// row by row, a gap between the grid's rows; a list too long for the screen goes on in
    /// another column beside it.
    pub(crate) fn workspace_rows(&self) -> Rc<Vec<WorkspaceRow>> {
        if let Some(rows) = self.overview.rows.get(self.stamp, &()) {
            return rows;
        }
        self.overview.rows.put(self.stamp, (), Rc::new(self.workspace_rows_now()))
    }

    fn workspace_rows_now(&self) -> Vec<WorkspaceRow> {
        if !self.settings.flag("overview.list") {
            return Vec::new();
        }
        let view = self.viewport;
        let area = inside(self.insets, view);
        let layout = self.layout;
        let workspaces = layout.workspaces();
        let titles: Vec<String> = (0..workspaces.len()).map(|i| crate::empty::cell_name(self.settings, self.grid, i)).collect();
        let text_w = titles.iter().map(|t| text_width(t)).max().unwrap_or(0);
        let width = (WS_PAD + WS_CLOSE_D + WS_TEXT_GAP + text_w + 2 * WS_PAD).clamp(WS_ROW_MIN_W, WS_ROW_MAX_W);
        let n = workspaces.len() as i32;
        let room = area.size.h - 2 * (WS_ROW_H + 3 * WS_ROW_GAP);
        let per_column = ((room + WS_ROW_GAP) / (WS_ROW_H + WS_ROW_GAP)).max(1);
        let group = match layout.grid() {
            Some((_, columns)) if n <= per_column => columns,
            _ => usize::MAX,
        };
        let gaps = |i: usize| (i / group) as i32 * 2 * WS_ROW_GAP;
        let shown = n.min(per_column);
        let height = shown * WS_ROW_H + (shown - 1).max(0) * WS_ROW_GAP + gaps(workspaces.len().saturating_sub(1));
        let top = area.loc.y + (area.size.h - height) / 2;
        let landing = match self.drag {
            Some(drag) if layout.grid().is_some() => {
                let (dx, dy) = if drag.axis == Axis::Horizontal { (drag.landing, 0) } else { (0, drag.landing) };
                layout.cell_beside(dx, dy)
            }
            Some(drag) if drag.axis == Axis::Vertical => layout.active_workspace().checked_add_signed(drag.landing),
            _ => None,
        };
        let current = landing.unwrap_or(layout.active_workspace()).min(workspaces.len().saturating_sub(1));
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
    pub(crate) fn grid_rows(&self, facts: impl FnOnce() -> Option<GridFacts>) -> Rc<Vec<GridRow>> {
        if let Some(rows) = self.overview.grids.get(self.stamp, &()) {
            return rows;
        }
        let rows = match (self.view == View::Overview).then(facts).flatten() {
            Some(facts) => self.grid_rows_now(&facts),
            None => Vec::new(),
        };
        self.overview.grids.put(self.stamp, (), Rc::new(rows))
    }

    fn grid_rows_now(&self, facts: &GridFacts) -> Vec<GridRow> {
        let view = self.viewport;
        let here = facts.here;
        let count = facts.owned.len() as i32;
        let bottom = view.loc.y + view.size.h;
        let step = WS_ROW_H + WS_ROW_GAP;
        let (x, y, down) = match self.settings_row() {
            Some(settings) => (settings.loc.x, (settings.loc.y + WS_ROW_H + 3 * WS_ROW_GAP).min(bottom - WS_MARGIN - count * step + WS_ROW_GAP), true),
            None => (view.loc.x + WS_MARGIN, bottom - (crate::dock::DOCK_H + WS_ROW_H) / 2, false),
        };
        let named = if count > 1 { DISPLAY_W + WS_ROW_GAP } else { 0 };
        std::iter::once(here)
            .chain((0..facts.owned.len()).filter(|&i| i != here))
            .enumerate()
            .map(|(r, display)| {
                let y = if down { y + r as i32 * step } else { y - r as i32 * step };
                let new = facts.next.filter(|_| display == here);
                let chips: Vec<Chip> = facts.owned[display]
                    .iter()
                    .map(|&g| (g, false))
                    .chain(new.map(|g| (g, true)))
                    .enumerate()
                    .map(|(n, (grid, new))| Chip { grid, new, rect: Rectangle::new((x + named + n as i32 * step, y).into(), (WS_ROW_H, WS_ROW_H).into()) })
                    .collect();
                let width = (named + chips.len().max(1) as i32 * step - WS_ROW_GAP).max(WS_ROW_MAX_W);
                (display, Rectangle::new((x, y).into(), (width, WS_ROW_H).into()), chips)
            })
            .collect()
    }

    pub(crate) fn settings_row(&self) -> Option<Rectangle<i32, Logical>> {
        if self.view != View::Overview {
            return None;
        }
        let last = self.workspace_rows().last()?.row;
        Some(Rectangle::new((last.loc.x, last.loc.y + WS_ROW_H + 3 * WS_ROW_GAP).into(), last.size))
    }

    /// Content only, no shadows, front to back.
    pub(crate) fn overview_tiles(&self) -> Vec<(Window, Rectangle<f64, Logical>)> {
        self.space.elements().rev().filter(|w| !self.dialogs.contains(w) && self.laid_out_here(w)).filter_map(|w| Some((w.clone(), self.tile_rect(w)?))).collect()
    }

    pub(crate) fn tile_rect(&self, window: &Window) -> Option<Rectangle<f64, Logical>> {
        let geometry = self.space.element_geometry(window)?.to_f64();
        Some(self.zoomed(geometry, self.cell_center(window, geometry), self.frame))
    }

    /// `rect` of the laid-out space as the camera shows it, moved apart with the cell whose
    /// center is `anchor`.
    pub(crate) fn zoomed(&self, rect: Rectangle<f64, Logical>, anchor: Point<f64, Logical>, now: Instant) -> Rectangle<f64, Logical> {
        let view = self.viewport;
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
        let view = self.viewport;
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let zoom = self.camera.zoom(now);
        let (x, y) = self.spread_zoom(now);
        Point::from(((anchor.x - center.x) * (x - zoom), (anchor.y - center.y) * (y - zoom))) + self.view_shift(now)
    }

    /// What moves the whole view: the follow in the overview, and past it the grid brought into
    /// the area.
    fn view_shift(&self, now: Instant) -> Point<f64, Logical> {
        let t = self.whole_t(now);
        let follow = self.follow_shown(t, now);
        if t > 0.0 { follow + self.whole_shift(t, now) } else { follow }
    }

    /// The follow as far as it shows: all of it in the overview, none on the ribbon or at a glance.
    fn follow_shown(&self, t: f64, now: Instant) -> Point<f64, Logical> {
        let zoom = self.camera.view_zoom(now);
        let away = ((1.0 - zoom) / (1.0 - self.overview_rest()).max(1e-6)).clamp(0.0, 1.0) * (1.0 - t);
        let (x, y) = &self.overview.follow;
        Point::from((x.value(now), y.value(now))).upscale(away)
    }

    /// How far the camera has come from the overview to the stage past it, 0 to 1.
    fn whole_t(&self, now: Instant) -> f64 {
        let Some(whole) = self.whole_zoom() else { return 0.0 };
        let from = if self.overview_fits() { 1.0 } else { self.overview_zoom() };
        ((from - self.camera.view_zoom(now)) / (from - whole).max(1e-6)).clamp(0.0, 1.0)
    }

    /// The area the whole grid is fitted into: right of the workspace list, between the strip
    /// (and the top tiles' labels) and the dock; what is turned off leaves its room.
    fn whole_area(&self) -> Rectangle<f64, Logical> {
        let area = inside(self.insets, self.viewport).to_f64();
        let list = self.workspace_rows().iter().map(|r| r.row.loc.x + r.row.size.w).max().map_or(area.loc.x, f64::from);
        let labels = if self.settings.flag("overview.labels") && self.labels_above() { LABEL_H } else { 0 };
        let margin = WS_MARGIN as f64;
        let (left, top) = (list + margin, area.loc.y + labels as f64 + margin);
        let (right, bottom) = (area.loc.x + area.size.w - margin, area.loc.y + area.size.h - crate::dock::DOCK_H as f64 - margin);
        // A small display (1024x768 at scale 2) leaves no room beside the list.
        Rectangle::new((left, top).into(), ((right - left).max(0.0), (bottom - top).max(0.0)).into())
    }

    /// The zoom of the stage past the overview, for a grid that does not fit at the overview's:
    /// `overview.whole_zoom`, or where the whole grid fits. Fitted by the overview itself, it is
    /// where the whole grid fits, no nearer than the overview. Never below `WHOLE_MIN_ZOOM`:
    /// past that the grid is panned.
    pub fn whole_zoom(&self) -> Option<f64> {
        let (rows, columns) = self.layout.grid()?;
        let area = self.whole_area();
        let (r, c) = (rows as f64, columns as f64);
        let (w, h) = (self.extent(Axis::Horizontal), self.extent(Axis::Vertical));
        // Each gap is fixed plus in proportion to the zoom.
        let gap = |axis| (self.spread_gap(axis, 0.0), self.spread_gap(axis, 1.0) - self.spread_gap(axis, 0.0));
        let ((gx, gx_zoom), (gy, gy_zoom)) = (gap(Axis::Horizontal), gap(Axis::Vertical));
        let insets = self.insets;
        let fit_x = (area.size.w - (c - 1.0) * gx) / (c * w - insets.horizontal() as f64 + (c - 1.0) * gx_zoom);
        let fit_y = (area.size.h - (r - 1.0) * gy) / (r * h - insets.vertical() as f64 + (r - 1.0) * gy_zoom);
        let zoom = fit_x.min(fit_y).max(WHOLE_MIN_ZOOM);
        let overview = self.overview_zoom();
        match self.settings.flag("overview.fit") {
            true => Some(zoom.min(overview)),
            false => {
                let whole = match self.settings.flag("overview.whole_fit") {
                    true => zoom,
                    false => self.settings.number("overview.whole_zoom").max(WHOLE_MIN_ZOOM),
                };
                (zoom < overview - 0.02 && whole < overview - 0.02).then_some(whole)
            }
        }
    }

    /// How far the whole grid at its zoom overflows the area, each way from the middle.
    pub fn whole_overflow(&self) -> (f64, f64) {
        let (Some((rows, columns)), Some(zoom)) = (self.layout.grid(), self.whole_zoom()) else {
            return (0.0, 0.0);
        };
        let area = self.whole_area();
        let (r, c) = (rows as f64, columns as f64);
        let insets = self.insets;
        let w = (c * self.extent(Axis::Horizontal) - insets.horizontal() as f64) * zoom + (c - 1.0) * self.spread_gap(Axis::Horizontal, zoom);
        let h = (r * self.extent(Axis::Vertical) - insets.vertical() as f64) * zoom + (r - 1.0) * self.spread_gap(Axis::Vertical, zoom);
        (((w - area.size.w) / 2.0).max(0.0), ((h - area.size.h) / 2.0).max(0.0))
    }

    /// Zooming out past the overview (from the ribbon on, when the overview fits the grid)
    /// brings the grid's middle to the area's, plus the pan; only the pan follows the current cell.
    fn whole_shift(&self, t: f64, now: Instant) -> Point<f64, Logical> {
        let area = self.whole_area();
        let (Some(first), Some(last)) = (self.grid_cells.first(), self.grid_cells.last()) else { return Point::default() };
        let grid = (middle(first.to_f64()) + middle(last.to_f64())).downscale(2.0);
        let center = middle(self.viewport.to_f64());
        let (x, y) = self.spread_zoom(now);
        let drawn = center + Point::from(((grid.x - center.x) * x, (grid.y - center.y) * y));
        let pan = Point::from((self.overview.pan.0.value(now), self.overview.pan.1.value(now)));
        (middle(area) + pan - drawn).upscale(t)
    }

    /// Zoomed out, workspaces (and a grid's cells sideways too) stand the overview's gap apart
    /// instead of the ribbon's; in step with the zoom so that entering the overview stays one
    /// motion. The zoom (horizontal, vertical) at which they are spaced.
    fn spread_zoom(&self, now: Instant) -> (f64, f64) {
        self.spread_at(self.camera.zoom(now))
    }

    fn spread_at(&self, zoom: f64) -> (f64, f64) {
        let spread = ((1.0 - zoom) / (1.0 - self.overview_rest()).max(1e-6)).clamp(0.0, 1.0);
        let at = |axis| zoom + spread * self.spread_gap(axis, zoom) / self.extent(axis);
        (at(Axis::Horizontal), at(Axis::Vertical))
    }

    /// The current place is brought into sight only as far as it takes, not to the middle.
    fn reveals(&self) -> bool {
        self.settings.choice("overview.follow") == "reveal"
    }

    fn follow_margin(&self) -> f64 {
        self.overview_gap().max(WS_MARGIN as f64)
    }

    /// What keeps the overview at rest where it was once its layout jumped by `jump` (laid-out
    /// pixels the motion took up).
    pub fn follow_kept(&self, (x, y): (f64, f64)) -> Point<f64, Logical> {
        let (sx, sy) = self.spread_at(self.overview_rest());
        Point::from((x * sx, y * sy))
    }

    /// `rect` of the space at rest where the overview at rest shows it, `follow` off the middle.
    fn overview_rest_rect(&self, rect: Rectangle<f64, Logical>, follow: Point<f64, Logical>) -> Rectangle<f64, Logical> {
        let zoom = self.overview_rest();
        let (center, anchor) = (middle(self.viewport.to_f64()), middle(rect));
        let (sx, sy) = self.spread_at(zoom);
        let at = center + Point::from(((anchor.x - center.x) * sx, (anchor.y - center.y) * sy)) + follow;
        let size = rect.size.upscale(zoom);
        Rectangle::new(at - size.downscale(2.0).to_point(), size)
    }

    /// Where the overview's view rests, from `from`, for the current place laid out at `rest`:
    /// off the middle only while revealing, and then only as far as brings it into sight.
    pub fn follow_target(&self, rest: Rectangle<f64, Logical>, from: Point<f64, Logical>) -> Point<f64, Logical> {
        if !self.reveals() {
            return Point::default();
        }
        let centred = self.overview_rest_rect(rest, Point::default());
        from + into_sight(self.overview_rest_rect(rest, from), centred, self.whole_area(), self.follow_margin())
    }

    /// The pan at a glance, from `from`, that shows the current cell as the overview's follow
    /// does: in the area's middle, or just in sight; never past the grid's edges.
    pub fn whole_follow_pan(&self, from: Point<f64, Logical>) -> Point<f64, Logical> {
        let (Some(zoom), Some(first), Some(last)) = (self.whole_zoom(), self.grid_cells.first(), self.grid_cells.last()) else { return Point::default() };
        let Some(cell) = self.grid_cells.get(self.layout.active_workspace()) else { return Point::default() };
        let area = self.whole_area();
        let (grid, cell) = ((middle(first.to_f64()) + middle(last.to_f64())).downscale(2.0), cell.to_f64());
        let (sx, sy) = self.spread_at(zoom);
        let off = Point::from(((middle(cell).x - grid.x) * sx, (middle(cell).y - grid.y) * sy));
        let size = cell.size.upscale(zoom);
        let at = |pan: Point<f64, Logical>| Rectangle::new(middle(area) + pan + off - size.downscale(2.0).to_point(), size);
        let centred = Point::default() - off;
        let pan = match self.reveals() {
            true => from + into_sight(at(from), at(centred), area, self.follow_margin()),
            false => centred,
        };
        let (x, y) = self.whole_overflow();
        Point::from((pan.x.clamp(-x, x), pan.y.clamp(-y, y)))
    }

    /// What the overview at `zoom` adds to the laid-out gap (the insets, zoomed) to make it the
    /// overview's; less than nothing where the laid-out one is wider. A ribbon's columns keep theirs.
    fn spread_gap(&self, axis: Axis, zoom: f64) -> f64 {
        let laid = match axis {
            Axis::Horizontal if self.layout.grid().is_none() => return 0.0,
            Axis::Horizontal => self.insets.horizontal(),
            Axis::Vertical => self.insets.vertical(),
        };
        self.overview_gap() - laid as f64 * zoom
    }

    pub fn pan_zoom(&self, axis: Axis, now: Instant) -> f64 {
        let (x, y) = self.spread_zoom(now);
        match axis {
            Axis::Horizontal => x,
            Axis::Vertical => y,
        }
    }

    /// The grid's empty cells as the overview shows them.
    pub(crate) fn empty_cells(&self) -> Vec<(usize, Rectangle<f64, Logical>)> {
        let now = self.frame;
        let workspaces = self.layout.workspaces();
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

    /// A tile's label row: above it in the gap, over its top, or over its bottom. None where there are no labels
    /// or the tile is too small to bear one over it.
    pub(crate) fn tile_label(&self, tile: Rectangle<f64, Logical>) -> Option<Rectangle<f64, Logical>> {
        let h = LABEL_H as f64;
        match (self.settings.flag("overview.labels"), self.labels_above()) {
            (false, _) => None,
            (true, true) => Some(Rectangle::new(tile.loc - Point::from((0.0, h)), (tile.size.w, h).into())),
            (true, false) if tile.size.h < 3.0 * h || tile.size.w < 3.0 * h => None,
            (true, false) if self.labels_below() => Some(Rectangle::new(tile.loc + Point::from((0.0, tile.size.h - h)), (tile.size.w, h).into())),
            (true, false) => Some(Rectangle::new(tile.loc, (tile.size.w, h).into())),
        }
    }

    /// A tile's close button and where a finger takes it, from its label row: never onto the
    /// window below a row above it, never off the tile it is over.
    pub(crate) fn tile_close(&self, tile: Rectangle<f64, Logical>) -> Option<(Rectangle<f64, Logical>, Rectangle<f64, Logical>)> {
        let row = self.tile_label(tile)?;
        let d = CLOSE_D as f64;
        let circle = Rectangle::new((row.loc.x + row.size.w - CLOSE_INSET as f64 - d, row.loc.y + CLOSE_INSET as f64).into(), (d, d).into());
        let mut hit = around(circle, self.mm(TARGET_MM));
        if row.loc.y < tile.loc.y {
            hit.loc.y = hit.loc.y.min(tile.loc.y - hit.size.h);
        } else {
            hit.loc.y = hit.loc.y.max(tile.loc.y).min(tile.loc.y + tile.size.h - hit.size.h);
            hit.loc.x = hit.loc.x.min(tile.loc.x + tile.size.w - hit.size.w);
        }
        Some((circle, hit))
    }

    fn overview_alpha(&self) -> f32 {
        let now = self.frame;
        let zoom = self.camera.view_zoom(now);
        (((1.0 - zoom) / (1.0 - self.overview_rest()).max(1e-6)).clamp(0.0, 1.0) * self.camera.presence(now)) as f32
    }

    /// In over the first 10 mm of a workspace move, out over the last; a grid's cells move
    /// sideways too.
    fn workspace_move_alpha(&self, motion: &(Motion, Motion)) -> f32 {
        let now = self.frame;
        let sideways = if self.layout.grid().is_some() { motion.0.value(now).abs() } else { 0.0 };
        ((motion.1.value(now).abs().max(sideways) / self.mm(10.0)).min(1.0) * self.camera.presence(now)) as f32
    }
}

/// The overview's own finger, as it draws it: how far a close button is held, on which row, and
/// a grid's button being dragged.
#[derive(Debug, Clone, Copy, Default)]
pub struct Held {
    pub progress: Option<f64>,
    pub row: Option<usize>,
    pub grid: Option<(usize, Point<f64, Logical>)>,
}

impl Overview {
    pub fn tick(&mut self, now: Instant) {
        for slide in [&mut self.pan.0.slide, &mut self.pan.1.slide, &mut self.follow.0, &mut self.follow.1] {
            slide.settled(now, crate::motion::SETTLED_PX);
        }
        if self.hint.as_ref().is_some_and(|(_, until, _)| *until <= now) {
            self.hint = None;
        }
    }

    /// `closing`: a close button held, as far as it is.
    pub fn animating(&self, closing: Option<f64>) -> bool {
        [&self.pan.0.slide, &self.pan.1.slide, &self.follow.0, &self.follow.1].iter().any(|s| s.motion.is_moving())
            || closing.is_some_and(|p| p < 1.0)
            || self.hint.as_ref().is_some_and(|(_, _, fill)| fill.motion.is_moving())
    }

    /// The list of workspaces, the grids' buttons, the settings row, the empty cells' places and
    /// the tiles' labels.
    pub fn render<R>(scene: &Scene, draw: &mut Draw<R>, motion: &(Motion, Motion), held: Held, facts: Option<GridFacts>, blurred: Option<&crate::wallpaper::Blurred>) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let Draw { renderer, paint, icons, scale } = draw;
        let (renderer, scale) = (&mut **renderer, *scale);
        let alpha = scene.overview_alpha();
        let shown = alpha.max(scene.workspace_move_alpha(motion));
        let view = scene.viewport;
        if shown < 0.01 {
            return Vec::new();
        }
        let screen = view.to_f64();
        let mut elements = Vec::new();
        let hint = scene.overview.hint.as_ref().map(|(i, _, fill)| (*i, fill.value(scene.frame)));
        for row in scene.workspace_rows().iter() {
            let held_here = held.progress.filter(|_| held.row == Some(row.index));
            let hinted = hint.filter(|(i, _)| *i == row.index).map(|(_, fill)| fill);
            let room = row.row.size.w - (WS_PAD + WS_CLOSE_D + WS_TEXT_GAP) - WS_PAD;
            let title = paint.fit(&row.title, FONT_BODY, room);
            let block = Block { width: 0, lines: 1, bold: row.current };
            let label = paint.block(&title, FONT_BODY, pal().white, scale, block);
            let text_at = Point::from((row.row.loc.x + WS_PAD + WS_CLOSE_D + WS_TEXT_GAP, row.row.loc.y + (WS_ROW_H - label.size.h) / 2));
            elements.extend(label.shell(renderer, text_at, scale, shown));
            if !row.windows.is_empty() {
                elements.extend(crate::draw::close_disc(paint, renderer, row.close.to_i32_round(), CLOSE_FONT + 4.0, role(Role::OverviewRaised), scale, shown));
            }
            if let Some(p) = held_here.or(hinted) {
                elements.extend(crate::draw::progress_fill(paint, renderer, row.row, WS_ROW_H / 2, role(Role::OverviewClosing), p, scale, shown));
            }
            if crate::parts::outlined() {
                let edge = if row.current { pal().lit } else { pal().edge };
                elements.extend(crate::parts::edged(paint, renderer, row.row, WS_ROW_H / 2, pal().osd_bg, edge, scale, shown));
            } else {
                let bg = paint.rounded(row.row.size, WS_ROW_H / 2, if row.current { role(Role::OverviewCurrent) } else { role(Role::OverviewButton) }, scale);
                elements.extend(bg.shell(renderer, row.row.loc, scale, shown));
            }
        }
        if alpha < 0.01 {
            return elements;
        }
        let dragged = held.grid;
        let (names, used, shown) = facts.as_ref().map(|f| (f.names.clone(), f.used.clone(), f.shown.clone())).unwrap_or_default();
        let rows = scene.grid_rows(|| facts);
        let mut chips: Vec<(usize, bool, Rectangle<i32, Logical>)> = Vec::new();
        if let Some((grid, at)) = dragged {
            let size = Size::from((WS_ROW_H, WS_ROW_H));
            chips.push((grid, false, Rectangle::new(at.to_i32_round() - Point::from((WS_ROW_H / 2, WS_ROW_H / 2)), size)));
        }
        chips.extend(rows.iter().flat_map(|(_, _, c)| c).filter(|c| dragged.is_none_or(|(g, _)| g != c.grid || c.new)).map(|c| (c.grid, c.new, c.rect)));
        for (grid, new, chip) in chips {
            let current = scene.grid;
            let text = if new { "+".to_owned() } else { (grid + 1).to_string() };
            let label = paint.block(&text, FONT_BODY + 2.0, pal().white, scale, Block { width: 0, lines: 1, bold: !new && grid == current });
            let at = chip.loc + Point::from(((chip.size.w - label.size.w) / 2, (chip.size.h - label.size.h) / 2 - if new { 0 } else { 3 }));
            elements.extend(label.shell(renderer, at, scale, alpha));
            if !new && used.contains(&grid) {
                let dot = paint.rounded((6, 6).into(), 3, pal().white, scale);
                let at = chip.loc + Point::from(((chip.size.w - 6) / 2, chip.size.h - 11));
                elements.extend(dot.shell(renderer, at, scale, alpha));
            }
            let bg = match (new, grid == current, shown.contains(&grid)) {
                (false, true, _) => role(Role::OverviewCurrent),
                (false, false, true) => role(Role::OverviewRaised),
                _ => role(Role::OverviewButton),
            };
            let shape = paint.rounded(chip.size, RADIUS_SMALL, bg, scale);
            elements.extend(shape.shell(renderer, chip.loc, scale, alpha));
        }
        if names.len() > 1 {
            for (display, band, _) in rows.iter() {
                let name = paint.fit(&names[*display], FONT_LABEL, DISPLAY_W - 2 * WS_PAD);
                let label = paint.label(&name, FONT_LABEL, pal().white, scale);
                let at = band.loc + Point::from(((DISPLAY_W - label.size.w) / 2, (WS_ROW_H - label.size.h) / 2));
                elements.extend(label.shell(renderer, at, scale, alpha));
                let over = dragged.is_some_and(|(_, at)| band.to_f64().contains(at));
                let tag = paint.rounded((DISPLAY_W, WS_ROW_H).into(), WS_ROW_H / 2, role(Role::OverviewButton), scale);
                elements.extend(tag.shell(renderer, band.loc, scale, alpha));
                if dragged.is_some() {
                    let fill = paint.rounded(band.size + Size::from((2 * WS_PAD, 2 * WS_PAD)), WS_ROW_H / 2 + WS_PAD, if over { role(Role::OverviewRaised) } else { role(Role::OverviewButton) }, scale);
                    elements.extend(fill.shell(renderer, band.loc - Point::from((WS_PAD, WS_PAD)), scale, alpha));
                }
            }
        }
        if let Some(row) = scene.settings_row() {
            let label = paint.label(&tr!("overview-settings"), FONT_BODY, pal().white, scale);
            let text_at = Point::from((row.loc.x + WS_PAD + WS_CLOSE_D + WS_TEXT_GAP, row.loc.y + (WS_ROW_H - label.size.h) / 2));
            elements.extend(label.shell(renderer, text_at, scale, alpha));
            let icon = Rectangle::new((row.loc.x + WS_PAD + (WS_CLOSE_D - 20) / 2, row.loc.y + (WS_ROW_H - 20) / 2).into(), (20, 20).into());
            if let Some(i) = icons.named("preferences-system-symbolic", (20.0 * scale).round() as u32).ready() {
                elements.extend(i.shell(renderer, icon, scale, alpha));
            }
            let fill = if crate::parts::outlined() { pal().osd_bg } else { role(Role::OverviewButton) };
            elements.extend(crate::parts::card(paint, renderer, row, WS_ROW_H / 2, fill, scale, alpha));
        }
        let zoom = scene.camera.zoom(scene.frame);
        let fit_zoom = if scene.view == View::Overview { scene.camera_target().0 } else { scene.overview_zoom() };
        // Drawn once at the size the zoom settles on and stretched on the way there.
        let settled = view.size.to_f64().upscale(fit_zoom).to_i32_round::<i32>();
        let style = crate::empty_art::Style::of(scene.settings.choice("overview.empty_style"));
        let resting = !motion.0.is_moving() && !motion.1.is_moving() && (zoom - scene.camera_target().0).abs() < 1e-3;
        for (index, cell) in scene.empty_cells() {
            if !cell.overlaps(screen) {
                continue;
            }
            if style == crate::empty_art::Style::Frosted
                && let Some(blurred) = blurred
            {
                let rim = crate::empty_art::label(paint, style, index, settled, RADIUS_SMALL, scale);
                elements.extend(rim.shell_sized(renderer, cell.to_i32_round().loc, cell.to_i32_round().size, scale, alpha));
                let place = Rectangle::new(cell.loc - view.loc.to_f64(), cell.size);
                let mut kept = scene.overview.frosted.borrow_mut();
                let last = kept.iter().position(|(i, _)| *i == index);
                let key = match last {
                    Some(at) if !resting => kept[at].1,
                    _ => {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        let p = place.to_i32_round::<i32>();
                        ("frosted", blurred.id, index, (p.loc.x, p.loc.y, p.size.w, p.size.h), (settled.w, settled.h), (scale * 100.0) as u64).hash(&mut h);
                        let key = h.finish();
                        match last {
                            Some(at) => kept[at].1 = key,
                            None => kept.push((index, key)),
                        }
                        key
                    }
                };
                let glass = crate::empty_art::frosted(paint, key, blurred, place, settled, RADIUS_SMALL, scale);
                elements.extend(glass.shell_sized(renderer, cell.to_i32_round().loc, cell.to_i32_round().size, scale, alpha));
                continue;
            }
            let cell = cell.to_i32_round::<i32>();
            if style == crate::empty_art::Style::Cover {
                let font = (cell.size.h as f32 * 0.11).clamp(11.0, 30.0);
                let name = crate::empty::cell_name(scene.settings, scene.grid, index);
                elements.extend(crate::draw::centered(paint, renderer, &name, font, pal().white, cell, scale, alpha));
            }
            let slot = match style {
                crate::empty_art::Style::Hole => paint.rounded(settled, RADIUS_SMALL, pal().hole, scale),
                _ => crate::empty_art::label(paint, style, index, settled, RADIUS_SMALL, scale),
            };
            elements.extend(slot.shell_sized(renderer, cell.loc, cell.size, scale, alpha));
        }
        if !scene.settings.flag("overview.labels") {
            return elements;
        }
        let over = !scene.labels_above();
        for (window, tile) in scene.overview_tiles() {
            if !tile.overlaps(screen) {
                continue;
            }
            let (Some(row), Some((circle, _))) = (scene.tile_label(tile), scene.tile_close(tile)) else { continue };
            let row = row.to_i32_round::<i32>();
            elements.extend(crate::draw::close_disc(paint, renderer, circle.to_i32_round(), CLOSE_FONT, role(Role::OverviewRaised), scale, alpha));

            // Fitted to the tile as the overview shows it, so the cut holds still while the
            // camera moves.
            let info = ipc_window(&window);
            let title_x = LABEL_PAD + LABEL_ICON + LABEL_PAD / 2;
            let room = (tile.size.w * fit_zoom / zoom) as i32 - title_x - (LABEL_H - CLOSE_INSET);
            let text = info.title.or(info.app_id.clone()).unwrap_or_default();
            if room > FONT_LABEL as i32 && !text.is_empty() {
                let title = paint.fit(&text, FONT_LABEL, room);
                let label = paint.label(&title, FONT_LABEL, pal().white, scale);
                let loc = row.loc + Point::from((title_x, (LABEL_H - label.size.h) / 2));
                elements.extend(label.shell(renderer, loc, scale, alpha));
            }
            let icon = Rectangle::new(row.loc + Point::from((LABEL_PAD, (LABEL_H - LABEL_ICON) / 2)), (LABEL_ICON, LABEL_ICON).into());
            let px = (LABEL_ICON as f64 * scale).round() as u32;
            match info.app_id.as_deref().and_then(|id| icons.get(id, px).ready()) {
                Some(i) => elements.extend(i.shell(renderer, icon, scale, alpha)),
                None => {
                    let color = crate::draw::app_tile_color(info.app_id.as_deref());
                    let tile = paint.rounded(icon.size, LABEL_ICON / 4, color, scale);
                    elements.extend(tile.shell(renderer, icon.loc, scale, alpha));
                }
            }
            if over {
                let bar = paint.rounded(row.size, RADIUS_SMALL, role(Role::OverviewLabelOver), scale);
                elements.extend(bar.shell(renderer, row.loc, scale, alpha));
            }
        }
        elements
    }
}

/// The overview's geometry on the display at hand, for the shell's decisions and fingers.
impl Subline {
    pub fn scene(&self) -> Option<Scene<'_>> {
        let output = self.current_output().or(self.main_output())?;
        let desk = self.desk();
        Some(Scene {
            viewport: self.space.output_geometry(output)?,
            insets: self.insets(),
            px_per_mm: self.px_per_mm(output),
            frame: self.frame,
            stamp: self.layout_stamp(),
            view: desk.shell.view,
            whole: desk.shell.whole,
            dock: desk.shell.dock,
            grid: self.grid_at_hand(),
            layout: self.layout(),
            settings: &self.settings,
            drag: self.drag,
            camera: &desk.camera,
            motion: &desk.motion,
            cells: &desk.cells,
            grid_cells: &desk.grid_cells,
            overview: &desk.overview,
            space: &self.space,
            dialogs: &self.dialogs,
        })
    }

    /// The rows of grid buttons' facts, with display `here` as this one.
    pub fn grid_facts(&self, here: usize) -> GridFacts {
        GridFacts {
            here,
            names: self.displays.list.iter().map(|d| d.output.name()).collect(),
            owned: (0..self.displays.list.len()).map(|i| self.grids_of_display(i)).collect(),
            next: self.next_grid(),
            used: (0..self.grids.len()).filter(|&g| self.grids.get(g).windows().next().is_some()).collect(),
            shown: (0..self.grids.len()).filter(|&g| self.display_of_grid(g).is_some()).collect(),
        }
    }

    pub(crate) fn workspace_rows(&self) -> Rc<Vec<WorkspaceRow>> {
        self.scene().map_or_else(|| Rc::new(Vec::new()), |s| s.workspace_rows())
    }

    pub(crate) fn grid_rows(&self) -> Rc<Vec<GridRow>> {
        let here = self.current_index();
        self.scene().map_or_else(|| Rc::new(Vec::new()), |s| s.grid_rows(|| here.map(|h| self.grid_facts(h))))
    }

    pub(crate) fn grid_chips(&self) -> Vec<Chip> {
        self.grid_rows().iter().flat_map(|(_, _, chips)| chips.iter().cloned()).collect()
    }

    fn settings_row(&self) -> Option<Rectangle<i32, Logical>> {
        self.scene()?.settings_row()
    }

    pub(crate) fn overview_tiles(&self) -> Vec<(Window, Rectangle<f64, Logical>)> {
        self.scene().map(|s| s.overview_tiles()).unwrap_or_default()
    }

    pub(crate) fn tile_rect(&self, window: &Window) -> Option<Rectangle<f64, Logical>> {
        self.scene()?.tile_rect(window)
    }

    pub fn whole_zoom(&self) -> Option<f64> {
        self.scene()?.whole_zoom()
    }

    pub fn overview_fits(&self) -> bool {
        self.scene().is_some_and(|s| s.overview_fits())
    }

    pub fn whole_stage(&self) -> bool {
        self.scene().is_some_and(|s| s.whole_stage())
    }

    pub fn overview_rest(&self) -> f64 {
        self.scene().map_or(self.overview_zoom(), |s| s.overview_rest())
    }

    /// The whole view comes in on the grid's middle, or where it shows the current cell when it
    /// follows it.
    pub fn whole_pan_reset(&mut self) {
        let follows = self.settings.flag("overview.whole_follow");
        let pan = self.scene().filter(|_| follows).map_or_else(Point::default, |s| s.whole_follow_pan(Point::default()));
        self.desk_mut().overview.pan = (Scroller { slide: Slide::at(pan.x), ..Default::default() }, Scroller { slide: Slide::at(pan.y), ..Default::default() });
    }

    /// Another grid comes in on its middle, its current cell in the middle of the overview.
    pub fn overview_reset(&mut self) {
        let overview = &mut self.desk_mut().overview;
        (overview.pan, overview.follow) = Default::default();
    }

    /// A hand takes the view along `axis`: what the follow kept off the current cell goes into
    /// the motion it holds, in laid-out pixels.
    pub fn follow_fold(&mut self, axis: Axis) -> f64 {
        let now = Instant::now();
        let Some(scene) = self.scene() else { return 0.0 };
        let shown = scene.follow_shown(scene.whole_t(now), now);
        let (moved, zoom) = (along(axis, shown), scene.pan_zoom(axis, now));
        let follow = &mut self.desk_mut().overview.follow;
        *match axis {
            Axis::Horizontal => &mut follow.0,
            Axis::Vertical => &mut follow.1,
        } = Slide::default();
        moved / zoom.max(1e-6)
    }

    /// The display at hand was laid out with its current place at `rest` (at rest, in the
    /// space) after its layout jumped by `jump` (laid-out pixels the motion took up), or afresh
    /// (None). In the overview the view keeps where it was and brings the place into sight, or
    /// comes to it, as `overview.follow` says; at a glance it moves as well when it follows.
    pub(crate) fn overview_follow(&mut self, jump: Option<(f64, f64)>, rest: Rectangle<f64, Logical>) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let size = self.viewport().map_or_else(Size::default, |v| v.size);
        let overview = &mut self.desk_mut().overview;
        let landing = std::mem::take(&mut overview.landing);
        let fresh = jump.is_none() || std::mem::replace(&mut overview.follow_size, size) != size;
        if fresh {
            overview.follow = Default::default();
        }
        let desk = self.desk();
        if desk.shell.view != View::Overview || matches!(desk.motion, (Motion::Drag { .. }, _) | (_, Motion::Drag { .. })) {
            return;
        }
        let Some(scene) = self.scene() else { return };
        let follow = (!fresh).then(|| {
            let (x, y) = &desk.overview.follow;
            let kept = if landing { Point::default() } else { scene.follow_kept(jump.unwrap_or_default()) };
            scene.follow_target(rest, Point::from((x.target, y.target)) + kept)
        });
        let (x, y) = &desk.overview.pan;
        let held = x.slide.is_held() || y.slide.is_held();
        let pan = (desk.shell.whole && !held && self.settings.flag("overview.whole_follow")).then(|| scene.whole_follow_pan(Point::from((x.slide.target, y.slide.target))));
        let overview = &mut self.desk_mut().overview;
        if let Some(to) = follow {
            overview.follow.0.aim(to.x, now, omega);
            overview.follow.1.aim(to.y, now, omega);
        }
        if let Some(to) = pan {
            overview.pan.0.slide.aim(to.x, now, omega);
            overview.pan.1.slide.aim(to.y, now, omega);
        }
        self.request_redraw();
    }

    /// Off the overview, or coming to the middle, the view lets go of what the follow kept.
    pub fn follow_release(&mut self) {
        let reveals = self.scene().is_some_and(|s| s.reveals());
        if self.desk().shell.view == View::Overview && reveals {
            return;
        }
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let follow = &mut self.desk_mut().overview.follow;
        follow.0.aim(0.0, now, omega);
        follow.1.aim(0.0, now, omega);
    }

    fn whole_pan(&mut self, axis: Axis) -> &mut Scroller {
        match axis {
            Axis::Horizontal => &mut self.desk_mut().overview.pan.0,
            Axis::Vertical => &mut self.desk_mut().overview.pan.1,
        }
    }

    fn whole_pan_range(&self, axis: Axis) -> f64 {
        let (x, y) = self.scene().map_or((0.0, 0.0), |s| s.whole_overflow());
        match axis {
            Axis::Horizontal => x,
            Axis::Vertical => y,
        }
    }

    /// The fingers move the grid; past its edges it gives like the ribbon's ends.
    fn whole_pan_hold(&mut self, axis: Axis, value: f64) {
        let range = self.whole_pan_range(axis);
        let give = self.extent(axis) * crate::theme::GIVE;
        self.whole_pan(axis).fit(-range, range, give).drag(value);
    }

    /// Unlike a list's, the grid keeps its speed when let go past an edge, as long as it pans.
    fn whole_pan_release(&mut self, axis: Axis, velocity: f64) {
        let range = self.whole_pan_range(axis);
        let config = self.recognizer.config.clone();
        let pan = self.whole_pan(axis);
        let give = pan.give;
        pan.fit(-range, range, give).fling(velocity, range > 0.0, Instant::now(), &config);
        self.request_redraw();
    }

    fn pan_zoom(&self, axis: Axis, now: Instant) -> f64 {
        self.scene().map_or(1.0, |s| s.pan_zoom(axis, now))
    }

    pub(crate) fn empty_cells(&self) -> Vec<(usize, Rectangle<f64, Logical>)> {
        self.scene().map(|s| s.empty_cells()).unwrap_or_default()
    }

    fn tile_close(&self, tile: Rectangle<f64, Logical>) -> Option<(Rectangle<f64, Logical>, Rectangle<f64, Logical>)> {
        self.scene()?.tile_close(tile)
    }

    fn workspace_close_progress(&self) -> Option<f64> {
        match &self.shell_touch {
            Some(ShellTouch { target: Target::WorkspaceClose { done: true, .. }, .. }) => Some(1.0),
            Some(ShellTouch { target: Target::WorkspaceClose { .. }, press: Some(press), .. }) => Some(press.fraction(self.frame)),
            _ => None,
        }
    }

    /// The overview's finger as display `i` draws it: only the display it is on.
    pub fn overview_held(&self, i: usize) -> Held {
        if self.shell_touch.as_ref().is_none_or(|t| t.display.as_ref() != self.displays.list.get(i).map(|d| &d.output)) {
            return Held::default();
        }
        let row = match &self.shell_touch {
            Some(ShellTouch { target: Target::WorkspaceClose { index, .. }, .. }) => Some(*index),
            _ => None,
        };
        let grid = match &self.shell_touch {
            Some(ShellTouch { target: Target::GridDrag(grid), track, .. }) => Some((*grid, track.last)),
            _ => None,
        };
        Held { progress: self.workspace_close_progress(), row, grid }
    }

    /// The overview of display `here`.
    pub fn overview_elements<R>(&mut self, here: &Here, renderer: &mut R, scale: f64) -> Vec<ShellElement<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Clone + Send + 'static,
    {
        let held = self.overview_held(here.display);
        let overview = self.displays.list[here.display].desk.shell.view == View::Overview;
        let facts = (overview || held.grid.is_some()).then(|| self.grid_facts(here.display));
        self.parts(here, |p| {
            let desk = &*p.desk;
            let scene = Scene::of(&p.cx, desk, p.drag, p.space, p.dialogs);
            Overview::render(&scene, &mut crate::surfaces::draw!(p, renderer, scale), &desk.motion, held, facts, desk.wallpaper.blurred.as_deref())
        })
    }
}

pub(crate) fn middle(r: Rectangle<f64, Logical>) -> Point<f64, Logical> {
    r.loc + r.size.downscale(2.0).to_point()
}

/// How far to move `rect` to bring it within `area` less `margin` each way; where `centred` (the
/// same at the middle) lies always counts as in sight.
fn into_sight(rect: Rectangle<f64, Logical>, centred: Rectangle<f64, Logical>, area: Rectangle<f64, Logical>, margin: f64) -> Point<f64, Logical> {
    let axis = |at: f64, size: f64, centred: f64, lo: f64, room: f64| {
        let (lo, hi) = ((lo + margin).min(centred), (lo + room - margin).max(centred + size));
        if at < lo {
            lo - at
        } else if at + size > hi {
            hi - at - size
        } else {
            0.0
        }
    };
    Point::from((
        axis(rect.loc.x, rect.size.w, centred.loc.x, area.loc.x, area.size.w),
        axis(rect.loc.y, rect.size.h, centred.loc.y, area.loc.y, area.size.h),
    ))
}

fn around(rect: Rectangle<f64, Logical>, side: f64) -> Rectangle<f64, Logical> {
    let size: Size<f64, Logical> = (rect.size.w.max(side), rect.size.h.max(side)).into();
    let center = rect.loc + rect.size.downscale(2.0).to_point();
    Rectangle::new(center - size.downscale(2.0).to_point(), size)
}

/// An estimate that holds still: wide for Hangul, narrower for Latin.
fn text_width(text: &str) -> i32 {
    (text.chars().map(|c| if c.is_ascii() { 0.6 } else { 1.0 }).sum::<f64>() * FONT_BODY as f64).ceil() as i32
}
