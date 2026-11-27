//! The focused window marked when more than one window is on screen: a thin line just inside
//! its tile, and the other windows dimmed. Both follow focus with springs. In the overview the
//! focus is always marked, an empty cell's too.

use std::time::Instant;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::{
                Id, Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                solid::SolidColorRenderElement,
            },
            utils::CommitCounter,
        },
    },
    desktop::{Space, Window},
    utils::{Logical, Physical, Rectangle, Size, Transform},
};
use subline_ipc::View;

use crate::{
    motion::{Motion, SETTLED, SETTLED_PX, Slide},
    render::ShellElement,
    state::Subline,
    tile::{Tile, TileLayout},
};

/// A solid piece whose colour (alpha included) counts as a change for damage tracking.
struct Piece {
    id: Id,
    commit: CommitCounter,
    color: [f32; 4],
}

impl Default for Piece {
    fn default() -> Self {
        Self {
            id: Id::new(),
            commit: CommitCounter::default(),
            color: [0.0; 4],
        }
    }
}

impl Piece {
    fn element(
        &mut self,
        geometry: Rectangle<i32, Physical>,
        color: [f32; 4],
    ) -> SolidColorRenderElement {
        if color != self.color {
            self.color = color;
            self.commit.increment();
        }
        SolidColorRenderElement::new(
            self.id.clone(),
            geometry,
            self.commit,
            color,
            Kind::Unspecified,
        )
    }
}

/// What the line is around: a tile, or in the overview an empty cell.
#[derive(Debug, Clone, PartialEq)]
enum Mark {
    Tile(Tile),
    Cell(usize),
}

/// Where a mark is laid out in the space: its window's place, the place kept for one, or the cell's.
fn laid(
    space: &Space<Window>,
    comings: &[crate::launch::Carded],
    cells: &[Rectangle<i32, Logical>],
    mark: &Mark,
) -> Option<Rectangle<f64, Logical>> {
    match mark {
        Mark::Tile(Tile::Window(window)) => {
            crate::state::tile_geometry(space, window).map(|g| g.to_f64())
        }
        Mark::Tile(Tile::Coming(id)) => comings
            .iter()
            .find(|c| c.id == *id)
            .map(|c| c.rect.to_f64()),
        Mark::Cell(i) => cells.get(*i).map(|c| c.to_f64()),
    }
}

#[derive(Default)]
pub struct Highlight {
    /// How much of the highlight is drawn, 0 to 1.
    shown: Slide,
    /// What the line is around.
    focus: Option<Mark>,
    /// The line's offset from its window's rect while it moves over: x, y, w, h (logical px of the layout).
    rect: [Motion; 4],
    /// Where the focused window was at the last layout, for the line to leave from once it is gone.
    at: Option<Rectangle<f64, Logical>>,
    edges: [Piece; 4],
    /// How dimmed each tile is, by id, 0 to 1 (times the strength).
    dims: Vec<(u64, Slide, Piece)>,
    /// How many windows the last layout showed at rest.
    visible: usize,
    /// Corner pieces for (colour, physical side, physical width): top-left, top-right, bottom-left, bottom-right.
    corners: Option<(([u8; 3], i32, i32), [MemoryRenderBuffer; 4])>,
}

impl Highlight {
    /// Called with each layout: `visible` is how many windows the view shows once at rest;
    /// `away`, the keyboard is on another display.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        visible: usize,
        away: bool,
        view: View,
        layout: &TileLayout,
        space: &Space<Window>,
        comings: &[crate::launch::Carded],
        cells: &[Rectangle<i32, Logical>],
        settings: &subline_config::Settings,
        omega: f64,
    ) {
        let now = Instant::now();
        self.visible = visible;
        let many = view == View::Overview || visible >= 2;
        let wanted = settings.flag("focus.highlight")
            && (settings.flag("focus.border") || settings.flag("focus.dim"));
        let shown = match (wanted && many, away) {
            (false, _) => 0.0,
            (true, false) => 1.0,
            (true, true) => settings.number("focus.away"),
        };
        let focus = match layout.active_tile() {
            Some(tile) => Some(Mark::Tile(tile.clone())),
            None => (view == View::Overview).then(|| Mark::Cell(layout.current_cell())),
        };
        let tiles: Vec<u64> = layout.tiles().map(Tile::id).collect();
        if self.shown.target != shown {
            self.shown.aim(shown, now, omega);
        }

        if focus != self.focus {
            let geometry =
                |m: &Option<Mark>| m.as_ref().and_then(|m| laid(space, comings, cells, m));
            match (geometry(&self.focus).or(self.at), geometry(&focus)) {
                (Some(old), Some(new)) => {
                    let delta = [
                        old.loc.x - new.loc.x,
                        old.loc.y - new.loc.y,
                        old.size.w - new.size.w,
                        old.size.h - new.size.h,
                    ];
                    for (m, d) in self.rect.iter_mut().zip(delta) {
                        m.shift(d, now, omega);
                    }
                }
                _ => self.rect = Default::default(),
            }
            self.focus = focus.clone();
        }
        self.at = focus.as_ref().and_then(|m| laid(space, comings, cells, m));

        let focused = match &focus {
            Some(Mark::Tile(tile)) => Some(tile.id()),
            _ => None,
        };
        self.dims.retain(|(w, ..)| tiles.contains(w));
        for window in tiles {
            let target = if Some(window) == focused { 0.0 } else { 1.0 };
            match self.dims.iter_mut().find(|(w, ..)| *w == window) {
                Some((_, slide, _)) if slide.target != target => slide.aim(target, now, omega),
                Some(_) => {}
                None => self
                    .dims
                    .push((window, Slide::at(target), Piece::default())),
            }
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.shown.settled(now, SETTLED);
        for m in &mut self.rect {
            m.tick(now, SETTLED_PX);
        }
        for (_, slide, _) in &mut self.dims {
            slide.settled(now, SETTLED);
        }
    }

    pub fn animating(&self) -> bool {
        self.shown.motion.is_moving()
            || self.rect.iter().any(Motion::is_moving)
            || self.dims.iter().any(|(_, s, _)| s.motion.is_moving())
    }

    /// What goes over tile `window`, whose content the camera shows at `rect`: the line if it has
    /// focus (to go over every window, as it slides over others), and its dimming. `alpha` is
    /// the window's own fade.
    #[allow(clippy::too_many_arguments)]
    pub fn elements<R>(
        &mut self,
        renderer: &mut R,
        settings: &subline_config::Settings,
        now: Instant,
        window: u64,
        rect: Rectangle<f64, Logical>,
        zoom: f64,
        alpha: f32,
        scale: f64,
    ) -> (Vec<ShellElement<R>>, Option<ShellElement<R>>)
    where
        R: crate::bake::Bake,
    {
        let shown = self.shown.value(now).clamp(0.0, 1.0) as f32 * alpha;
        if shown < 0.002 {
            return (Vec::new(), None);
        }
        let (mut line, mut dim) = (Vec::new(), None);
        if matches!(&self.focus, Some(Mark::Tile(t)) if t.id() == window) {
            line = self.line(renderer, settings, now, rect, zoom, shown, scale);
        }
        if settings.flag("focus.dim") {
            // Dimming is for working beside other windows; the overview shows every window alike.
            let overview = settings.number("overview.zoom");
            let near = ((zoom - overview) / (1.0 - overview).max(0.01)).clamp(0.0, 1.0);
            let strength = settings.number("focus.dim_strength");
            if let Some((_, slide, piece)) = self.dims.iter_mut().find(|(w, ..)| *w == window) {
                let a = (slide.value(now).clamp(0.0, 1.0) * strength * near) as f32 * shown;
                if a > 0.002 {
                    let geometry = rect.to_physical_precise_round(scale);
                    dim = Some(ShellElement::Solid(
                        piece.element(geometry, [0.0, 0.0, 0.0, a]),
                    ));
                }
            }
        }
        (line, dim)
    }

    /// The line around empty cell `cell`, drawn at `rect`, if the focus is there.
    #[allow(clippy::too_many_arguments)]
    pub fn cell_elements<R>(
        &mut self,
        renderer: &mut R,
        settings: &subline_config::Settings,
        now: Instant,
        cell: usize,
        rect: Rectangle<f64, Logical>,
        zoom: f64,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let shown = self.shown.value(now).clamp(0.0, 1.0) as f32;
        if shown < 0.002 || self.focus != Some(Mark::Cell(cell)) {
            return Vec::new();
        }
        self.line(renderer, settings, now, rect, zoom, shown, scale)
    }

    /// The line around `rect`, offset by where it is still sliding from.
    #[allow(clippy::too_many_arguments)]
    fn line<R>(
        &mut self,
        renderer: &mut R,
        settings: &subline_config::Settings,
        now: Instant,
        rect: Rectangle<f64, Logical>,
        zoom: f64,
        shown: f32,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        if !settings.flag("focus.border") {
            return Vec::new();
        }
        let [x, y, w, h] = self.rect.map(|m| m.value(now) * zoom);
        let at = Rectangle::new(
            rect.loc + smithay::utils::Point::from((x, y)),
            ((rect.size.w + w).max(0.0), (rect.size.h + h).max(0.0)).into(),
        );
        let (width, radius) = (
            settings.number("focus.border_width"),
            settings.number("focus.border_radius"),
        );
        self.border_elements(
            renderer,
            settings.focus_border_color(),
            at,
            (width, radius),
            shown,
            scale,
        )
    }

    /// `line`: its width and the curve of its inner corners, logical px.
    fn border_elements<R>(
        &mut self,
        renderer: &mut R,
        color: [u8; 3],
        rect: Rectangle<f64, Logical>,
        (border, inner): (f64, f64),
        alpha: f32,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let r = rect.to_physical_precise_round::<_, i32>(scale);
        let (x0, y0, x1, y1) = (r.loc.x, r.loc.y, r.loc.x + r.size.w, r.loc.y + r.size.h);
        let width = ((border * scale).round() as i32).max(1);
        let side = (((border + inner) * scale).round() as i32)
            .min(r.size.w / 2)
            .min(r.size.h / 2);
        if side < width {
            return Vec::new();
        }
        let key = (color, side, width);
        if self.corners.as_ref().is_none_or(|(k, _)| *k != key) {
            self.corners = Some((key, corners(color, side, width)));
        }
        let rgba = color.map(|c| c as f32 / 255.0);
        let solid = [rgba[0] * alpha, rgba[1] * alpha, rgba[2] * alpha, alpha];
        let mut elements = Vec::new();
        let edges = [
            Rectangle::new((x0 + side, y0).into(), (x1 - x0 - 2 * side, width).into()),
            Rectangle::new(
                (x0 + side, y1 - width).into(),
                (x1 - x0 - 2 * side, width).into(),
            ),
            Rectangle::new((x0, y0 + side).into(), (width, y1 - y0 - 2 * side).into()),
            Rectangle::new(
                (x1 - width, y0 + side).into(),
                (width, y1 - y0 - 2 * side).into(),
            ),
        ];
        for (piece, edge) in self.edges.iter_mut().zip(edges) {
            if edge.size.w > 0 && edge.size.h > 0 {
                elements.push(ShellElement::Solid(piece.element(edge, solid)));
            }
        }
        let size: Size<i32, Logical> = Size::from((
            (side as f64 / scale).round() as i32,
            (side as f64 / scale).round() as i32,
        ));
        let src = Rectangle::from_size((side as f64, side as f64).into());
        let at = [
            (x0, y0),
            (x1 - side, y0),
            (x0, y1 - side),
            (x1 - side, y1 - side),
        ];
        for (buffer, (x, y)) in self.corners.as_ref().unwrap().1.iter().zip(at) {
            let loc = smithay::utils::Point::<f64, Physical>::from((x as f64, y as f64));
            if let Ok(e) = MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                loc,
                buffer,
                Some(alpha),
                Some(src),
                Some(size),
                Kind::Unspecified,
            ) {
                elements.push(ShellElement::Memory(e));
            }
        }
        elements
    }
}

impl Subline {
    /// The display at hand's line follows a new layout; faint or gone while the keyboard is on
    /// another display.
    pub fn highlight_update(&mut self, visible: usize) {
        let omega = self.recognizer.config.spring_omega;
        let away = self
            .displays
            .keyboard
            .as_ref()
            .is_some_and(|k| self.current_output() != Some(k));
        let view = self.desk().shell.view;
        let grid = self.grid_at_hand();
        let Subline {
            displays,
            grids,
            space,
            settings,
            ..
        } = self;
        let desk = displays.desk_mut();
        desk.highlight.update(
            visible,
            away,
            view,
            grids.get(grid),
            space,
            &desk.scene.comings,
            &desk.scene.grid_cells,
            settings,
            omega,
        );
    }

    /// The view changed without a new layout: the overview marks the focus however many windows.
    pub fn highlight_view_changed(&mut self) {
        let visible = self.desk().highlight.visible;
        self.highlight_update(visible);
    }
}

/// The four corners of the line, `side` physical px square, `width` thick, the inside curved.
fn corners(color: [u8; 3], side: i32, width: i32) -> [MemoryRenderBuffer; 4] {
    let n = side as usize;
    let radius = (side - width) as f64;
    let mut top_left = vec![0.0f64; n * n];
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (
                side as f64 - (x as f64 + 0.5),
                side as f64 - (y as f64 + 0.5),
            );
            top_left[y * n + x] = (dx.hypot(dy) - radius + 0.5).clamp(0.0, 1.0);
        }
    }
    let make = |flip_x: bool, flip_y: bool| {
        let mut pixels = vec![0u8; n * n * 4];
        for y in 0..n {
            for x in 0..n {
                let (sx, sy) = (
                    if flip_x { n - 1 - x } else { x },
                    if flip_y { n - 1 - y } else { y },
                );
                let coverage = top_left[sy * n + sx];
                let [r, g, b] = color.map(|c| (c as f64 * coverage).round() as u8);
                let i = (y * n + x) * 4;
                pixels[i..i + 4].copy_from_slice(&[b, g, r, (255.0 * coverage).round() as u8]);
            }
        }
        MemoryRenderBuffer::from_slice(
            &pixels,
            Fourcc::Argb8888,
            (side, side),
            1,
            Transform::Normal,
            None,
        )
    };
    [
        make(false, false),
        make(true, false),
        make(false, true),
        make(true, true),
    ]
}
