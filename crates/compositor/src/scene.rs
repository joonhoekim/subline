use std::time::Instant;

use smithay::{
    desktop::{Space, Window},
    utils::{Logical, Point, Rectangle},
};
use subline_gesture::Axis;
use subline_ipc::View;

use crate::geom::{around, middle};
use crate::overview::{CLOSE_FONT, Overview, ROW_MARGIN, TARGET_MM};
use crate::theme::FONT_LABEL;
use crate::{
    geom::inside,
    gesture::Drag,
    motion::{Camera, Motion},
    state::Insets,
    surfaces::{Cx, Here, Stamp},
    tile::{Tile, TileLayout},
};

const LABEL_H: i32 = 36;
const LABEL_ICON: i32 = 20;
const LABEL_PAD: i32 = 8;
const CLOSE_D: i32 = 24;
/// A tile's label row's measures at `overview.label_size`: all of it grows and shrinks together.
#[derive(Clone, Copy)]
pub(crate) struct LabelSize {
    pub(crate) h: i32,
    pub(crate) icon: i32,
    pub(crate) pad: i32,
    close: i32,
    pub(crate) inset: i32,
    pub(crate) font: f32,
    pub(crate) close_font: f32,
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

/// What a display's shell keeps that its Scene is made from, besides the view.
pub struct Scenery {
    pub camera: Camera,
    /// How far the view is off its rest, along the row and between rows; springs back to 0.
    pub motion: (Motion, Motion),
    /// Each window's cell as laid out in the space, what the overview spreads apart.
    pub cells: Vec<(Window, Rectangle<i32, Logical>)>,
    /// The tiles that have a card (`launch.rs`), by id, as laid out in the space.
    pub comings: Vec<crate::launch::Carded>,
    /// Every cell as laid out in the space, empty or not.
    pub grid_cells: Vec<Rectangle<i32, Logical>>,
    pub overview: Overview,
}

impl Default for Scenery {
    fn default() -> Self {
        Self {
            camera: Camera::new(subline_config::Settings::default().number("overview.zoom")),
            motion: Default::default(),
            cells: Vec::new(),
            comings: Vec::new(),
            grid_cells: Vec::new(),
            overview: Default::default(),
        }
    }
}

/// A grid too big to fit at this is panned instead.
const WHOLE_MIN_ZOOM: f64 = 0.1;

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
    pub layout: &'a TileLayout,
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

impl<'a> Scene<'a> {
    /// The scene of display `here` as laid out at `stamp`, from the parts of its shell.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        here: &Here,
        stamp: Stamp,
        layout: &'a TileLayout,
        settings: &'a subline_config::Settings,
        drag: Option<Drag>,
        shell: &crate::shell::Shell,
        scenery: &'a Scenery,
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
            camera: &scenery.camera,
            motion: &scenery.motion,
            cells: &scenery.cells,
            comings: &scenery.comings,
            grid_cells: &scenery.grid_cells,
            overview: &scenery.overview,
            space,
            dialogs,
        }
    }

    /// The scene of the display `cx` is made for, from its shell.
    pub fn of(
        cx: &Cx<'a>,
        shell: &crate::shell::Shell,
        scenery: &'a Scenery,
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
            shell,
            scenery,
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
    pub(crate) fn follow_shown(&self, t: f64, now: Instant) -> Point<f64, Logical> {
        let zoom = self.camera.view_zoom(now);
        let away =
            ((1.0 - zoom) / (1.0 - self.overview_rest()).max(1e-6)).clamp(0.0, 1.0) * (1.0 - t);
        let (x, y) = &self.overview.follow;
        Point::from((x.value(now), y.value(now))).upscale(away)
    }

    /// How far the camera has come from the overview to the stage past it, 0 to 1.
    pub(crate) fn whole_t(&self, now: Instant) -> f64 {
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
    pub(crate) fn reveals(&self) -> bool {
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

    pub(crate) fn label_size(&self) -> LabelSize {
        LabelSize::at(self.settings.number("overview.label_size"))
    }

    /// A tile's label row: over its top, or its bottom. None where there are no labels or the
    /// tile is too small to bear one.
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
