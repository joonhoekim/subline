use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use smithay::{
    desktop::{Space, Window},
    output::Output,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::{Axis, TouchEvent, VelocityTracker};
use subline_i18n::tr;
use subline_ipc::View;

use crate::look::{Role, role};
use crate::{
    displays::Desk,
    geom::inside,
    gesture::Drag,
    ipc::ipc_window,
    motion::{Camera, Motion, Scroller, Slide},
    render::ShellElement,
    state::{Insets, Subline},
    surfaces::{Cx, Draw, Here, Memo, Stamp},
    text::Block,
    tile::{Layout, Tile},
    touch::{LongPress, TouchTrack, along, other},
};
use crate::{
    look::pal,
    theme::{FONT_BODY, FONT_LABEL, LONG_PRESS, RADIUS_SMALL},
};

const LABEL_H: i32 = 36;
const LABEL_ICON: i32 = 20;
const LABEL_PAD: i32 = 8;
const CLOSE_D: i32 = 24;
/// A tile's label row's measures at `overview.label_size`: all of it grows and shrinks together.
#[derive(Clone, Copy)]
pub(crate) struct LabelSize {
    h: i32,
    icon: i32,
    pad: i32,
    close: i32,
    inset: i32,
    font: f32,
    close_font: f32,
}

impl LabelSize {
    fn at(k: f64) -> Self {
        let s = |v: i32| (v as f64 * k).round() as i32;
        let (h, close) = (s(LABEL_H), s(CLOSE_D));
        Self {
            h,
            icon: s(LABEL_ICON),
            pad: s(LABEL_PAD),
            close,
            inset: (h - close) / 2,
            font: FONT_LABEL * k as f32,
            close_font: CLOSE_FONT * k as f32,
        }
    }
}

/// The least a button takes for a finger, whatever is drawn.
const TARGET_MM: f64 = 9.0;
const CLOSE_FONT: f32 = 18.0;
const ROW_CLOSE_D: i32 = 32;
const ROW_MARGIN: i32 = 8;
const ROW_H: i32 = 44;
const ROW_GAP: i32 = 6;
const ROW_PAD: i32 = 6;
const ROW_TEXT_GAP: i32 = 10;
const ROW_MIN_W: i32 = 180;
const ROW_MAX_W: i32 = 220;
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
    /// Held on a tile it lifts it, on a cell row's close button it closes its windows.
    press: Option<LongPress>,
    /// The display it went down on.
    display: Option<Output>,
}

#[derive(Debug, Clone)]
enum Target {
    Empty,
    Tile(Tile),
    TileClose(Tile),
    /// The button on a fullscreen window's tile that makes it a tile again.
    TileUnfull(Window),
    /// A cell's row in the list.
    Row(usize),
    /// An empty grid cell.
    Cell(usize),
    /// One of the grids' buttons.
    Grid(usize),
    /// The button that makes a new grid here.
    NewGrid,
    /// A grid's button being dragged to another display's row.
    GridDrag(usize),
    Settings,
    RowClose {
        index: usize,
        tiles: Vec<Tile>,
        done: bool,
    },
    /// On the open grid menu: a choice, or away from it.
    GridMenu(Option<crate::grid_menu::GridChoice>),
}

pub(crate) struct CellRow {
    pub index: usize,
    pub tiles: Vec<Tile>,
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
    rows: Memo<(), Rc<Vec<CellRow>>>,
    grids: Memo<(), Rc<Vec<GridRow>>>,
    pub(crate) menu: crate::grid_menu::GridMenu,
}

/// A display's row of grid buttons: the display, the row, its buttons.
pub(crate) type GridRow = (usize, Rectangle<i32, Logical>, Vec<Chip>);

impl Subline {
    pub fn shell_touch(&mut self, t_us: u64, event: TouchEvent) {
        match event {
            TouchEvent::Down { slot, x, y } if self.shell_touch.is_none() => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                self.shell_touch_down(slot, pos);
            }
            TouchEvent::Motion { slot, x, y } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                let Some(mut touch) = self.shell_touch.take().filter(|t| t.track.slot == slot)
                else {
                    return;
                };
                if self.shell_touch_moved(&mut touch, pos, t_us) {
                    self.shell_touch = Some(touch);
                }
            }
            TouchEvent::Up { slot } => {
                let Some(touch) = self.shell_touch.take().filter(|t| t.track.slot == slot) else {
                    return;
                };
                self.shell_touch_up(touch);
            }
            TouchEvent::Cancel => self.shell_touch = None,
            _ => {}
        }
    }

    fn shell_touch_down(&mut self, slot: u32, pos: Point<f64, Logical>) {
        let target = match self.grid_menu_hit(pos) {
            Some(hit) => Target::GridMenu(hit),
            None => self.overview_target(pos),
        };
        let press = match target {
            Target::RowClose { .. } => Some(LongPress::arm(
                &self.loop_handle,
                LONG_PRESS,
                (),
                |state, press, ()| state.row_close_held(press),
            )),
            Target::Tile(_) => Some(LongPress::arm(
                &self.loop_handle,
                LONG_PRESS,
                (),
                |state, press, ()| state.overview_tile_held(press),
            )),
            Target::Grid(_) => Some(LongPress::arm(
                &self.loop_handle,
                LONG_PRESS,
                (),
                |state, press, ()| state.grid_chip_held(press),
            )),
            _ => None,
        };
        let track = TouchTrack::new(slot, pos, self.recognizer.config.velocity_window_us);
        let display = self.current_output().cloned();
        self.shell_touch = Some(ShellTouch {
            track,
            base: 0.0,
            cross: None,
            target,
            press,
            display,
        });
    }

    /// Whether the overview keeps the finger.
    fn shell_touch_moved(
        &mut self,
        touch: &mut ShellTouch,
        pos: Point<f64, Logical>,
        t_us: u64,
    ) -> bool {
        touch.track.last = pos;
        if let Target::GridMenu(_) = touch.target {
            // Its row under the finger now, as a button follows a finger that slides off it.
            touch.target = Target::GridMenu(self.grid_menu_hit(pos).flatten());
            self.request_redraw();
            return true;
        }
        let threshold = self.mm(self.recognizer.config.move_threshold_mm);
        if let Target::Grid(grid) = touch.target
            && touch.track.past(threshold)
            && self.displays.list.len() > 1
        {
            touch.target = Target::GridDrag(grid);
        }
        if let Target::GridDrag(_) = touch.target {
            self.request_redraw();
            return true;
        }
        if let Some(axis) = touch.track.lock_axis(threshold, Axis::Horizontal) {
            touch.target = Target::Empty;
            self.shell_pan_begin(touch, axis);
        }
        self.shell_pan_move(touch, t_us);
        true
    }

    /// Over the whole grid a finger pans it both ways; over the overview it moves between cells
    /// as three fingers do.
    fn shell_pan_begin(&mut self, touch: &mut ShellTouch, axis: Axis) {
        if self.desk().shell.whole {
            let velocity = VelocityTracker::new(self.recognizer.config.velocity_window_us);
            let now = Instant::now();
            touch.base = self.whole_pan(axis).value(now);
            touch.cross = Some((self.whole_pan(other(axis)).value(now), velocity));
        } else {
            let commit = self
                .recognizer
                .config
                .commit_of(self.extent(axis) / self.mm(1.0));
            self.drag_begin(axis, 1.0, commit);
        }
    }

    /// The camera's motion on `axis` held by the finger, from where it is now.
    pub(crate) fn pan_drag(&mut self, axis: Axis) -> f64 {
        let kept = self.follow_fold(axis);
        let motion = self.motion_mut(axis);
        let base = motion.value(Instant::now()) + kept;
        *motion = Motion::Drag { offset: base };
        base
    }

    fn shell_pan_move(&mut self, touch: &mut ShellTouch, t_us: u64) {
        let Some(axis) = touch.track.axis else { return };
        let d = touch.track.moved();
        if self.desk().shell.whole {
            touch.track.velocity.push(t_us, along(axis, d));
            self.whole_pan_hold(axis, touch.base + along(axis, d));
            if let Some((base, velocity)) = &mut touch.cross {
                velocity.push(t_us, along(other(axis), d));
                let base = *base;
                self.whole_pan_hold(other(axis), base + along(other(axis), d));
            }
        } else {
            let delta = along(axis, d) / self.extent(axis);
            touch.track.velocity.push(t_us, delta);
            self.swipe_update(delta);
        }
        // A drag moves: the frame's tick lays it out, the lift commits it.
        self.request_redraw();
    }

    fn shell_touch_up(&mut self, touch: ShellTouch) {
        let velocity = touch.track.velocity.velocity();
        if let Target::GridDrag(grid) = touch.target {
            if let Some(&(display, _, _)) = self
                .grid_rows()
                .iter()
                .find(|(_, band, _)| band.to_f64().contains(touch.track.last))
            {
                self.give_grid(grid, display);
            }
            self.request_redraw();
            return;
        }
        let Some(axis) = touch.track.axis else {
            self.shell_tap(touch.target, touch.press);
            return;
        };
        let across = touch.cross.as_ref().map(|(_, v)| v.velocity());
        if self.desk().shell.whole {
            if let Some(v) = across {
                self.whole_pan_release(other(axis), v);
            }
            self.whole_pan_release(axis, velocity);
        } else {
            self.swipe_end(
                along(axis, touch.track.moved()) / self.extent(axis),
                velocity,
            );
        }
    }

    fn overview_target(&self, pos: Point<f64, Logical>) -> Target {
        if self.desk().shell.view != View::Overview {
            return Target::Empty;
        }
        if self
            .settings_row()
            .is_some_and(|r| r.to_f64().contains(pos))
        {
            return Target::Settings;
        }
        if let Some(chip) = self
            .grid_chips()
            .into_iter()
            .find(|c| c.rect.to_f64().contains(pos))
        {
            return if chip.new {
                Target::NewGrid
            } else {
                Target::Grid(chip.grid)
            };
        }
        for row in self.cell_rows().iter() {
            if !row.tiles.is_empty() && row.hit.contains(pos) {
                return Target::RowClose {
                    index: row.index,
                    tiles: row.tiles.clone(),
                    done: false,
                };
            }
            if row.row.to_f64().contains(pos) {
                return Target::Row(row.index);
            }
        }
        let comings = self.scene().map(|s| s.coming_tiles()).unwrap_or_default();
        if let Some((id, _)) = comings.iter().find(|(_, r)| {
            self.tile_close(*r)
                .is_some_and(|(_, hit)| hit.contains(pos))
        }) {
            return Target::TileClose(Tile::Coming(*id));
        }
        if let Some((id, _)) = comings.iter().find(|(_, r)| r.contains(pos)) {
            return Target::Tile(Tile::Coming(*id));
        }
        let tiles = self.overview_tiles();
        let scene = self.scene();
        if let Some((window, _)) = tiles.iter().find(|(w, r)| {
            scene
                .as_ref()
                .and_then(|s| s.tile_unfull(w, *r))
                .is_some_and(|(_, hit)| hit.contains(pos))
        }) {
            return Target::TileUnfull(window.clone());
        }
        drop(scene);
        if let Some((window, _)) = tiles.iter().find(|(_, r)| {
            self.tile_close(*r)
                .is_some_and(|(_, hit)| hit.contains(pos))
        }) {
            return Target::TileClose(Tile::Window(window.clone()));
        }
        if let Some((window, _)) = tiles.into_iter().find(|(_, r)| r.contains(pos)) {
            return Target::Tile(Tile::Window(window));
        }
        match self
            .empty_cells()
            .into_iter()
            .find(|(_, r)| r.contains(pos))
        {
            Some((index, _)) => Target::Cell(index),
            None => Target::Empty,
        }
    }

    fn shell_tap(&mut self, target: Target, press: Option<LongPress>) {
        match target {
            Target::TileClose(Tile::Window(window)) => {
                window.toplevel().unwrap().send_close();
                return;
            }
            Target::TileClose(Tile::Coming(id)) => {
                self.coming_remove(id);
                return;
            }
            Target::TileUnfull(window) => {
                self.set_fullscreen(&window, false, None);
                self.request_redraw();
                return;
            }
            Target::Tile(tile) => {
                self.layout_mut().focus_tile(&tile);
            }
            Target::RowClose { index, done, .. } => {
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
                self.set_view(View::Cell);
                self.relayout();
                self.open_settings(None);
                return;
            }
            Target::Row(index) => {
                if self.layout_mut().go_to_cell(index) {
                    self.relayout();
                }
                return;
            }
            Target::Cell(index) => {
                self.layout_mut().go_to_cell(index);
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
            Target::GridMenu(Some(choice)) => {
                self.grid_menu_choose(choice);
                return;
            }
            Target::GridMenu(None) => {
                self.grid_menu_close();
                return;
            }
            Target::Empty => {}
        }
        self.set_view(View::Cell);
        self.relayout();
    }

    /// A grid's button held still opens its menu; the lift that follows does nothing.
    fn grid_chip_held(&mut self, press: LongPress) {
        let Some(ShellTouch {
            target: Target::Grid(grid),
            track: TouchTrack {
                axis: None, last, ..
            },
            press: since,
            ..
        }) = &self.shell_touch
        else {
            return;
        };
        if *since != Some(press) || self.desk().shell.view != View::Overview {
            return;
        }
        let (grid, last) = (*grid, *last);
        let Some(chip) = self
            .grid_chips()
            .into_iter()
            .find(|c| !c.new && c.grid == grid && c.rect.to_f64().contains(last))
        else {
            return;
        };
        self.shell_touch = None;
        self.grid_menu_open(grid, chip.rect);
    }

    /// The grid menu's choice under the finger, to draw pressed.
    pub(crate) fn grid_menu_pressed(&self) -> Option<crate::grid_menu::GridChoice> {
        match &self.shell_touch {
            Some(ShellTouch {
                target: Target::GridMenu(choice),
                ..
            }) => choice.clone(),
            _ => None,
        }
    }

    /// A tile held still is lifted to be put elsewhere; the finger is the lifted tile's now.
    fn overview_tile_held(&mut self, press: LongPress) {
        let Some(ShellTouch {
            target: Target::Tile(tile),
            track:
                TouchTrack {
                    axis: None,
                    slot,
                    last,
                    ..
                },
            press: since,
            ..
        }) = &self.shell_touch
        else {
            return;
        };
        if *since != Some(press) || self.desk().shell.view != View::Overview {
            return;
        }
        let (tile, slot, last) = (tile.clone(), *slot, *last);
        self.shell_touch = None;
        self.tiles_lift(slot, tile, last);
    }

    fn row_close_held(&mut self, press: LongPress) {
        let Some(ShellTouch {
            target: Target::RowClose { tiles, done, .. },
            track: TouchTrack { axis: None, .. },
            press: since,
            ..
        }) = &mut self.shell_touch
        else {
            return;
        };
        if *since != Some(press) || *done {
            return;
        }
        *done = true;
        let tiles = tiles.clone();
        for tile in tiles {
            match tile {
                Tile::Window(window) => window.toplevel().unwrap().send_close(),
                Tile::Coming(id) => self.coming_remove(id),
            }
        }
        self.desk_mut().overview.hint = None;
        self.cue(crate::feedback::Cue::Done);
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
    /// The bottom edge's band, as `Here` has it.
    pub band: i32,
    pub frame: Instant,
    pub stamp: Stamp,
    pub view: View,
    pub whole: bool,
    /// The dock is called up.
    pub dock: bool,
    /// The grid it shows.
    pub grid: usize,
    pub layout: &'a Layout,
    pub settings: &'a subline_config::Settings,
    pub drag: Option<Drag>,
    pub camera: &'a Camera,
    /// The cells' motion along and across.
    pub motion: &'a (Motion, Motion),
    pub cells: &'a [(Window, Rectangle<i32, Logical>)],
    /// The tiles with a card, those still without their window among them.
    pub comings: &'a [crate::launch::Carded],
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
        layout: &'a Layout,
        settings: &'a subline_config::Settings,
        drag: Option<Drag>,
        shell: &crate::shell::Shell,
        camera: &'a Camera,
        motion: &'a (Motion, Motion),
        cells: &'a [(Window, Rectangle<i32, Logical>)],
        comings: &'a [crate::launch::Carded],
        grid_cells: &'a [Rectangle<i32, Logical>],
        overview: &'a Overview,
        space: &'a Space<Window>,
        dialogs: &'a [Window],
    ) -> Self {
        Scene {
            viewport: here.viewport,
            insets: here.insets,
            px_per_mm: here.mm(1.0),
            band: here.band,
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
            comings,
            grid_cells,
            overview,
            space,
            dialogs,
        }
    }

    /// The scene of the display `cx` is made for, from its shell.
    pub fn of(
        cx: &Cx<'a>,
        desk: &'a Desk,
        drag: Option<Drag>,
        space: &'a Space<Window>,
        dialogs: &'a [Window],
    ) -> Self {
        Self::new(
            cx,
            cx.stamp,
            cx.layout,
            cx.settings,
            drag,
            &desk.shell,
            &desk.camera,
            &desk.motion,
            &desk.cells,
            &desk.comings,
            &desk.grid_cells,
            &desk.overview,
            space,
            dialogs,
        )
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

    /// The overview is the grid seen from further away.
    pub fn overview_zoom(&self) -> f64 {
        self.settings.number("overview.zoom")
    }

    /// A grid's overview is its whole grid, no stage beyond it.
    pub fn overview_fits(&self) -> bool {
        self.settings.flag("overview.fit")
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

    /// The visible space between neighbouring cells in the overview.
    pub fn overview_gap(&self) -> f64 {
        let view = self.viewport.size;
        self.settings.number("overview.gap") * view.w.min(view.h) as f64
    }

    fn labels_below(&self) -> bool {
        self.settings.choice("overview.labels_at") == "bottom"
    }

    /// Where the camera rests for the view: zoom and presence.
    pub fn camera_target(&self) -> (f64, f64) {
        match self.view {
            View::Cell => (1.0, 1.0),
            View::Overview if self.whole => {
                (self.whole_zoom().unwrap_or(self.overview_zoom()), 1.0)
            }
            View::Overview => (self.overview_rest(), 1.0),
            // A panel over the windows leaves them where they are.
            View::Home if crate::home::panel(self.settings, self.layout).is_some() => (1.0, 0.0),
            View::Home => (self.overview_zoom(), 0.0),
        }
    }

    /// Laid out around this display's view, not another's.
    pub fn laid_out_here(&self, window: &Window) -> bool {
        let Some(at) = self.space.element_location(window) else {
            return false;
        };
        (at.x - self.viewport.loc.x).abs() < crate::displays::VIEW_STRIDE / 2
    }

    /// The current row is where a swipe would land while one is held. A grid's cells are listed
    /// row by row, a gap between the grid's rows; a list too long for the screen goes on in
    /// another column beside it.
    pub(crate) fn cell_rows(&self) -> Rc<Vec<CellRow>> {
        if let Some(rows) = self.overview.rows.get(self.stamp, &()) {
            return rows;
        }
        self.overview
            .rows
            .put(self.stamp, (), Rc::new(self.cell_rows_now()))
    }

    fn cell_rows_now(&self) -> Vec<CellRow> {
        if !self.settings.flag("overview.list") {
            return Vec::new();
        }
        let view = self.viewport;
        let area = inside(self.insets, view);
        let layout = self.layout;
        let all = layout.cells();
        let titles: Vec<String> = (0..all.len())
            .map(|i| crate::empty::cell_name(self.settings, self.grid, i))
            .collect();
        let text_w = titles.iter().map(|t| text_width(t)).max().unwrap_or(0);
        let width = (ROW_PAD + ROW_CLOSE_D + ROW_TEXT_GAP + text_w + 2 * ROW_PAD)
            .clamp(ROW_MIN_W, ROW_MAX_W);
        let n = all.len() as i32;
        let room = area.size.h - 2 * (ROW_H + 3 * ROW_GAP);
        let per_column = ((room + ROW_GAP) / (ROW_H + ROW_GAP)).max(1);
        let group = match layout.grid() {
            (_, columns) if n <= per_column => columns,
            _ => usize::MAX,
        };
        let gaps = |i: usize| (i / group) as i32 * 2 * ROW_GAP;
        let shown = n.min(per_column);
        let height =
            shown * ROW_H + (shown - 1).max(0) * ROW_GAP + gaps(all.len().saturating_sub(1));
        let top = area.loc.y + (area.size.h - height) / 2;
        let landing = self.drag.and_then(|drag| {
            let (dx, dy) = if drag.axis == Axis::Horizontal {
                (drag.landing, 0)
            } else {
                (0, drag.landing)
            };
            layout.cell_beside(dx, dy)
        });
        let current = landing
            .unwrap_or(layout.current_cell())
            .min(all.len().saturating_sub(1));
        all.iter()
            .zip(titles)
            .enumerate()
            .map(|(i, (ws, title))| {
                let (column, line) = (i as i32 / per_column, i as i32 % per_column);
                let y = top + line * (ROW_H + ROW_GAP) + gaps(i);
                let row = Rectangle::new(
                    (view.loc.x + ROW_MARGIN + column * (width + ROW_MARGIN), y).into(),
                    (width, ROW_H).into(),
                );
                let close = Rectangle::new(
                    (row.loc.x + ROW_PAD, y + (ROW_H - ROW_CLOSE_D) / 2).into(),
                    (ROW_CLOSE_D, ROW_CLOSE_D).into(),
                )
                .to_f64();
                let mut hit = around(close, self.mm(TARGET_MM));
                hit.loc.x = hit.loc.x.max(view.loc.x as f64);
                let tiles = ws.windows().to_vec();
                CellRow {
                    index: i,
                    tiles,
                    title,
                    row,
                    close,
                    hit,
                    current: i == current,
                }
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
        let step = ROW_H + ROW_GAP;
        let (x, y, down) = match self.settings_row() {
            Some(settings) => (
                settings.loc.x,
                (settings.loc.y + ROW_H + 3 * ROW_GAP)
                    .min(bottom - ROW_MARGIN - count * step + ROW_GAP),
                true,
            ),
            None => (
                view.loc.x + ROW_MARGIN,
                bottom - (crate::dock::height(self.band) + ROW_H) / 2,
                false,
            ),
        };
        let named = if count > 1 { DISPLAY_W + ROW_GAP } else { 0 };
        std::iter::once(here)
            .chain((0..facts.owned.len()).filter(|&i| i != here))
            .enumerate()
            .map(|(r, display)| {
                let y = if down {
                    y + r as i32 * step
                } else {
                    y - r as i32 * step
                };
                let new = facts.next.filter(|_| display == here);
                let chips: Vec<Chip> = facts.owned[display]
                    .iter()
                    .map(|&g| (g, false))
                    .chain(new.map(|g| (g, true)))
                    .enumerate()
                    .map(|(n, (grid, new))| Chip {
                        grid,
                        new,
                        rect: Rectangle::new(
                            (x + named + n as i32 * step, y).into(),
                            (ROW_H, ROW_H).into(),
                        ),
                    })
                    .collect();
                let width = (named + chips.len().max(1) as i32 * step - ROW_GAP).max(ROW_MAX_W);
                (
                    display,
                    Rectangle::new((x, y).into(), (width, ROW_H).into()),
                    chips,
                )
            })
            .collect()
    }

    pub(crate) fn settings_row(&self) -> Option<Rectangle<i32, Logical>> {
        if self.view != View::Overview {
            return None;
        }
        let last = self.cell_rows().last()?.row;
        Some(Rectangle::new(
            (last.loc.x, last.loc.y + ROW_H + 3 * ROW_GAP).into(),
            last.size,
        ))
    }

    /// Content only, no shadows, front to back.
    pub(crate) fn overview_tiles(&self) -> Vec<(Window, Rectangle<f64, Logical>)> {
        self.space
            .elements()
            .rev()
            .filter(|w| !self.dialogs.contains(w) && self.laid_out_here(w))
            .filter_map(|w| Some((w.clone(), self.tile_rect(w)?)))
            .collect()
    }

    /// The tiles still without their window, where the camera shows them.
    pub(crate) fn coming_tiles(&self) -> Vec<(u64, Rectangle<f64, Logical>)> {
        self.comings
            .iter()
            .filter(|c| c.waiting)
            .map(|c| (c.id, self.carded_rect(c)))
            .collect()
    }

    pub(crate) fn carded_rect(&self, carded: &crate::launch::Carded) -> Rectangle<f64, Logical> {
        let cell = carded.cell.to_f64();
        self.zoomed(
            carded.rect.to_f64(),
            cell.loc + cell.size.downscale(2.0).to_point(),
            self.frame,
        )
    }

    /// Every tile, with its window or still without, front to back.
    pub(crate) fn tiles(&self) -> Vec<(Tile, Rectangle<f64, Logical>)> {
        let coming = self
            .coming_tiles()
            .into_iter()
            .map(|(id, rect)| (Tile::Coming(id), rect));
        coming
            .chain(
                self.overview_tiles()
                    .into_iter()
                    .map(|(w, rect)| (Tile::Window(w), rect)),
            )
            .collect()
    }

    pub(crate) fn rect_of(&self, tile: &Tile) -> Option<Rectangle<f64, Logical>> {
        match tile {
            Tile::Window(window) => self.tile_rect(window),
            Tile::Coming(id) => self
                .comings
                .iter()
                .find(|c| c.id == *id)
                .map(|c| self.carded_rect(c)),
        }
    }

    pub(crate) fn tile_rect(&self, window: &Window) -> Option<Rectangle<f64, Logical>> {
        let geometry = crate::state::tile_geometry(self.space, window)?.to_f64();
        Some(self.zoomed(geometry, self.cell_center(window, geometry), self.frame))
    }

    /// `rect` of the laid-out space as the camera shows it, moved apart with the cell whose
    /// center is `anchor`.
    pub(crate) fn zoomed(
        &self,
        rect: Rectangle<f64, Logical>,
        anchor: Point<f64, Logical>,
        now: Instant,
    ) -> Rectangle<f64, Logical> {
        let view = self.viewport;
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let zoom = self.camera.zoom(now);
        Rectangle::new(
            center + (rect.loc - center).upscale(zoom) + self.spread_offset(anchor, now),
            rect.size.upscale(zoom),
        )
    }

    /// The center of the cell a window is laid out in, in the space.
    pub fn cell_center(
        &self,
        window: &Window,
        geometry: Rectangle<f64, Logical>,
    ) -> Point<f64, Logical> {
        let cell = self.cell(window).unwrap_or(geometry);
        cell.loc + cell.size.downscale(2.0).to_point()
    }

    /// The cell a window is laid out in, in the space.
    pub fn cell(&self, window: &Window) -> Option<Rectangle<f64, Logical>> {
        self.cells
            .iter()
            .find(|(w, _)| w == window)
            .map(|(_, c)| c.to_f64())
    }

    /// How far the spreading moves what is anchored at `anchor`.
    pub fn spread_offset(&self, anchor: Point<f64, Logical>, now: Instant) -> Point<f64, Logical> {
        let view = self.viewport;
        let center = view.loc.to_f64() + view.size.to_f64().to_point().downscale(2.0);
        let zoom = self.camera.zoom(now);
        let (x, y) = self.spread_zoom(now);
        Point::from((
            (anchor.x - center.x) * (x - zoom),
            (anchor.y - center.y) * (y - zoom),
        )) + self.view_shift(now)
    }

    /// What moves the whole view: the follow in the overview, and past it the grid brought into
    /// the area.
    fn view_shift(&self, now: Instant) -> Point<f64, Logical> {
        let t = self.whole_t(now);
        let follow = self.follow_shown(t, now);
        if t > 0.0 {
            follow + self.whole_shift(t, now)
        } else {
            follow
        }
    }

    /// The follow as far as it shows: all of it in the overview, none on the cell view or at a glance.
    fn follow_shown(&self, t: f64, now: Instant) -> Point<f64, Logical> {
        let zoom = self.camera.view_zoom(now);
        let away =
            ((1.0 - zoom) / (1.0 - self.overview_rest()).max(1e-6)).clamp(0.0, 1.0) * (1.0 - t);
        let (x, y) = &self.overview.follow;
        Point::from((x.value(now), y.value(now))).upscale(away)
    }

    /// How far the camera has come from the overview to the stage past it, 0 to 1.
    fn whole_t(&self, now: Instant) -> f64 {
        let Some(whole) = self.whole_zoom() else {
            return 0.0;
        };
        let from = if self.overview_fits() {
            1.0
        } else {
            self.overview_zoom()
        };
        ((from - self.camera.view_zoom(now)) / (from - whole).max(1e-6)).clamp(0.0, 1.0)
    }

    /// The area the whole grid is fitted into: right of the cell list, between the top bar
    /// (and the top tiles' labels) and the dock; what is turned off leaves its room.
    fn whole_area(&self) -> Rectangle<f64, Logical> {
        let area = inside(self.insets, self.viewport).to_f64();
        let list = self
            .cell_rows()
            .iter()
            .map(|r| r.row.loc.x + r.row.size.w)
            .max()
            .map_or(area.loc.x, f64::from);
        let margin = ROW_MARGIN as f64;
        let (left, top) = (list + margin, area.loc.y + margin);
        let (right, bottom) = (
            area.loc.x + area.size.w - margin,
            area.loc.y + area.size.h - crate::dock::height(self.band) as f64 - margin,
        );
        // A small display (1024x768 at scale 2) leaves no room beside the list.
        Rectangle::new(
            (left, top).into(),
            ((right - left).max(0.0), (bottom - top).max(0.0)).into(),
        )
    }

    /// The zoom of the stage past the overview, for a grid that does not fit at the overview's:
    /// `overview.whole_zoom`, or where the whole grid fits. Fitted by the overview itself, it is
    /// where the whole grid fits, no nearer than the overview. Never below `WHOLE_MIN_ZOOM`:
    /// past that the grid is panned.
    pub fn whole_zoom(&self) -> Option<f64> {
        let (rows, columns) = self.layout.grid();
        let area = self.whole_area();
        let (r, c) = (rows as f64, columns as f64);
        let (w, h) = (self.extent(Axis::Horizontal), self.extent(Axis::Vertical));
        // Each gap is fixed plus in proportion to the zoom.
        let gap = |axis| {
            (
                self.spread_gap(axis, 0.0),
                self.spread_gap(axis, 1.0) - self.spread_gap(axis, 0.0),
            )
        };
        let ((gx, gx_zoom), (gy, gy_zoom)) = (gap(Axis::Horizontal), gap(Axis::Vertical));
        let insets = self.insets;
        let fit_x = (area.size.w - (c - 1.0) * gx)
            / (c * w - insets.horizontal() as f64 + (c - 1.0) * gx_zoom);
        let fit_y = (area.size.h - (r - 1.0) * gy)
            / (r * h - insets.vertical() as f64 + (r - 1.0) * gy_zoom);
        let zoom = fit_x.min(fit_y).max(WHOLE_MIN_ZOOM);
        let overview = self.overview_zoom();
        match self.settings.flag("overview.fit") {
            true => Some(zoom.min(overview)),
            false => {
                let whole = match self.settings.flag("overview.whole_fit") {
                    true => zoom,
                    false => self
                        .settings
                        .number("overview.whole_zoom")
                        .max(WHOLE_MIN_ZOOM),
                };
                (zoom < overview - 0.02 && whole < overview - 0.02).then_some(whole)
            }
        }
    }

    /// How far the whole grid at its zoom overflows the area, each way from the middle.
    pub fn whole_overflow(&self) -> (f64, f64) {
        let (rows, columns) = self.layout.grid();
        let Some(zoom) = self.whole_zoom() else {
            return (0.0, 0.0);
        };
        let area = self.whole_area();
        let (r, c) = (rows as f64, columns as f64);
        let insets = self.insets;
        let w = (c * self.extent(Axis::Horizontal) - insets.horizontal() as f64) * zoom
            + (c - 1.0) * self.spread_gap(Axis::Horizontal, zoom);
        let h = (r * self.extent(Axis::Vertical) - insets.vertical() as f64) * zoom
            + (r - 1.0) * self.spread_gap(Axis::Vertical, zoom);
        (
            ((w - area.size.w) / 2.0).max(0.0),
            ((h - area.size.h) / 2.0).max(0.0),
        )
    }

    /// Zooming out past the overview (from the cell view on, when the overview fits the grid)
    /// brings the grid's middle to the area's, plus the pan; only the pan follows the current cell.
    fn whole_shift(&self, t: f64, now: Instant) -> Point<f64, Logical> {
        let area = self.whole_area();
        let (Some(first), Some(last)) = (self.grid_cells.first(), self.grid_cells.last()) else {
            return Point::default();
        };
        let grid = (middle(first.to_f64()) + middle(last.to_f64())).downscale(2.0);
        let center = middle(self.viewport.to_f64());
        let (x, y) = self.spread_zoom(now);
        let drawn = center + Point::from(((grid.x - center.x) * x, (grid.y - center.y) * y));
        let pan = Point::from((
            self.overview.pan.0.value(now),
            self.overview.pan.1.value(now),
        ));
        (middle(area) + pan - drawn).upscale(t)
    }

    /// Zoomed out, the cells stand the overview's gap apart instead of the cell view's; in step with
    /// the zoom so that entering the overview stays one motion. The zoom (horizontal, vertical) at
    /// which they are spaced.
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
        self.overview_gap().max(ROW_MARGIN as f64)
    }

    /// What keeps the overview at rest where it was once its layout jumped by `jump` (laid-out
    /// pixels the motion took up).
    pub fn follow_kept(&self, (x, y): (f64, f64)) -> Point<f64, Logical> {
        let (sx, sy) = self.spread_at(self.overview_rest());
        Point::from((x * sx, y * sy))
    }

    /// `rect` of the space at rest where the overview at rest shows it, `follow` off the middle.
    fn overview_rest_rect(
        &self,
        rect: Rectangle<f64, Logical>,
        follow: Point<f64, Logical>,
    ) -> Rectangle<f64, Logical> {
        let zoom = self.overview_rest();
        let (center, anchor) = (middle(self.viewport.to_f64()), middle(rect));
        let (sx, sy) = self.spread_at(zoom);
        let at =
            center + Point::from(((anchor.x - center.x) * sx, (anchor.y - center.y) * sy)) + follow;
        let size = rect.size.upscale(zoom);
        Rectangle::new(at - size.downscale(2.0).to_point(), size)
    }

    /// Where the overview's view rests, from `from`, for the current place laid out at `rest`:
    /// off the middle only while revealing, and then only as far as brings it into sight.
    pub fn follow_target(
        &self,
        rest: Rectangle<f64, Logical>,
        from: Point<f64, Logical>,
    ) -> Point<f64, Logical> {
        if !self.reveals() {
            return Point::default();
        }
        let centred = self.overview_rest_rect(rest, Point::default());
        from + into_sight(
            self.overview_rest_rect(rest, from),
            centred,
            self.whole_area(),
            self.follow_margin(),
        )
    }

    /// The pan at a glance, from `from`, that shows the current cell as the overview's follow
    /// does: in the area's middle, or just in sight; never past the grid's edges.
    pub fn whole_follow_pan(&self, from: Point<f64, Logical>) -> Point<f64, Logical> {
        let (Some(zoom), Some(first), Some(last)) = (
            self.whole_zoom(),
            self.grid_cells.first(),
            self.grid_cells.last(),
        ) else {
            return Point::default();
        };
        let Some(cell) = self.grid_cells.get(self.layout.current_cell()) else {
            return Point::default();
        };
        let area = self.whole_area();
        let (grid, cell) = (
            (middle(first.to_f64()) + middle(last.to_f64())).downscale(2.0),
            cell.to_f64(),
        );
        let (sx, sy) = self.spread_at(zoom);
        let off = Point::from((
            (middle(cell).x - grid.x) * sx,
            (middle(cell).y - grid.y) * sy,
        ));
        let size = cell.size.upscale(zoom);
        let at = |pan: Point<f64, Logical>| {
            Rectangle::new(
                middle(area) + pan + off - size.downscale(2.0).to_point(),
                size,
            )
        };
        let centred = Point::default() - off;
        let pan = match self.reveals() {
            true => from + into_sight(at(from), at(centred), area, self.follow_margin()),
            false => centred,
        };
        let (x, y) = self.whole_overflow();
        Point::from((pan.x.clamp(-x, x), pan.y.clamp(-y, y)))
    }

    /// What the overview at `zoom` adds to the laid-out gap (the insets, zoomed) to make it the
    /// overview's; less than nothing where the laid-out one is wider.
    fn spread_gap(&self, axis: Axis, zoom: f64) -> f64 {
        let laid = match axis {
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
        let all = self.layout.cells();
        self.grid_cells
            .iter()
            .enumerate()
            .filter(|(i, _)| all.get(*i).is_some_and(|ws| ws.windows().is_empty()))
            .map(|(i, cell)| {
                let cell = cell.to_f64();
                (
                    i,
                    self.zoomed(cell, cell.loc + cell.size.downscale(2.0).to_point(), now),
                )
            })
            .collect()
    }

    /// A tile's label row: over its top, or its bottom. None where there are no labels or the
    /// tile is too small to bear one.
    pub(crate) fn label_size(&self) -> LabelSize {
        LabelSize::at(self.settings.number("overview.label_size"))
    }

    pub(crate) fn tile_label(
        &self,
        tile: Rectangle<f64, Logical>,
    ) -> Option<Rectangle<f64, Logical>> {
        let h = self.label_size().h as f64;
        if !self.settings.flag("overview.labels") || tile.size.h < 3.0 * h || tile.size.w < 3.0 * h
        {
            return None;
        }
        let y = if self.labels_below() {
            tile.size.h - h
        } else {
            0.0
        };
        Some(Rectangle::new(
            tile.loc + Point::from((0.0, y)),
            (tile.size.w, h).into(),
        ))
    }

    /// A tile's close button and where a finger takes it, from its label row: never off the tile.
    pub(crate) fn tile_close(
        &self,
        tile: Rectangle<f64, Logical>,
    ) -> Option<(Rectangle<f64, Logical>, Rectangle<f64, Logical>)> {
        let row = self.tile_label(tile)?;
        let size = self.label_size();
        let (d, inset) = (size.close as f64, size.inset as f64);
        let circle = Rectangle::new(
            (row.loc.x + row.size.w - inset - d, row.loc.y + inset).into(),
            (d, d).into(),
        );
        // On a tile too small to give a finger's width away the button is only what is drawn:
        // most of the tile stays the way into the window, not the way to close it.
        let target = self.mm(TARGET_MM);
        let mut hit = if tile.size.w.min(tile.size.h) < 3.0 * target {
            circle
        } else {
            around(circle, target)
        };
        hit.loc.y = hit
            .loc
            .y
            .max(tile.loc.y)
            .min(tile.loc.y + tile.size.h - hit.size.h);
        hit.loc.x = hit.loc.x.min(tile.loc.x + tile.size.w - hit.size.w);
        Some((circle, hit))
    }

    /// On a fullscreen window's tile, the button beside the close button that makes it a tile
    /// again, and where a finger takes it: the close button's side of the two stays its own.
    pub(crate) fn tile_unfull(
        &self,
        window: &Window,
        tile: Rectangle<f64, Logical>,
    ) -> Option<(Rectangle<f64, Logical>, Rectangle<f64, Logical>)> {
        if !crate::fullscreen::marked(window) {
            return None;
        }
        let (close, _) = self.tile_close(tile)?;
        let gap = self.label_size().inset as f64;
        let circle = Rectangle::new(
            (close.loc.x - gap - close.size.w, close.loc.y).into(),
            close.size,
        );
        if circle.loc.x < tile.loc.x {
            return None;
        }
        let target = self.mm(TARGET_MM);
        let mut hit = if tile.size.w.min(tile.size.h) < 3.0 * target {
            circle
        } else {
            around(circle, target)
        };
        hit.loc.y = hit
            .loc
            .y
            .max(tile.loc.y)
            .min(tile.loc.y + tile.size.h - hit.size.h);
        let end = close.loc.x - gap / 2.0;
        hit.size.w = (end - hit.loc.x).min(hit.size.w).max(0.0);
        Some((circle, hit))
    }

    fn overview_alpha(&self) -> f32 {
        let now = self.frame;
        let zoom = self.camera.view_zoom(now);
        (((1.0 - zoom) / (1.0 - self.overview_rest()).max(1e-6)).clamp(0.0, 1.0)
            * self.camera.presence(now)) as f32
    }

    /// In over the first 10 mm of a cell move, out over the last.
    fn cell_move_alpha(&self, motion: &(Motion, Motion)) -> f32 {
        let now = self.frame;
        let sideways = motion.0.value(now).abs();
        ((motion.1.value(now).abs().max(sideways) / self.mm(10.0)).min(1.0)
            * self.camera.presence(now)) as f32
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
        for slide in [
            &mut self.pan.0.slide,
            &mut self.pan.1.slide,
            &mut self.follow.0,
            &mut self.follow.1,
        ] {
            slide.settled(now, crate::motion::SETTLED_PX);
        }
        if self
            .hint
            .as_ref()
            .is_some_and(|(_, until, _)| *until <= now)
        {
            self.hint = None;
        }
        self.menu.fade.tick(now);
    }

    /// `closing`: a close button held, as far as it is.
    pub fn animating(&self, closing: Option<f64>) -> bool {
        [
            &self.pan.0.slide,
            &self.pan.1.slide,
            &self.follow.0,
            &self.follow.1,
        ]
        .iter()
        .any(|s| s.motion.is_moving())
            || closing.is_some_and(|p| p < 1.0)
            || self
                .hint
                .as_ref()
                .is_some_and(|(_, _, fill)| fill.motion.is_moving())
            || self.menu.fade.is_moving()
    }

    /// The list of cells, the grids' buttons, the settings row, the empty cells' places and
    /// the tiles' labels.
    pub fn render<R>(
        scene: &Scene,
        draw: &mut Draw<R>,
        motion: &(Motion, Motion),
        held: Held,
        facts: Option<GridFacts>,
        blurred: Option<&crate::wallpaper::Blurred>,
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
        let (renderer, scale) = (&mut **renderer, *scale);
        let alpha = scene.overview_alpha();
        let shown = alpha.max(scene.cell_move_alpha(motion));
        let view = scene.viewport;
        if shown < 0.01 {
            return Vec::new();
        }
        let screen = view.to_f64();
        let mut elements = Vec::new();
        let hint = scene
            .overview
            .hint
            .as_ref()
            .map(|(i, _, fill)| (*i, fill.value(scene.frame)));
        for row in scene.cell_rows().iter() {
            let held_here = held.progress.filter(|_| held.row == Some(row.index));
            let hinted = hint.filter(|(i, _)| *i == row.index).map(|(_, fill)| fill);
            let room = row.row.size.w - (ROW_PAD + ROW_CLOSE_D + ROW_TEXT_GAP) - ROW_PAD;
            let title = paint.fit(&row.title, FONT_BODY, room);
            let block = Block {
                width: 0,
                lines: 1,
                bold: row.current,
            };
            let label = paint.block(&title, FONT_BODY, pal().white, scale, block);
            let text_at = Point::from((
                row.row.loc.x + ROW_PAD + ROW_CLOSE_D + ROW_TEXT_GAP,
                row.row.loc.y + (ROW_H - label.size.h) / 2,
            ));
            elements.extend(label.shell(renderer, text_at, scale, shown));
            if !row.tiles.is_empty() {
                elements.extend(crate::draw::close_disc(
                    paint,
                    renderer,
                    row.close.to_i32_round(),
                    CLOSE_FONT + 4.0,
                    role(Role::OverviewRaised),
                    scale,
                    shown,
                ));
            }
            if let Some(p) = held_here.or(hinted) {
                elements.extend(crate::draw::progress_fill(
                    paint,
                    renderer,
                    row.row,
                    ROW_H / 2,
                    role(Role::OverviewClosing),
                    p,
                    scale,
                    shown,
                ));
            }
            if crate::parts::outlined() {
                let edge = if row.current { pal().lit } else { pal().edge };
                elements.extend(crate::parts::edged(
                    paint,
                    renderer,
                    row.row,
                    ROW_H / 2,
                    pal().osd_bg,
                    edge,
                    scale,
                    shown,
                ));
            } else {
                let bg = paint.rounded(
                    row.row.size,
                    ROW_H / 2,
                    if row.current {
                        role(Role::OverviewCurrent)
                    } else {
                        role(Role::OverviewButton)
                    },
                    scale,
                );
                elements.extend(bg.shell(renderer, row.row.loc, scale, shown));
            }
        }
        if alpha < 0.01 {
            return elements;
        }
        let dragged = held.grid;
        let (names, used, shown) = facts
            .as_ref()
            .map(|f| (f.names.clone(), f.used.clone(), f.shown.clone()))
            .unwrap_or_default();
        let rows = scene.grid_rows(|| facts);
        let mut chips: Vec<(usize, bool, Rectangle<i32, Logical>)> = Vec::new();
        if let Some((grid, at)) = dragged {
            let size = Size::from((ROW_H, ROW_H));
            chips.push((
                grid,
                false,
                Rectangle::new(
                    at.to_i32_round() - Point::from((ROW_H / 2, ROW_H / 2)),
                    size,
                ),
            ));
        }
        chips.extend(
            rows.iter()
                .flat_map(|(_, _, c)| c)
                .filter(|c| dragged.is_none_or(|(g, _)| g != c.grid || c.new))
                .map(|c| (c.grid, c.new, c.rect)),
        );
        for (grid, new, chip) in chips {
            let current = scene.grid;
            let text = if new {
                "+".to_owned()
            } else {
                (grid + 1).to_string()
            };
            let label = paint.block(
                &text,
                FONT_BODY + 2.0,
                pal().white,
                scale,
                Block {
                    width: 0,
                    lines: 1,
                    bold: !new && grid == current,
                },
            );
            let at = chip.loc
                + Point::from((
                    (chip.size.w - label.size.w) / 2,
                    (chip.size.h - label.size.h) / 2 - if new { 0 } else { 3 },
                ));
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
                let name = paint.fit(&names[*display], FONT_LABEL, DISPLAY_W - 2 * ROW_PAD);
                let label = paint.label(&name, FONT_LABEL, pal().white, scale);
                let at = band.loc
                    + Point::from(((DISPLAY_W - label.size.w) / 2, (ROW_H - label.size.h) / 2));
                elements.extend(label.shell(renderer, at, scale, alpha));
                let over = dragged.is_some_and(|(_, at)| band.to_f64().contains(at));
                let tag = paint.rounded(
                    (DISPLAY_W, ROW_H).into(),
                    ROW_H / 2,
                    role(Role::OverviewButton),
                    scale,
                );
                elements.extend(tag.shell(renderer, band.loc, scale, alpha));
                if dragged.is_some() {
                    let fill = paint.rounded(
                        band.size + Size::from((2 * ROW_PAD, 2 * ROW_PAD)),
                        ROW_H / 2 + ROW_PAD,
                        if over {
                            role(Role::OverviewRaised)
                        } else {
                            role(Role::OverviewButton)
                        },
                        scale,
                    );
                    elements.extend(fill.shell(
                        renderer,
                        band.loc - Point::from((ROW_PAD, ROW_PAD)),
                        scale,
                        alpha,
                    ));
                }
            }
        }
        if let Some(row) = scene.settings_row() {
            let label = paint.label(&tr!("overview-settings"), FONT_BODY, pal().white, scale);
            let text_at = Point::from((
                row.loc.x + ROW_PAD + ROW_CLOSE_D + ROW_TEXT_GAP,
                row.loc.y + (ROW_H - label.size.h) / 2,
            ));
            elements.extend(label.shell(renderer, text_at, scale, alpha));
            let icon = Rectangle::new(
                (
                    row.loc.x + ROW_PAD + (ROW_CLOSE_D - 20) / 2,
                    row.loc.y + (ROW_H - 20) / 2,
                )
                    .into(),
                (20, 20).into(),
            );
            if let Some(i) = icons
                .named("preferences-system-symbolic", (20.0 * scale).round() as u32)
                .ready()
            {
                elements.extend(i.shell(renderer, icon, scale, alpha));
            }
            let fill = if crate::parts::outlined() {
                pal().osd_bg
            } else {
                role(Role::OverviewButton)
            };
            elements.extend(crate::parts::card(
                paint,
                renderer,
                row,
                ROW_H / 2,
                fill,
                scale,
                alpha,
            ));
        }
        let zoom = scene.camera.zoom(scene.frame);
        let fit_zoom = if scene.view == View::Overview {
            scene.camera_target().0
        } else {
            scene.overview_zoom()
        };
        // Drawn once at the size the zoom settles on and stretched on the way there.
        let settled = view.size.to_f64().upscale(fit_zoom).to_i32_round::<i32>();
        let style = crate::empty_art::Style::of(scene.settings.choice("overview.empty_style"));
        let resting = !motion.0.is_moving()
            && !motion.1.is_moving()
            && (zoom - scene.camera_target().0).abs() < 1e-3;
        for (_, cell) in scene.empty_cells() {
            if !cell.overlaps(screen) {
                continue;
            }
            let pane = crate::empty_art::Pane {
                style,
                settled,
                resting,
                blurred,
            };
            elements.extend(pane.elements(
                paint,
                renderer,
                scene.settings,
                view,
                cell,
                scale,
                alpha,
            ));
        }
        if !scene.settings.flag("overview.labels") {
            return elements;
        }
        let size = scene.label_size();
        for (held, tile) in scene.tiles() {
            if !tile.overlaps(screen) {
                continue;
            }
            let window = held.window();
            let (Some(row), Some((circle, _))) = (scene.tile_label(tile), scene.tile_close(tile))
            else {
                continue;
            };
            let row = row.to_i32_round::<i32>();
            elements.extend(crate::draw::close_disc(
                paint,
                renderer,
                circle.to_i32_round(),
                size.close_font,
                role(Role::OverviewRaised),
                scale,
                alpha,
            ));
            if let Some((circle, _)) = window.and_then(|w| scene.tile_unfull(w, tile)) {
                let circle = circle.to_i32_round::<i32>();
                let side = circle.size.w * 3 / 5;
                let mark = Rectangle::new(
                    circle.loc
                        + Point::from(((circle.size.w - side) / 2, (circle.size.h - side) / 2)),
                    (side, side).into(),
                );
                if let Some(icon) = icons
                    .named(
                        "view-restore-symbolic",
                        (side as f64 * scale).round() as u32,
                    )
                    .ready()
                {
                    elements.extend(icon.shell(renderer, mark, scale, alpha));
                }
                elements.extend(
                    paint
                        .rounded(
                            circle.size,
                            circle.size.w / 2,
                            role(Role::OverviewRaised),
                            scale,
                        )
                        .shell(renderer, circle.loc, scale, alpha),
                );
            }

            // Fitted to the tile as the overview shows it, so the cut holds still while the
            // camera moves.
            let info = match &held {
                Tile::Window(window) => ipc_window(window),
                Tile::Coming(id) => {
                    let Some(carded) = scene.comings.iter().find(|c| c.id == *id) else {
                        continue;
                    };
                    subline_ipc::Window {
                        id: *id,
                        app_id: Some(carded.app.clone()),
                        title: Some(carded.name.clone()),
                    }
                }
            };
            let title_x = size.pad + size.icon + size.pad / 2;
            let room = (tile.size.w * fit_zoom / zoom) as i32 - title_x - (size.h - size.inset);
            let text = info.title.or(info.app_id.clone()).unwrap_or_default();
            if room > size.font as i32 && !text.is_empty() {
                let title = paint.fit(&text, size.font, room);
                let label = paint.label(&title, size.font, pal().white, scale);
                let loc = row.loc + Point::from((title_x, (size.h - label.size.h) / 2));
                elements.extend(label.shell(renderer, loc, scale, alpha));
            }
            let icon = Rectangle::new(
                row.loc + Point::from((size.pad, (size.h - size.icon) / 2)),
                (size.icon, size.icon).into(),
            );
            let px = (size.icon as f64 * scale).round() as u32;
            match info
                .app_id
                .as_deref()
                .and_then(|id| icons.get(id, px).ready())
            {
                Some(i) => elements.extend(i.shell(renderer, icon, scale, alpha)),
                None => {
                    let color = crate::draw::app_tile_color(info.app_id.as_deref());
                    let tile = paint.rounded(icon.size, size.icon / 4, color, scale);
                    elements.extend(tile.shell(renderer, icon.loc, scale, alpha));
                }
            }
            elements.extend(crate::draw::rounded_band(
                paint,
                renderer,
                row,
                RADIUS_SMALL,
                role(Role::OverviewLabelOver),
                scale,
                alpha,
            ));
        }
        elements
    }
}

/// The overview's geometry on the display at hand, for the shell's decisions and fingers.
impl Subline {
    pub fn scene(&self) -> Option<Scene<'_>> {
        let here = self.here_at_hand()?;
        let desk = &self.displays.list[here.display].desk;
        let layout = self.grids.get(here.grid);
        Some(Scene::new(
            &here,
            self.layout_stamp(),
            layout,
            &self.settings,
            self.drag,
            &desk.shell,
            &desk.camera,
            &desk.motion,
            &desk.cells,
            &desk.comings,
            &desk.grid_cells,
            &desk.overview,
            &self.space,
            &self.dialogs,
        ))
    }

    /// The rows of grid buttons' facts, with display `here` as this one.
    pub fn grid_facts(&self, here: usize) -> GridFacts {
        GridFacts {
            here,
            names: self.displays.list.iter().map(|d| d.output.name()).collect(),
            owned: (0..self.displays.list.len())
                .map(|i| self.grids_of_display(i))
                .collect(),
            next: self.next_grid(),
            used: (0..self.grids.len())
                .filter(|&g| self.grids.get(g).windows().next().is_some())
                .collect(),
            shown: (0..self.grids.len())
                .filter(|&g| self.display_of_grid(g).is_some())
                .collect(),
        }
    }

    pub(crate) fn cell_rows(&self) -> Rc<Vec<CellRow>> {
        self.scene()
            .map_or_else(|| Rc::new(Vec::new()), |s| s.cell_rows())
    }

    pub(crate) fn grid_rows(&self) -> Rc<Vec<GridRow>> {
        let here = self.current_index();
        self.scene().map_or_else(
            || Rc::new(Vec::new()),
            |s| s.grid_rows(|| here.map(|h| self.grid_facts(h))),
        )
    }

    pub(crate) fn grid_chips(&self) -> Vec<Chip> {
        self.grid_rows()
            .iter()
            .flat_map(|(_, _, chips)| chips.iter().cloned())
            .collect()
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
        self.scene()
            .map_or(self.overview_zoom(), |s| s.overview_rest())
    }

    /// The whole view comes in on the grid's middle, or where it shows the current cell when it
    /// follows it.
    pub fn whole_pan_reset(&mut self) {
        let follows = self.settings.flag("overview.whole_follow");
        let pan = self
            .scene()
            .filter(|_| follows)
            .map_or_else(Point::default, |s| s.whole_follow_pan(Point::default()));
        self.desk_mut().overview.pan = (
            Scroller {
                slide: Slide::at(pan.x),
                ..Default::default()
            },
            Scroller {
                slide: Slide::at(pan.y),
                ..Default::default()
            },
        );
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
        let Some(scene) = self.scene() else {
            return 0.0;
        };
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
    pub(crate) fn overview_follow(
        &mut self,
        jump: Option<(f64, f64)>,
        rest: Rectangle<f64, Logical>,
    ) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let size = self.viewport().map_or_else(Size::default, |v| v.size);
        let overview = &mut self.desk_mut().overview;
        let landing = std::mem::take(&mut overview.landing);
        let fresh = jump.is_none() || std::mem::replace(&mut overview.follow_size, size) != size;
        if fresh {
            overview.follow = Default::default();
        }
        let desk = self.desk();
        if desk.shell.view != View::Overview
            || matches!(
                desk.motion,
                (Motion::Drag { .. }, _) | (_, Motion::Drag { .. })
            )
        {
            return;
        }
        let Some(scene) = self.scene() else { return };
        let follow = (!fresh).then(|| {
            let (x, y) = &desk.overview.follow;
            let kept = if landing {
                Point::default()
            } else {
                scene.follow_kept(jump.unwrap_or_default())
            };
            scene.follow_target(rest, Point::from((x.target, y.target)) + kept)
        });
        let (x, y) = &desk.overview.pan;
        let held = x.slide.is_held() || y.slide.is_held();
        let pan = (desk.shell.whole && !held && self.settings.flag("overview.whole_follow"))
            .then(|| scene.whole_follow_pan(Point::from((x.slide.target, y.slide.target))));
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

    /// The wheel over the whole grid pans it both ways, within its edges; over the overview it
    /// does nothing (a finger there moves between cells, which a wheel's small steps would not).
    pub fn overview_wheel(&mut self, _pos: Point<f64, Logical>, delta: Point<f64, Logical>) {
        if !self.desk().shell.whole {
            return;
        }
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        for (axis, d) in [(Axis::Horizontal, delta.x), (Axis::Vertical, delta.y)] {
            let range = self.whole_pan_range(axis);
            if d == 0.0 || range <= 0.0 {
                continue;
            }
            let pan = &mut self.whole_pan(axis).slide;
            let target = (pan.target - d).clamp(-range, range);
            pan.aim(target, now, omega);
        }
        self.request_redraw();
    }

    /// The fingers move the grid; past its edges it gives like the cell view's ends.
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
        pan.fit(-range, range, give)
            .fling(velocity, range > 0.0, Instant::now(), &config);
        self.request_redraw();
    }

    pub(crate) fn empty_cells(&self) -> Vec<(usize, Rectangle<f64, Logical>)> {
        self.scene().map(|s| s.empty_cells()).unwrap_or_default()
    }

    fn tile_close(
        &self,
        tile: Rectangle<f64, Logical>,
    ) -> Option<(Rectangle<f64, Logical>, Rectangle<f64, Logical>)> {
        self.scene()?.tile_close(tile)
    }

    fn row_close_progress(&self) -> Option<f64> {
        match &self.shell_touch {
            Some(ShellTouch {
                target: Target::RowClose { done: true, .. },
                ..
            }) => Some(1.0),
            Some(ShellTouch {
                target: Target::RowClose { .. },
                press: Some(press),
                ..
            }) => Some(press.fraction(self.frame)),
            _ => None,
        }
    }

    /// The overview's finger as display `i` draws it: only the display it is on.
    pub fn overview_held(&self, i: usize) -> Held {
        if self
            .shell_touch
            .as_ref()
            .is_none_or(|t| t.display.as_ref() != self.displays.list.get(i).map(|d| &d.output))
        {
            return Held::default();
        }
        let row = match &self.shell_touch {
            Some(ShellTouch {
                target: Target::RowClose { index, .. },
                ..
            }) => Some(*index),
            _ => None,
        };
        let grid = match &self.shell_touch {
            Some(ShellTouch {
                target: Target::GridDrag(grid),
                track,
                ..
            }) => Some((*grid, track.last)),
            _ => None,
        };
        Held {
            progress: self.row_close_progress(),
            row,
            grid,
        }
    }

    /// The overview of display `here`.
    pub fn overview_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let held = self.overview_held(here.display);
        let overview = self.displays.list[here.display].desk.shell.view == View::Overview;
        let facts = (overview || held.grid.is_some()).then(|| self.grid_facts(here.display));
        let pressed = self.grid_menu_pressed();
        let menu = self.grid_menu_shown(here.display, here.viewport, pressed, here.frame);
        let grow = self.settings.number("gesture.menu_grow");
        self.parts(here, |p| {
            let active = p.cx.layout.current_cell();
            let (focused, zoom) = {
                let scene = Scene::of(&p.cx, &*p.desk, p.drag, p.space, p.dialogs);
                (
                    scene
                        .empty_cells()
                        .into_iter()
                        .find(|(i, _)| *i == active)
                        .map(|(_, r)| r),
                    scene.camera.zoom(scene.frame),
                )
            };
            let mut elements = match focused {
                Some(rect) => p.desk.highlight.cell_elements(
                    renderer,
                    p.cx.settings,
                    p.cx.frame,
                    active,
                    rect,
                    zoom,
                    scale,
                ),
                None => Vec::new(),
            };
            let desk = &*p.desk;
            let scene = Scene::of(&p.cx, desk, p.drag, p.space, p.dialogs);
            elements.extend(Overview::render(
                &scene,
                &mut crate::surfaces::draw!(p, renderer, scale),
                &desk.motion,
                held,
                facts,
                desk.wallpaper.blurred.as_deref(),
            ));
            match &menu {
                Some((menu, t)) => {
                    let mut over = crate::draw::menu(p.paint, renderer, menu, *t, grow, scale);
                    over.extend(elements);
                    over
                }
                None => elements,
            }
        })
    }
}

pub(crate) fn middle(r: Rectangle<f64, Logical>) -> Point<f64, Logical> {
    r.loc + r.size.downscale(2.0).to_point()
}

/// How far to move `rect` to bring it within `area` less `margin` each way; where `centred` (the
/// same at the middle) lies always counts as in sight.
fn into_sight(
    rect: Rectangle<f64, Logical>,
    centred: Rectangle<f64, Logical>,
    area: Rectangle<f64, Logical>,
    margin: f64,
) -> Point<f64, Logical> {
    let axis = |at: f64, size: f64, centred: f64, lo: f64, room: f64| {
        let (lo, hi) = (
            (lo + margin).min(centred),
            (lo + room - margin).max(centred + size),
        );
        if at < lo {
            lo - at
        } else if at + size > hi {
            hi - at - size
        } else {
            0.0
        }
    };
    Point::from((
        axis(
            rect.loc.x,
            rect.size.w,
            centred.loc.x,
            area.loc.x,
            area.size.w,
        ),
        axis(
            rect.loc.y,
            rect.size.h,
            centred.loc.y,
            area.loc.y,
            area.size.h,
        ),
    ))
}

fn around(rect: Rectangle<f64, Logical>, side: f64) -> Rectangle<f64, Logical> {
    let size: Size<f64, Logical> = (rect.size.w.max(side), rect.size.h.max(side)).into();
    let center = rect.loc + rect.size.downscale(2.0).to_point();
    Rectangle::new(center - size.downscale(2.0).to_point(), size)
}

/// An estimate that holds still: wide for Hangul, narrower for Latin.
fn text_width(text: &str) -> i32 {
    (text
        .chars()
        .map(|c| if c.is_ascii() { 0.6 } else { 1.0 })
        .sum::<f64>()
        * FONT_BODY as f64)
        .ceil() as i32
}
