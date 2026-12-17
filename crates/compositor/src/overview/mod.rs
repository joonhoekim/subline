mod draw;
pub(crate) mod menu;
mod rows;
mod touch;

pub use rows::GridFacts;
pub(crate) use rows::{CellRow, Chip, GridRow};
pub use touch::ShellTouch;

use std::{rc::Rc, time::Instant};

use smithay::{
    desktop::Window,
    utils::{Logical, Point, Rectangle, Size},
};
use subline_gesture::Axis;
use subline_ipc::View;

use crate::scene::Scene;
use crate::theme::{ROW, SPACE_S};
use crate::{
    motion::{Motion, Scroller, Slide},
    state::Subline,
    surfaces::Memo,
    touch::along,
};

/// The least a button takes for a finger, whatever is drawn.
pub(crate) const TARGET_MM: f64 = 9.0;
pub(crate) const CLOSE_FONT: f32 = 18.0;
const ROW_CLOSE_D: i32 = 32;
pub(crate) const ROW_MARGIN: i32 = SPACE_S;
/// The close button's inset in a row, as high as wide: it sits in the row's round end.
const ROW_PAD: i32 = (ROW - ROW_CLOSE_D) / 2;
/// A display's name before its row of grid buttons.
const DISPLAY_W: i32 = 84;

#[derive(Debug, Default)]
pub struct Overview {
    /// How far the whole view is panned off the grid's middle, in screen pixels.
    pub(crate) pan: (Scroller, Scroller),
    /// How far the overview's view stays off the current cell, in screen pixels.
    pub(crate) follow: (Slide, Slide),
    /// The view's size when `follow` was kept.
    follow_size: Size<i32, Logical>,
    /// A hand brought the view to the current cell: it lands there, nothing to keep.
    pub(crate) landing: bool,
    /// A close button let go too soon: its row's fill going back.
    hint: Option<(usize, Instant, Slide)>,
    rows: Memo<(), Rc<Vec<CellRow>>>,
    grids: Memo<(), Rc<Vec<GridRow>>>,
    pub(crate) menu: crate::overview::menu::OverviewMenu,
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
            self.gestures.drag,
            &desk.shell,
            &desk.scene,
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
        self.desk_mut().scene.overview.pan = (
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
        let overview = &mut self.desk_mut().scene.overview;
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
        let follow = &mut self.desk_mut().scene.overview.follow;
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
        let overview = &mut self.desk_mut().scene.overview;
        let landing = std::mem::take(&mut overview.landing);
        let fresh = jump.is_none() || std::mem::replace(&mut overview.follow_size, size) != size;
        if fresh {
            overview.follow = Default::default();
        }
        let desk = self.desk();
        if desk.shell.view != View::Overview
            || matches!(
                desk.scene.motion,
                (Motion::Drag { .. }, _) | (_, Motion::Drag { .. })
            )
        {
            return;
        }
        let Some(scene) = self.scene() else { return };
        let follow = (!fresh).then(|| {
            let (x, y) = &desk.scene.overview.follow;
            let kept = if landing {
                Point::default()
            } else {
                scene.follow_kept(jump.unwrap_or_default())
            };
            scene.follow_target(rest, Point::from((x.target, y.target)) + kept)
        });
        let (x, y) = &desk.scene.overview.pan;
        let held = x.slide.is_held() || y.slide.is_held();
        let pan = (desk.shell.whole && !held && self.settings.flag("overview.whole_follow"))
            .then(|| scene.whole_follow_pan(Point::from((x.slide.target, y.slide.target))));
        let overview = &mut self.desk_mut().scene.overview;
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
        let follow = &mut self.desk_mut().scene.overview.follow;
        follow.0.aim(0.0, now, omega);
        follow.1.aim(0.0, now, omega);
    }

    fn whole_pan(&mut self, axis: Axis) -> &mut Scroller {
        match axis {
            Axis::Horizontal => &mut self.desk_mut().scene.overview.pan.0,
            Axis::Vertical => &mut self.desk_mut().scene.overview.pan.1,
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
}
