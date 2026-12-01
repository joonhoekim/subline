//! The focused window marked when more than one window is on screen: a thin line just inside
//! its tile, or around it where the gaps leave room, with a glow if asked; the other windows
//! dimmed, with a line of their own if asked. They follow focus with springs. In the overview
//! the focus is always marked, an empty cell's too.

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

/// Pieces kept for what they were made for: the last few, since the tiles of one frame may ask
/// for different ones (a window fading in has its line drawn thinner).
struct Kept<K, const N: usize>(Vec<(K, [MemoryRenderBuffer; N])>);

impl<K, const N: usize> Default for Kept<K, N> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: PartialEq, const N: usize> Kept<K, N> {
    const MOST: usize = 4;

    fn pieces(
        &mut self,
        key: K,
        make: impl FnOnce() -> [MemoryRenderBuffer; N],
    ) -> &[MemoryRenderBuffer; N] {
        let at = match self.0.iter().position(|(k, _)| *k == key) {
            Some(at) => at,
            None => {
                if self.0.len() == Self::MOST {
                    self.0.remove(0);
                }
                self.0.push((key, make()));
                self.0.len() - 1
            }
        };
        &self.0[at].1
    }
}

/// The corner pieces of a line.
type Corners = Kept<CornerKey, 4>;

/// What a line's corner pieces depend on, physical px.
#[derive(Clone, Copy, PartialEq)]
struct CornerKey {
    color: [u8; 3],
    side: i32,
    shape: CornerShape,
}

#[derive(Clone, Copy, PartialEq)]
enum CornerShape {
    /// The line inside a tile: its outer corner square as the tile's, the inner one curved,
    /// the line this wide.
    Inside { width: i32 },
    /// The line around a tile: its inner corner square as the window's, the outer one curved
    /// by this radius.
    Outside { radius: i32 },
}

/// A line to draw: logical px, the width and the curve before the camera's zoom.
#[derive(Clone, Copy)]
struct Line {
    color: [u8; 3],
    width: f64,
    radius: f64,
    outside: bool,
}

/// A tile that may be without the focus: how far it is (0 to 1), its dimming and its own line.
struct Beside {
    id: u64,
    off: Slide,
    dim: Piece,
    edges: [Piece; 4],
}

/// The glow's pieces: four corners, then the strips above, below, left and right.
type Glow = Kept<GlowKey, 8>;

#[derive(Clone, Copy, PartialEq)]
struct GlowKey {
    color: [u8; 3],
    /// How far it reaches from the tile's edge, physical px.
    depth: i32,
    /// How much of that lies under a line around the tile: it fades from the line's outer edge.
    under: i32,
}

/// How what is drawn now is drawn: the camera's zoom, how much of it shows, the output's scale.
#[derive(Clone, Copy)]
struct Drawn {
    zoom: f64,
    alpha: f32,
    scale: f64,
}

/// How much of the line's colour the glow has where it meets the line.
const GLOW: f64 = 0.45;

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
    /// The tiles of the last layout, each as far from the focus as it is.
    beside: Vec<Beside>,
    /// How many windows the last layout showed at rest.
    visible: usize,
    /// Top-left, top-right, bottom-left, bottom-right, of the focus line and of the others'.
    corners: Corners,
    unfocused_corners: Corners,
    glow: Glow,
    /// The lines go around the tiles, in the gaps: asked for, and every gap wide enough.
    outside: bool,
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
        let gaps = layout.gaps();
        self.outside = settings.chosen::<subline_config::BorderSide>("focus.border_side")
            == subline_config::BorderSide::Outside
            && (gaps.tile / 2).min(gaps.edge) as f64 >= settings.number("focus.border_width");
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
        self.beside.retain(|b| tiles.contains(&b.id));
        for id in tiles {
            let target = if Some(id) == focused { 0.0 } else { 1.0 };
            match self.beside.iter_mut().find(|b| b.id == id) {
                Some(b) if b.off.target != target => b.off.aim(target, now, omega),
                Some(_) => {}
                None => self.beside.push(Beside {
                    id,
                    off: Slide::at(target),
                    dim: Piece::default(),
                    edges: Default::default(),
                }),
            }
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.shown.settled(now, SETTLED);
        for m in &mut self.rect {
            m.tick(now, SETTLED_PX);
        }
        for b in &mut self.beside {
            b.off.settled(now, SETTLED);
        }
    }

    pub fn animating(&self) -> bool {
        self.shown.motion.is_moving()
            || self.rect.iter().any(Motion::is_moving)
            || self.beside.iter().any(|b| b.off.motion.is_moving())
    }

    /// What goes over tile `window`, whose content the camera shows at `rect`: the line if it has
    /// the focus, with its glow (to go over every window, as it slides over others); and what
    /// is the tile's own, at its depth: its dimming and the line of a tile without the focus.
    /// `alpha` is the window's own fade.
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
    ) -> (Vec<ShellElement<R>>, Vec<ShellElement<R>>)
    where
        R: crate::bake::Bake,
    {
        let shown = self.shown.value(now).clamp(0.0, 1.0) as f32 * alpha;
        if shown < 0.002 {
            return (Vec::new(), Vec::new());
        }
        let (mut line, mut own) = (Vec::new(), Vec::new());
        if matches!(&self.focus, Some(Mark::Tile(t)) if t.id() == window) {
            line = self.line(
                renderer,
                settings,
                now,
                rect,
                zoom,
                shown,
                scale,
                self.outside,
            );
        }
        let outside = self.outside;
        let Some(beside) = self.beside.iter_mut().find(|b| b.id == window) else {
            return (line, own);
        };
        let off = beside.off.value(now).clamp(0.0, 1.0);
        if settings.flag("focus.border") && settings.flag("focus.unfocused") {
            let alpha = off as f32 * shown;
            if alpha > 0.002 {
                own.extend(ring(
                    renderer,
                    &mut beside.edges,
                    &mut self.unfocused_corners,
                    Line {
                        color: settings.color("focus.unfocused_color"),
                        width: settings.number("focus.border_width"),
                        radius: settings.number("focus.border_radius"),
                        outside,
                    },
                    rect,
                    Drawn { zoom, alpha, scale },
                ));
            }
        }
        if settings.flag("focus.dim") {
            // Dimming is for working beside other windows; the overview shows every window alike.
            let overview = settings.number("overview.zoom");
            let near = ((zoom - overview) / (1.0 - overview).max(0.01)).clamp(0.0, 1.0);
            let strength = settings.number("focus.dim_strength");
            let a = (off * strength * near) as f32 * shown;
            if a > 0.002 {
                let geometry = rect.to_physical_precise_round(scale);
                own.push(ShellElement::Solid(
                    beside.dim.element(geometry, [0.0, 0.0, 0.0, a]),
                ));
            }
        }
        (line, own)
    }

    /// The line around empty cell `cell`, drawn at `rect`, if the focus is there: inside it, a
    /// cell having no gap of its own around it.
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
        self.line(renderer, settings, now, rect, zoom, shown, scale, false)
    }

    /// The focus line around `rect`, offset by where it is still sliding from, and its glow
    /// under it.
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
        outside: bool,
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
        let line = Line {
            color: settings.focus_border_color(),
            width: settings.number("focus.border_width"),
            radius: settings.number("focus.border_radius"),
            outside,
        };
        let drawn = Drawn {
            zoom,
            alpha: shown,
            scale,
        };
        let mut elements = ring(
            renderer,
            &mut self.edges,
            &mut self.corners,
            line,
            at,
            drawn,
        );
        if settings.flag("focus.glow") && !elements.is_empty() {
            elements.extend(glow(
                renderer,
                &mut self.glow,
                line,
                settings.number("focus.glow_size"),
                at,
                drawn,
            ));
        }
        elements
    }
}

/// A line's width as drawn, physical px. One that goes around its tile thins as the camera draws
/// back, the gap it lies in narrowing with it, by whole logical px: its pieces are placed by
/// logical sizes, and only those come out the physical size they were made.
fn drawn_width(line: Line, zoom: f64, scale: f64) -> i32 {
    match line.outside {
        false => ((line.width * scale).round() as i32).max(1),
        true => (around(line, zoom) * scale).round() as i32,
    }
}

/// The width of a line that goes around its tile, in whole logical px.
fn around(line: Line, zoom: f64) -> f64 {
    (line.width * zoom.min(1.0)).round().max(1.0)
}

/// The rectangle a line's outer edge follows: the tile's, or that grown by the line.
fn outer(line: Line, rect: Rectangle<f64, Logical>, drawn: Drawn) -> Rectangle<i32, Physical> {
    let r = rect.to_physical_precise_round::<_, i32>(drawn.scale);
    match line.outside {
        false => r,
        true => {
            let width = drawn_width(line, drawn.zoom, drawn.scale);
            Rectangle::new(
                (r.loc.x - width, r.loc.y - width).into(),
                (r.size.w + 2 * width, r.size.h + 2 * width).into(),
            )
        }
    }
}

/// `line` at tile `rect`: four edges and four corner pieces.
fn ring<R>(
    renderer: &mut R,
    edges: &mut [Piece; 4],
    kept: &mut Corners,
    line: Line,
    rect: Rectangle<f64, Logical>,
    drawn: Drawn,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Drawn { zoom, alpha, scale } = drawn;
    let r = outer(line, rect, drawn);
    let (x0, y0, x1, y1) = (r.loc.x, r.loc.y, r.loc.x + r.size.w, r.loc.y + r.size.h);
    let width = drawn_width(line, zoom, scale);
    let (side, shape) = match line.outside {
        false => (
            ((line.width + line.radius) * scale).round() as i32,
            CornerShape::Inside { width },
        ),
        true => (
            width,
            CornerShape::Outside {
                radius: ((line.radius * zoom.min(1.0) * scale).round() as i32).min(width),
            },
        ),
    };
    let side = side.min(r.size.w / 2).min(r.size.h / 2);
    if side < width {
        return Vec::new();
    }
    let key = CornerKey {
        color: line.color,
        side,
        shape,
    };
    let rgba = line.color.map(|c| c as f32 / 255.0);
    let solid = [rgba[0] * alpha, rgba[1] * alpha, rgba[2] * alpha, alpha];
    let mut elements = Vec::new();
    let sides = [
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
    for (piece, edge) in edges.iter_mut().zip(sides) {
        if edge.size.w > 0 && edge.size.h > 0 {
            elements.push(ShellElement::Solid(piece.element(edge, solid)));
        }
    }
    let at = [
        (x0, y0),
        (x1 - side, y0),
        (x0, y1 - side),
        (x1 - side, y1 - side),
    ];
    let whole = (side, side);
    for (buffer, at) in kept.pieces(key, || corners(key)).iter().zip(at) {
        elements.extend(picture(
            renderer,
            buffer,
            Placed {
                of: whole,
                at,
                size: whole,
            },
            drawn,
        ));
    }
    elements
}

/// Where a piece goes: `of` px itself, drawn at `at` stretched to `size`, physical px.
#[derive(Clone, Copy)]
struct Placed {
    of: (i32, i32),
    at: (i32, i32),
    size: (i32, i32),
}

/// A piece on the screen. Its own size is told as the source: left to itself Smithay takes
/// the size it is drawn at, and a strip drawn longer than it is would be sampled past its end.
fn picture<R>(
    renderer: &mut R,
    buffer: &MemoryRenderBuffer,
    placed: Placed,
    drawn: Drawn,
) -> Option<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Placed { of, at, size } = placed;
    let loc = smithay::utils::Point::<f64, Physical>::from((at.0 as f64, at.1 as f64));
    let size: Size<i32, Logical> = Size::from((
        ((size.0 as f64 / drawn.scale).round() as i32).max(1),
        ((size.1 as f64 / drawn.scale).round() as i32).max(1),
    ));
    MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        loc,
        buffer,
        Some(drawn.alpha),
        Some(Rectangle::from_size((of.0 as f64, of.1 as f64).into())),
        Some(size),
        Kind::Unspecified,
    )
    .ok()
    .map(ShellElement::Memory)
}

/// The glow around `line` at tile `rect`: its colour fading out over `size` logical px.
fn glow<R>(
    renderer: &mut R,
    kept: &mut Glow,
    line: Line,
    size: f64,
    rect: Rectangle<f64, Logical>,
    drawn: Drawn,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let Drawn { zoom, scale, .. } = drawn;
    // From the tile's own edge, under a line that goes around it: where that line's outer
    // corner is rounded off, the glow shows and not the background.
    let r = rect.to_physical_precise_round::<_, i32>(scale);
    let (reach, under) = (
        (size * zoom.min(1.0)).round().max(1.0),
        match line.outside {
            true => around(line, zoom),
            false => 0.0,
        },
    );
    // One whole number of logical px, which comes out the physical size it is made.
    let n = ((reach + under) * scale).round() as i32;
    let key = GlowKey {
        color: line.color,
        depth: n,
        under: (under * scale).round() as i32,
    };
    let (x0, y0, x1, y1) = (r.loc.x, r.loc.y, r.loc.x + r.size.w, r.loc.y + r.size.h);
    let (w, h) = (r.size.w, r.size.h);
    let placed = |of, at, size| Placed { of, at, size };
    let places = [
        placed((n, n), (x0 - n, y0 - n), (n, n)),
        placed((n, n), (x1, y0 - n), (n, n)),
        placed((n, n), (x0 - n, y1), (n, n)),
        placed((n, n), (x1, y1), (n, n)),
        placed((1, n), (x0, y0 - n), (w, n)),
        placed((1, n), (x0, y1), (w, n)),
        placed((n, 1), (x0 - n, y0), (n, h)),
        placed((n, 1), (x1, y0), (n, h)),
    ];
    kept.pieces(key, || glow_pieces(key))
        .iter()
        .zip(places)
        .filter(|(_, p)| p.size.0 > 0 && p.size.1 > 0)
        .filter_map(|(buffer, placed)| picture(renderer, buffer, placed, drawn))
        .collect()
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

/// A buffer of `w` by `h` px of `color`, each pixel as much there as `coverage` says (0 to 1).
fn painted(
    color: [u8; 3],
    (w, h): (i32, i32),
    coverage: impl Fn(i32, i32) -> f64,
) -> MemoryRenderBuffer {
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let c = coverage(x, y).clamp(0.0, 1.0);
            let [r, g, b] = color.map(|v| (v as f64 * c).round() as u8);
            let i = ((y * w + x) * 4) as usize;
            pixels[i..i + 4].copy_from_slice(&[b, g, r, (255.0 * c).round() as u8]);
        }
    }
    MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    )
}

/// The four corners of a line, each `key.side` physical px square: top-left, top-right,
/// bottom-left, bottom-right.
fn corners(key: CornerKey) -> [MemoryRenderBuffer; 4] {
    let n = key.side;
    // The top-left piece; the others are it turned over.
    let top_left = |x: i32, y: i32| -> f64 {
        let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
        match key.shape {
            CornerShape::Inside { width } => {
                let radius = (n - width) as f64;
                (n as f64 - px).hypot(n as f64 - py) - radius + 0.5
            }
            CornerShape::Outside { radius } => {
                let radius = radius as f64;
                if px < radius && py < radius {
                    radius - (radius - px).hypot(radius - py) + 0.5
                } else {
                    1.0
                }
            }
        }
    };
    let make = |flip_x: bool, flip_y: bool| {
        painted(key.color, (n, n), |x, y| {
            top_left(
                if flip_x { n - 1 - x } else { x },
                if flip_y { n - 1 - y } else { y },
            )
        })
    };
    [
        make(false, false),
        make(true, false),
        make(false, true),
        make(true, true),
    ]
}

/// The glow's pieces `n` physical px deep: the corners fade with the distance from the line's
/// corner, the strips (a pixel long, drawn as long as the side) with the distance from the line.
fn glow_pieces(key: GlowKey) -> [MemoryRenderBuffer; 8] {
    let GlowKey {
        color,
        depth: n,
        under,
    } = key;
    let fade = |far: f64| {
        let t = ((far - under as f64) / (n - under).max(1) as f64).clamp(0.0, 1.0);
        GLOW * (1.0 - t) * (1.0 - t)
    };
    let centre = |v: i32| v as f64 + 0.5;
    let corner = |flip_x: bool, flip_y: bool| {
        painted(color, (n, n), |x, y| {
            let dx = if flip_x {
                centre(x)
            } else {
                n as f64 - centre(x)
            };
            let dy = if flip_y {
                centre(y)
            } else {
                n as f64 - centre(y)
            };
            fade(dx.hypot(dy))
        })
    };
    [
        corner(false, false),
        corner(true, false),
        corner(false, true),
        corner(true, true),
        painted(color, (1, n), |_, y| fade(n as f64 - centre(y))),
        painted(color, (1, n), |_, y| fade(centre(y))),
        painted(color, (n, 1), |x, _| fade(n as f64 - centre(x))),
        painted(color, (n, 1), |x, _| fade(centre(x))),
    ]
}
