use std::time::{Duration, Instant};

use smithay::{
    desktop::Window,
    output::Output,
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::{Axis, TouchEvent, VelocityTracker};
use subline_ipc::View;

use super::Held;
use super::menu::MenuOf;
use crate::theme::LONG_PRESS;
use crate::{
    motion::{Motion, Slide},
    state::Subline,
    tile::Tile,
    touch::{LongPress, TouchTrack, along, other},
};

const HINT_TIME: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone)]
pub struct ShellTouch {
    track: TouchTrack,
    base: f64,
    /// A grid pans both ways: the other axis' start and speed.
    cross: Option<(f64, VelocityTracker)>,
    target: Target,
    /// Held on a tile it opens its menu, on a cell row's close button it closes its windows.
    press: Option<LongPress>,
    /// The display it went down on.
    display: Option<Output>,
}

#[derive(Debug, Clone)]
enum Target {
    Empty,
    Tile(Tile),
    /// A tile held still: its menu is open, and moving on lifts it.
    TileHeld(Tile),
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
    /// On the open menu: a choice, or away from it.
    OverviewMenu(Option<crate::overview::menu::MenuChoice>),
}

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
        let target = match self.overview_menu_hit(pos) {
            Some(hit) => Target::OverviewMenu(hit),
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
        let threshold = self.mm(self.recognizer.config.move_threshold_mm);
        if let Target::TileHeld(tile) = &touch.target {
            if !touch.track.past(threshold) {
                return true;
            }
            let tile = tile.clone();
            self.overview_menu_close();
            self.tiles_lift(touch.track.slot, tile, touch.track.start, pos);
            return false;
        }
        if let Target::OverviewMenu(_) = touch.target {
            // Its row under the finger now, as a button follows a finger that slides off it.
            touch.target = Target::OverviewMenu(self.overview_menu_hit(pos).flatten());
            self.request_redraw();
            return true;
        }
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
            Target::TileClose(tile) => {
                self.close_tile(&tile);
                return;
            }
            Target::TileHeld(_) => return,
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
                    self.desk_mut().scene.overview.hint = Some((index, now + HINT_TIME, fill));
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
            Target::OverviewMenu(Some(choice)) => {
                self.overview_menu_choose(choice);
                return;
            }
            Target::OverviewMenu(None) => {
                self.overview_menu_close();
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
        self.overview_menu_open(MenuOf::Grid(grid), chip.rect);
    }

    /// The menu's choice under the finger, to draw pressed.
    pub(crate) fn overview_menu_pressed(&self) -> Option<crate::overview::menu::MenuChoice> {
        match &self.shell_touch {
            Some(ShellTouch {
                target: Target::OverviewMenu(choice),
                ..
            }) => choice.clone(),
            _ => None,
        }
    }

    /// A tile held still opens its menu where the finger is; the finger stays the tile's, to
    /// lift it once it moves on.
    fn overview_tile_held(&mut self, press: LongPress) {
        if self.desk().shell.view != View::Overview {
            return;
        }
        let Some(ShellTouch {
            target: target @ Target::Tile(_),
            track: TouchTrack {
                axis: None, last, ..
            },
            press: since,
            ..
        }) = &mut self.shell_touch
        else {
            return;
        };
        if *since != Some(press) {
            return;
        }
        let Target::Tile(tile) = target.clone() else {
            return;
        };
        *target = Target::TileHeld(tile.clone());
        let at = last.to_i32_round();
        self.overview_menu_open(MenuOf::Tile(tile), Rectangle::new(at, (0, 0).into()));
    }

    /// A window's close asked for, or the place kept for one let go.
    pub(crate) fn close_tile(&mut self, tile: &Tile) {
        match tile {
            Tile::Window(window) => window.toplevel().unwrap().send_close(),
            Tile::Coming(id) => self.coming_remove(*id, subline_ipc::LaunchOutcome::Closed),
        }
    }

    /// A right click in the overview: the menu of a grid's button or a tile under it, or away
    /// from them the menu closes.
    pub fn overview_secondary(&mut self, pos: Point<f64, Logical>) -> bool {
        if self.modal().is_some() || self.desk().shell.view != View::Overview {
            return false;
        }
        let at = pos.to_i32_round();
        match self.overview_target(pos) {
            Target::Grid(grid) => {
                let Some(chip) = self
                    .grid_chips()
                    .into_iter()
                    .find(|c| !c.new && c.grid == grid)
                else {
                    return false;
                };
                self.overview_menu_open(MenuOf::Grid(grid), chip.rect);
                true
            }
            Target::Tile(tile) | Target::TileClose(tile) => {
                self.overview_menu_open(MenuOf::Tile(tile), Rectangle::new(at, (0, 0).into()));
                true
            }
            Target::Empty
            | Target::TileHeld(_)
            | Target::TileUnfull(_)
            | Target::Row(_)
            | Target::Cell(_)
            | Target::NewGrid
            | Target::GridDrag(_)
            | Target::Settings
            | Target::RowClose { .. }
            | Target::OverviewMenu(_) => self.overview_menu_close(),
        }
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
        for tile in &tiles {
            self.close_tile(tile);
        }
        self.desk_mut().scene.overview.hint = None;
        self.cue(crate::feedback::Cue::Done);
        self.request_redraw();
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
}
