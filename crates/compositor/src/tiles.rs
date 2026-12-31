//! A grid cell's tiles by touch. A finger landing on a line between tiles is the shell's until it
//! shows what it means: dragged across the line it moves the split, held it lifts the tile under
//! the finger; a tap or a drag along the line (a scrollbar) goes to the app from where it landed.
//! A lifted tile (also lifted by a long press in the overview) follows the finger and lands on
//! another tile or a cell. Windows moved by hand spring from where they were.

use std::time::Instant;

use smithay::backend::renderer::element::AsRenderElements;
use smithay::{
    backend::renderer::element::{
        solid::SolidColorBuffer, surface::WaylandSurfaceRenderElement, utils::RescaleRenderElement,
    },
    desktop::{Window, WindowSurfaceType},
    utils::{Logical, Point, Rectangle, Size},
};
use subline_config::DrawerDrop;
use subline_gesture::{TouchEvent, VelocityTracker, projected};
use subline_ipc::View;

use crate::look::{Role, role};
use crate::theme::{LONG_PRESS, RADIUS_SMALL};
use crate::{
    bsp::{Dir, Seam, SeamKind},
    displays::Desk,
    geom::ToSmithay,
    layout::{Landing, Zone},
    motion::{Motion, Reveal, SETTLED, SETTLED_PX, Slide},
    render::ShellElement,
    scene::Scene,
    state::Subline,
    surfaces::{Draw, Here},
    tile::{Tile, TileLayout},
    touch::{Claim, LongPress, TouchTrack},
};

/// A line's place for the finger, whatever is drawn.
const SEAM_MM: f64 = 5.0;
const LINE: i32 = 2;
const SNAP_SETTLED: f64 = 0.0005;
/// The shares a line dragged across is felt at.
const SEAM_MARKS: [f64; 3] = [1.0 / 3.0, 0.5, 2.0 / 3.0];
/// Held this close to the screen's edge, a lifted tile takes the grid along to the next cell.
const EDGE_MM: f64 = 8.0;
const LIFT: f64 = 1.03;
/// Within this much of a tile's middle (a fraction of its size each way) it trades places.
const MIDDLE: f64 = 0.25;
const PREVIEW_ALPHA: f64 = 0.35;
const SHADOW_SPREAD: f64 = 10.0;
/// Held up, a tile lets the place it would land show through.
const LIFTED_ALPHA: f32 = 0.85;
#[derive(Default)]
pub struct Tiles {
    touch: Option<Claim<Grip>>,
    /// A line let go, springing to the nearest sixth.
    snap: Option<Snap>,
    /// Tiles put by hand, by id, drawn this far (screen px) from their place while they spring
    /// there, and a dropped one at the size it was held up at while it settles.
    shifts: Vec<(u64, Motion, Motion, Slide)>,
    /// A window carried into the next cell, drawn over the cells sliding under it.
    carried: Option<Window>,
    /// Where a dock icon held over the overview would open its app.
    pub dock_target: Option<DropTarget>,
    stowed: Option<Stowed>,
    line: Option<SolidColorBuffer>,
}

/// A window's tile let go over the dock, drawn as it leaves for its drawer.
struct Stowed {
    window: Window,
    /// Where it was held up when let go, and how opaque.
    from: Rectangle<f64, Logical>,
    alpha: f32,
    leaving: Leaving,
    /// 1 as let go, 0 gone.
    left: Reveal,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Leaving {
    /// Into the dock's place it was dropped on: down to that place's width, onto its middle.
    Shrink(Rectangle<f64, Logical>),
    Fade,
}

impl Leaving {
    /// What `drawer.drop_effect` makes of a drop on the dock's place `to`: nothing with motion
    /// off, and no shrinking with motion reduced.
    fn of(effect: DrawerDrop, to: Rectangle<f64, Logical>) -> Option<Self> {
        if crate::motion::off() {
            return None;
        }
        match effect {
            DrawerDrop::None => None,
            DrawerDrop::Shrink if crate::motion::reduced() => Some(Leaving::Fade),
            DrawerDrop::Shrink => Some(Leaving::Shrink(to)),
            DrawerDrop::Fade => Some(Leaving::Fade),
        }
    }

    /// Where a tile let go at `from` is drawn with `left` of its way to go (1 to 0), and how
    /// much of its opacity it keeps.
    fn drawn(self, from: Rectangle<f64, Logical>, left: f64) -> (Rectangle<f64, Logical>, f32) {
        let left = left.clamp(0.0, 1.0);
        match self {
            Leaving::Fade => (from, left as f32),
            Leaving::Shrink(to) => {
                let middle = |r: Rectangle<f64, Logical>| r.loc + r.size.downscale(2.0).to_point();
                let small = (to.size.w / from.size.w.max(1.0)).min(1.0);
                let size = from.size.upscale(small + (1.0 - small) * left);
                let at = middle(to) + (middle(from) - middle(to)).upscale(left);
                (
                    Rectangle::new(at - size.downscale(2.0).to_point(), size),
                    left.sqrt() as f32,
                )
            }
        }
    }
}

enum Grip {
    Seam(SeamDrag),
    Lift(Lift),
    App,
    /// A line's touch after the cell was split another way under it: the rest of it is nobody's.
    Spent,
}

struct SeamDrag {
    /// Where it landed, as the touch events give it, for the app if the touch turns out its.
    down: (f64, f64),
    cell: usize,
    seam: Seam,
    /// The tile on the finger's side of the line where it landed, the finger on the tile or in
    /// the gap: the one a hold lifts.
    tile: Option<Tile>,
    stamp: CellStamp,
    pull: Pull,
}

/// The laying out of a cell a line was taken in. Laid out anew since (a window come or gone,
/// tiles in another order or split another way, another grid shown), a line's place among the
/// cell's splits and its place on the screen are another line's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellStamp(u64);

impl CellStamp {
    fn of(layout: &TileLayout, cell: usize) -> Option<Self> {
        Some(Self(layout.cells().get(cell)?.revision()))
    }

    fn holds(self, layout: &TileLayout, cell: usize) -> bool {
        Self::of(layout, cell) == Some(self)
    }
}

/// The share a line changes when pulled, as it was when the finger landed.
#[derive(Clone, Copy)]
struct Pulled {
    split: usize,
    base: f64,
}

/// Whether the finger on a line has pulled it.
enum Pull {
    /// Not past the move threshold: held long it lifts the tile under it, lifted it was the app's.
    /// `pulls`: what pulling it across changes; nothing at a line that is only held.
    Held {
        press: LongPress,
        pulls: Option<Pulled>,
    },
    /// `clamped`: held at the smallest share a tile may have.
    Dragging {
        from: Pulled,
        clamped: bool,
        velocity: VelocityTracker,
    },
}

struct Snap {
    cell: usize,
    split: usize,
    stamp: CellStamp,
    slide: Slide,
}

/// Where a split's line is: the ratio of split `split` of cell `cell`.
pub struct SeamRatio {
    pub cell: usize,
    pub split: usize,
    pub ratio: f64,
    pub stamp: CellStamp,
}

struct Lift {
    tile: Tile,
    /// From the finger to the tile's corner, and the tile's size, on screen when lifted.
    grab: Point<f64, Logical>,
    size: Size<f64, Logical>,
    scale: Slide,
    target: Option<DropTarget>,
    /// Off the screen's edges since the last slide to the next cell.
    armed: bool,
    velocity: (VelocityTracker, VelocityTracker),
}

/// Where a drop would land, and the place to show for it on screen.
#[derive(Clone)]
pub struct DropTarget {
    pub landing: Landing<Tile>,
    pub preview: Rectangle<f64, Logical>,
    /// Another grid, the window going there instead.
    pub grid: Option<usize>,
}

impl Tiles {
    /// The tile a finger has lifted, if any.
    pub fn lifted(&self) -> Option<&Tile> {
        match &self.touch {
            Some(Claim {
                on: Grip::Lift(lift),
                ..
            }) => Some(&lift.tile),
            Some(Claim {
                on: Grip::Seam(_) | Grip::App | Grip::Spent,
                ..
            })
            | None => None,
        }
    }

    /// The finger holding a window's tile up.
    pub fn lifted_window_at(&self) -> Option<Point<f64, Logical>> {
        match &self.touch {
            Some(Claim {
                track,
                on:
                    Grip::Lift(Lift {
                        tile: Tile::Window(_),
                        ..
                    }),
            }) => Some(track.last),
            _ => None,
        }
    }

    /// `window`'s tile is on its way into a drawer, still drawn.
    pub fn stows(&self, window: &Window) -> bool {
        self.stowed.as_ref().is_some_and(|s| &s.window == window)
    }

    /// The window whose tile, on its way into a drawer, has just gone from the screen.
    pub fn stowed_gone(&mut self, now: Instant) -> Option<Window> {
        if !self.stowed.as_mut()?.left.settled(now, SETTLED) {
            return None;
        }
        self.stowed.take().map(|s| s.window)
    }

    /// The lifted tile on screen, under the finger at the size it is held up at.
    pub fn lifted_rect(&self, now: Instant) -> Option<(u64, Rectangle<f64, Logical>, f64)> {
        let Some(Claim {
            track,
            on: Grip::Lift(lift),
        }) = &self.touch
        else {
            return None;
        };
        let s = lift.scale.value(now);
        Some((
            lift.tile.id(),
            Rectangle::new(track.last + lift.grab.upscale(s), lift.size.upscale(s)),
            s,
        ))
    }

    /// How far from its place tile `id` is drawn while it springs there.
    pub fn shift(&self, id: u64, now: Instant) -> Point<f64, Logical> {
        self.shifts
            .iter()
            .find(|(w, ..)| *w == id)
            .map_or_else(Point::default, |(_, x, y, _)| {
                (x.value(now), y.value(now)).into()
            })
    }

    /// How fast tile `id` springs to its place, screen px per second.
    fn shift_velocity(&self, id: u64, now: Instant) -> Point<f64, Logical> {
        self.shifts
            .iter()
            .find(|(w, ..)| *w == id)
            .map_or_else(Point::default, |(_, x, y, _)| {
                (x.velocity(now), y.velocity(now)).into()
            })
    }

    /// How big tile `id` is drawn while it settles from being held up, 1 at rest.
    pub fn scale(&self, id: u64, now: Instant) -> f64 {
        self.shifts
            .iter()
            .find(|(w, ..)| *w == id)
            .map_or(1.0, |(.., scale)| scale.value(now))
    }

    pub fn settling(&self, now: Instant) -> Vec<subline_ipc::Settling> {
        let thrown = |m: &Motion| match m {
            Motion::Spring {
                spring,
                thrown: true,
                ..
            } => spring.velocity.round() as i32,
            _ => 0,
        };
        self.shifts
            .iter()
            .map(|(id, x, y, scale)| subline_ipc::Settling {
                id: *id,
                scale: (scale.value(now) * 1000.0).round() as u32,
                thrown: [thrown(x), thrown(y)],
            })
            .collect()
    }

    pub fn carried(&self) -> Option<&Window> {
        self.carried.as_ref()
    }
}

/// A tile's corner as drawn, and how fast it moves.
pub struct DrawnTile {
    pub tile: Tile,
    pub at: Point<f64, Logical>,
    pub velocity: Point<f64, Logical>,
}

impl Subline {
    pub fn lifting(&self) -> bool {
        self.lifted().is_some()
    }

    pub fn lifted(&self) -> Option<&Tile> {
        self.desk().tiles.lifted()
    }

    /// How far from its place `tile` is drawn while it springs there.
    pub fn tile_shift(&self, tile: &Tile) -> Point<f64, Logical> {
        self.desk().tiles.shift(tile.id(), self.frame)
    }

    /// `tile` on the display at hand, where the camera shows it.
    pub fn tile_rect_of(&self, tile: &Tile) -> Option<Rectangle<f64, Logical>> {
        self.scene()?.rect_of(tile)
    }

    /// The tile under `pos` on the cell view, its window or the place kept for one.
    pub fn tile_at(&self, pos: Point<f64, Logical>) -> Option<Tile> {
        if let Some(window) = self
            .window_at(pos)
            .filter(|w| self.layout().windows().any(|r| r == w))
        {
            return Some(Tile::Window(window));
        }
        self.scene()?
            .coming_tiles()
            .into_iter()
            .find(|(_, rect)| rect.contains(pos))
            .map(|(id, _)| Tile::Coming(id))
    }

    /// On the cell view at rest, the line under `pos` of the current cell's: the nearest whose
    /// finger-wide band holds it.
    pub fn seam_at(&self, pos: Point<f64, Logical>) -> Option<(usize, Seam)> {
        if self.desk().shell.view != View::Cell
            || self.gestures.drag.is_some()
            || self.gestures.edge.is_some()
        {
            return None;
        }
        let moving =
            self.desk().scene.motion.0.is_moving() || self.desk().scene.motion.1.is_moving();
        if moving
            || self.desk().scene.camera.zoom(Instant::now()) < 0.999
            || self.over_popup(pos)
            || self.fullscreen_over(pos)
        {
            return None;
        }
        let cell = self.layout().current_cell();
        if self
            .window_at(pos)
            .as_ref()
            .is_some_and(crate::floating::is_floating)
            || self
                .desk()
                .scene
                .comings
                .iter()
                .any(|c| c.floating && c.rect.to_f64().contains(pos))
        {
            return None;
        }
        let origin = self.desk().scene.grid_cells.get(cell)?.loc.to_f64();
        let half = self.mm(SEAM_MM).max(self.layout().gaps().tile as f64) / 2.0;
        let layout = self.layout();
        layout
            .seams_with(cell, |t| self.floating.rect(t).is_some())
            .into_iter()
            .filter_map(|seam| {
                let (from, to) = layout.seam_span(&seam);
                let (along, across) = match seam.side_by_side {
                    true => (pos.y - origin.y, pos.x - origin.x),
                    false => (pos.x - origin.x, pos.y - origin.y),
                };
                let off = (across - seam.at as f64).abs();
                (off <= half && along >= from as f64 && along < to as f64).then_some((off, seam))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, seam)| (cell, seam))
    }

    fn over_popup(&self, pos: Point<f64, Logical>) -> bool {
        let over_dialog = self.dialogs.iter().any(|d| {
            self.space
                .element_geometry(d)
                .is_some_and(|g| g.to_f64().contains(pos))
        });
        over_dialog
            || self.space.elements().any(|w| {
                let Some(origin) = self.surface_origin(w) else {
                    return false;
                };
                w.surface_under(pos - origin.to_f64(), WindowSurfaceType::POPUP)
                    .is_some()
            })
    }

    /// Touches starting on a line between tiles are the shell's, and so is a lifted tile's.
    pub fn tiles_claims(&mut self, event: TouchEvent) -> bool {
        match event {
            TouchEvent::Down { slot, x, y } => {
                if self.desk().tiles.touch.is_some() {
                    return false;
                }
                let Some(pos) = self.denormalized(x, y) else {
                    return false;
                };
                let Some((cell, seam)) = self.seam_at(pos) else {
                    return false;
                };
                let pulls = match seam.kind {
                    SeamKind::Split(split) => {
                        let Some(base) = self.layout_mut().seam_ratio(cell, split) else {
                            return false;
                        };
                        self.desk_mut().tiles.snap = None;
                        Some(Pulled { split, base })
                    }
                    SeamKind::Fixed => None,
                };
                let window_us = self.recognizer.config.velocity_window_us;
                let press =
                    LongPress::arm(&self.loop_handle, LONG_PRESS, (), |state, press, ()| {
                        state.seam_held(press)
                    });
                let tile = self.desk().scene.grid_cells.get(cell).and_then(|c| {
                    let layout = self.layout();
                    let at = pos - c.loc.to_f64();
                    let part = layout.part_at_with(
                        cell,
                        at.x.floor() as i32,
                        at.y.floor() as i32,
                        |t| self.floating.rect(t).is_some(),
                    )?;
                    layout.cells().get(cell)?.windows().get(part).cloned()
                });
                let Some(stamp) = CellStamp::of(self.layout(), cell) else {
                    return false;
                };
                let drag = SeamDrag {
                    down: (x, y),
                    cell,
                    seam,
                    tile,
                    stamp,
                    pull: Pull::Held { press, pulls },
                };
                self.desk_mut().tiles.touch = Some(Claim {
                    track: TouchTrack::new(slot, pos, window_us),
                    on: Grip::Seam(drag),
                });
                self.request_redraw();
                true
            }
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot } => self
                .desk()
                .tiles
                .touch
                .as_ref()
                .is_some_and(|t| t.track.slot == slot),
            TouchEvent::Frame | TouchEvent::Cancel => self.desk().tiles.touch.is_some(),
        }
    }

    pub fn tiles_touch(&mut self, t_us: u64, event: TouchEvent) {
        if self.seam_stale() {
            self.seams_let_go();
        }
        match event {
            TouchEvent::Motion { x, y, .. } => {
                let Some(pos) = self.denormalized(x, y) else {
                    return;
                };
                let threshold = self.mm(self.recognizer.config.move_threshold_mm);
                let window_us = self.recognizer.config.velocity_window_us;
                let Some(touch) = &mut self.desk_mut().tiles.touch else {
                    return;
                };
                touch.track.last = pos;
                let d = touch.track.moved();
                let slot = touch.track.slot;
                match &mut touch.on {
                    Grip::App => self.forward_touch(t_us, event),
                    Grip::Spent => {}
                    Grip::Lift(lift) => {
                        lift.velocity.0.push(t_us, pos.x);
                        lift.velocity.1.push(t_us, pos.y);
                        self.lift_move(pos);
                    }
                    Grip::Seam(drag) => {
                        if let Pull::Held { pulls, .. } = &drag.pull {
                            if d.x.hypot(d.y) <= threshold {
                                return;
                            }
                            let (across, along) = if drag.seam.side_by_side {
                                (d.x, d.y)
                            } else {
                                (d.y, d.x)
                            };
                            let Some(from) = pulls.filter(|_| across.abs() >= along.abs()) else {
                                let down = drag.down;
                                return self.seam_to_app(t_us, slot, down, Some(event));
                            };
                            drag.pull = Pull::Dragging {
                                from,
                                clamped: false,
                                velocity: VelocityTracker::new(window_us),
                            };
                        }
                        let Pull::Dragging {
                            from,
                            clamped: was_clamped,
                            velocity,
                        } = &mut drag.pull
                        else {
                            return;
                        };
                        let Pulled { split, base, .. } = *from;
                        let along = if drag.seam.side_by_side { d.x } else { d.y };
                        velocity.push(t_us, along);
                        let len = if drag.seam.side_by_side {
                            drag.seam.area.w
                        } else {
                            drag.seam.area.h
                        } as f64;
                        let ratio = base + along / len;
                        let min = crate::bsp::MIN_SHARE;
                        let clamped = !(min..=1.0 - min).contains(&ratio);
                        let tick = clamped != *was_clamped;
                        *was_clamped = clamped;
                        let cell = drag.cell;
                        let was = self.layout_mut().seam_ratio(cell, split);
                        let now = ratio.clamp(min, 1.0 - min);
                        let crossed = was.is_some_and(|was| crosses_a_mark(was, now));
                        if tick || crossed {
                            self.cue(crate::feedback::Cue::Tick);
                        }
                        if self.layout_mut().set_seam_ratio(cell, split, ratio) {
                            self.relayout_soon();
                        }
                    }
                }
            }
            TouchEvent::Up { .. } => {
                // Asked while the tile is still held: the dock shows its place only then.
                let dock_place = self.lift_over_dock().then(|| self.dock_drop_place());
                let Some(touch) = self.desk_mut().tiles.touch.take() else {
                    return;
                };
                let Claim { track, on } = touch;
                match on {
                    Grip::Lift(lift) if dock_place.is_some() => {
                        let place = dock_place
                            .flatten()
                            .unwrap_or(Rectangle::new(track.last, Size::default()));
                        self.lift_to_drawer(lift, track.last, place)
                    }
                    Grip::Lift(mut lift) => {
                        lift.velocity.0.push(t_us, track.last.x);
                        lift.velocity.1.push(t_us, track.last.y);
                        let velocity =
                            (lift.velocity.0.velocity(), lift.velocity.1.velocity()).into();
                        self.lift_drop(lift, track.last, velocity, true)
                    }
                    Grip::Seam(drag) => match &drag.pull {
                        Pull::Dragging { from, velocity, .. } => {
                            let d = track.moved();
                            let along = if drag.seam.side_by_side { d.x } else { d.y };
                            self.seam_release(&drag, *from, along, velocity.velocity());
                        }
                        Pull::Held { .. } => {
                            self.seam_to_app(t_us, track.slot, drag.down, None);
                            self.forward_touch(t_us, event);
                        }
                    },
                    Grip::App => self.forward_touch(t_us, event),
                    Grip::Spent => {}
                }
                self.request_redraw();
            }
            TouchEvent::Cancel => {
                let Some(touch) = self.desk_mut().tiles.touch.take() else {
                    return;
                };
                let Claim { track, on } = touch;
                match on {
                    Grip::Lift(lift) => self.lift_drop(lift, track.last, Point::default(), false),
                    Grip::Seam(drag) => match &drag.pull {
                        Pull::Dragging { from, .. } => {
                            let d = track.moved();
                            self.seam_release(
                                &drag,
                                *from,
                                if drag.seam.side_by_side { d.x } else { d.y },
                                0.0,
                            );
                        }
                        Pull::Held { .. } => {}
                    },
                    Grip::App => self.forward_touch(t_us, event),
                    Grip::Spent => {}
                }
                self.request_redraw();
            }
            TouchEvent::Frame
                if matches!(
                    self.desk().tiles.touch,
                    Some(Claim {
                        on: Grip::App | Grip::Spent,
                        ..
                    })
                ) =>
            {
                self.forward_touch(t_us, event)
            }
            TouchEvent::Down { .. } | TouchEvent::Frame => {}
        }
    }

    /// The finger on a line meant the app under it: it gets the touch from where it landed.
    fn seam_to_app(&mut self, t_us: u64, slot: u32, (x, y): (f64, f64), then: Option<TouchEvent>) {
        if let Some(touch) = &mut self.desk_mut().tiles.touch {
            touch.on = Grip::App;
        }
        self.forward_touch(t_us, TouchEvent::Down { slot, x, y });
        if let Some(event) = then {
            self.forward_touch(t_us, event);
        }
        self.request_redraw();
    }

    /// The line springs to the nearest sixth of its split from where the fingers' speed takes it.
    fn seam_release(&mut self, drag: &SeamDrag, from: Pulled, along: f64, velocity: f64) {
        let config = &self.recognizer.config;
        let (decel, omega) = (config.projection_decel_s, config.spring_omega);
        let len = if drag.seam.side_by_side {
            drag.seam.area.w
        } else {
            drag.seam.area.h
        } as f64;
        let (Pulled { split, base }, stamp) = (from, drag.stamp);
        let Some(now_ratio) = self.layout_mut().seam_ratio(drag.cell, split) else {
            return;
        };
        let min = crate::bsp::MIN_SHARE;
        let aim = (base + projected(along, velocity, decel) / len).clamp(min, 1.0 - min);
        let target = ((aim * 6.0).round() / 6.0).clamp(min, 1.0 - min);
        let mut slide = Slide::at(now_ratio);
        let inside = (min..=1.0 - min).contains(&(base + along / len));
        slide.go(
            target,
            if inside { velocity / len } else { 0.0 },
            Instant::now(),
            omega,
        );
        self.desk_mut().tiles.snap = Some(Snap {
            cell: drag.cell,
            split,
            stamp,
            slide,
        });
        self.request_redraw();
    }

    fn seam_held(&mut self, press: LongPress) {
        let Some(Claim {
            track,
            on: Grip::Seam(drag),
        }) = &self.desk().tiles.touch
        else {
            return;
        };
        if !matches!(&drag.pull, Pull::Held { press: held, .. } if *held == press)
            || !drag.stamp.holds(self.layout(), drag.cell)
        {
            return;
        }
        let (slot, start) = (track.slot, track.start);
        let Some(tile) = drag.tile.clone().filter(|t| {
            self.layout()
                .locate_tile(t)
                .is_some_and(|(cell, _)| cell == drag.cell)
        }) else {
            return;
        };
        self.tiles_lift(slot, tile, start, start);
    }

    /// The tile held at `held` comes up under the finger, now at `pos`, keeping where the finger
    /// holds it.
    pub fn tiles_lift(
        &mut self,
        slot: u32,
        tile: Tile,
        held: Point<f64, Logical>,
        pos: Point<f64, Logical>,
    ) {
        let Some(rect) = self.tile_rect_of(&tile) else {
            return;
        };
        let rect = Rectangle::new(rect.loc + self.tile_shift(&tile), rect.size);
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        let id = tile.id();
        let mut scale = Slide::at(self.desk().tiles.scale(id, now));
        scale.go(LIFT, 0.0, now, omega);
        self.desk_mut().tiles.shifts.retain(|(w, ..)| *w != id);
        let window_us = self.recognizer.config.velocity_window_us;
        let velocity = (
            VelocityTracker::new(window_us),
            VelocityTracker::new(window_us),
        );
        let lift = Lift {
            tile,
            grab: rect.loc - held,
            size: rect.size,
            scale,
            target: None,
            armed: true,
            velocity,
        };
        let mut track = TouchTrack::new(slot, held, window_us);
        track.last = pos;
        self.desk_mut().tiles.touch = Some(Claim {
            track,
            on: Grip::Lift(lift),
        });
        self.cue(crate::feedback::Cue::Tick);
        self.lift_move(pos);
    }

    fn lift_move(&mut self, pos: Point<f64, Logical>) {
        let Some(tile) = self.lifted().cloned() else {
            return;
        };
        if self.desk().shell.view == View::Cell {
            self.lift_edge(pos);
        }
        let target = self.tile_target(pos, Some(&tile));
        let Some(Claim {
            on: Grip::Lift(lift),
            ..
        }) = &mut self.desk_mut().tiles.touch
        else {
            return;
        };
        let changed = lift.target.as_ref().map(|t| (&t.landing, t.grid))
            != target.as_ref().map(|t| (&t.landing, t.grid));
        lift.target = target;
        if changed {
            self.cue(crate::feedback::Cue::Tick);
        }
        self.request_redraw();
    }

    /// Held at the screen's edge on the cell view, the grid slides to the cell beyond it, as a
    /// swipe would; it does again only after the finger has left the edges.
    fn lift_edge(&mut self, pos: Point<f64, Logical>) {
        let Some(view) = self.viewport().map(|v| v.to_f64()) else {
            return;
        };
        let edge = self.mm(EDGE_MM);
        let top = view.loc.y + self.insets().top as f64;
        let toward = if pos.x < view.loc.x + edge {
            Some(Dir::Left)
        } else if pos.x > view.loc.x + view.size.w - edge {
            Some(Dir::Right)
        } else if pos.y < top + edge {
            Some(Dir::Up)
        } else if pos.y > view.loc.y + view.size.h - edge {
            Some(Dir::Down)
        } else {
            None
        };
        let Some(Claim {
            on: Grip::Lift(lift),
            ..
        }) = &mut self.desk_mut().tiles.touch
        else {
            return;
        };
        let Some(dir) = toward else {
            lift.armed = true;
            return;
        };
        if !lift.armed {
            return;
        }
        lift.armed = false;
        if self.layout_mut().go(dir) {
            self.cue(crate::feedback::Cue::Tick);
            self.relayout();
        }
    }

    /// A window's tile is held over the overview's dock, which shows a place to drop it into a
    /// drawer.
    fn lift_over_dock(&mut self) -> bool {
        let Some(pos) = self
            .desk()
            .tiles
            .lifted_window_at()
            .filter(|_| self.desk().shell.view == View::Overview)
        else {
            return false;
        };
        self.here_at_hand()
            .is_some_and(|here| self.dock_covers(&here, pos))
    }

    /// Let go over the dock: the window goes into a free drawer, its tile leaving as
    /// `drawer.drop_effect` has it for the dock's place `place`, and the tiles left spring to
    /// their places; a tile that is no window yet goes back to its place.
    fn lift_to_drawer(
        &mut self,
        lift: Lift,
        pos: Point<f64, Logical>,
        place: Rectangle<f64, Logical>,
    ) {
        match lift.tile.window().cloned() {
            Some(window) => {
                let now = Instant::now();
                let (grid, drawer) = (self.grid_at_hand(), self.drawer_free());
                let effect = self.settings.chosen::<DrawerDrop>("drawer.drop_effect");
                let s = lift.scale.value(now);
                let mut left = Reveal::at(1.0);
                left.aim(false, now, self.recognizer.config.spring_omega);
                self.desk_mut().tiles.stowed = Leaving::of(effect, place).map(|leaving| Stowed {
                    window: window.clone(),
                    from: Rectangle::new(pos + lift.grab.upscale(s), lift.size.upscale(s)),
                    alpha: lifted_alpha(s),
                    leaving,
                    left,
                });
                self.tiles_change(grid, |s| s.drawer_put_window(drawer, &window));
                // Out already, its drawer shows it: nothing leaves.
                if !self.drawer_hides(&window) && self.desk_mut().tiles.stowed.take().is_some() {
                    self.drawer_stowed(&window);
                }
            }
            None => {
                self.cue(crate::feedback::Cue::Refused);
                self.lift_drop(lift, pos, Point::default(), false);
            }
        }
    }

    /// Let go: the tile lands where it was held over, or goes back to its place, at the finger's
    /// speed and settling to its size.
    fn lift_drop(
        &mut self,
        lift: Lift,
        pos: Point<f64, Logical>,
        velocity: Point<f64, Logical>,
        commit: bool,
    ) {
        let target = if commit {
            self.tile_target(pos, Some(&lift.tile))
        } else {
            None
        };
        if let Some(grid) = target.as_ref().and_then(|t| t.grid) {
            self.move_tile_to_grid(&lift.tile, grid);
            return;
        }
        let landing = target.map(|t| t.landing);
        let now = Instant::now();
        let s = lift.scale.value(now);
        let mut before = self.drawn_tiles();
        before.retain(|d| d.tile != lift.tile);
        before.push(DrawnTile {
            tile: lift.tile.clone(),
            at: pos + lift.grab.upscale(s),
            velocity,
        });
        let landed = landing.is_some_and(|l| self.layout_mut().drop_tile(&lift.tile, &l));
        tracing::debug!(landed, "tile dropped");
        if !landed {
            self.layout_mut().focus_tile(&lift.tile);
        }
        self.relayout();
        self.shell_changed();
        let mut scale = lift.scale;
        scale.aim(1.0, now, self.recognizer.config.spring_omega);
        self.desk_mut()
            .tiles
            .shifts
            .push((lift.tile.id(), Motion::Still, Motion::Still, scale));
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

    /// The cell of the line a finger holds on the display at hand was laid out anew under it.
    fn seam_stale(&self) -> bool {
        match &self.desk().tiles.touch {
            Some(Claim {
                on: Grip::Seam(drag),
                ..
            }) => !drag.stamp.holds(self.layout(), drag.cell),
            Some(Claim {
                on: Grip::Lift(_) | Grip::App | Grip::Spent,
                ..
            })
            | None => false,
        }
    }

    /// The lines of the display at hand are let go of, before its cells are laid out anew or
    /// it shows another grid: a finger's is its no more, and one still settling goes where it
    /// was going, if its cell is still laid out as it was.
    pub fn seams_let_go(&mut self) {
        if let Some(Claim { on, .. }) = &mut self.desk_mut().tiles.touch
            && matches!(on, Grip::Seam(_))
        {
            *on = Grip::Spent;
        }
        if let Some(at) = self.desk_mut().tiles.snap_now()
            && at.stamp.holds(self.layout(), at.cell)
        {
            self.layout_mut()
                .set_seam_ratio(at.cell, at.split, at.ratio);
        }
    }

    /// Every display's lines let go of, before cells are laid out anew by other than the
    /// finger: a grid's new size, windows of a session or a preset coming back.
    pub fn seams_let_go_all(&mut self) {
        for i in 0..self.displays.list.len() {
            self.with_display_at(i, |s| s.seams_let_go());
        }
    }

    /// The current cell's tiles split the next way, springing from where they were.
    pub fn tiles_cycle_mode(&mut self) {
        self.seams_let_go();
        let grid = self.grid_at_hand();
        self.tiles_change(grid, |s| {
            s.layout_mut().cycle_tile_mode();
            s.relayout();
        });
    }

    /// Every grid's cells split as the settings say, those on screen springing from where
    /// they were.
    pub fn tiles_policy_apply(&mut self) {
        let policy = crate::settings::tile_policy(&self.settings);
        for grid in 0..self.grids.len() {
            if self.grids.get(grid).policy() == policy {
                continue;
            }
            let display = self.display_of_grid(grid);
            if let Some(i) = display {
                self.with_display_at(i, |s| s.seams_let_go());
            }
            if display.is_none() {
                self.grids.get_mut(grid).set_policy(policy);
                continue;
            }
            self.tiles_change(grid, |s| {
                s.grids.get_mut(grid).set_policy(policy);
                s.relayout();
            });
        }
    }

    /// The focused window moved by `step`; one carried into another cell stays where it was
    /// drawn while the cells slide, and springs to its tile with them. Whether the layout
    /// changed and is still to be laid out.
    pub fn tiles_carry(&mut self, step: impl FnOnce(&mut TileLayout) -> bool) -> bool {
        let carry = self.settings.flag("moves.carry") && self.desk().shell.view == View::Cell;
        let cell = self.layout().current_cell();
        let was = self
            .layout()
            .active_window()
            .filter(|_| carry)
            .and_then(|w| {
                Some((
                    w.clone(),
                    self.tile_rect(w)?.loc + self.tile_shift(&w.into()),
                ))
            });
        if !step(self.layout_mut()) {
            return false;
        }
        let Some((window, at)) = was.filter(|(w, _)| {
            self.layout().current_cell() != cell && self.layout().active_window() == Some(w)
        }) else {
            return true;
        };
        self.relayout();
        self.tiles_spring_from(vec![DrawnTile {
            tile: Tile::Window(window.clone()),
            at,
            velocity: Point::default(),
        }]);
        let tiles = &mut self.desk_mut().tiles;
        let id = crate::state::window_id(&window);
        tiles.carried = tiles
            .shifts
            .iter()
            .any(|(w, ..)| *w == id)
            .then_some(window);
        false
    }

    /// `change` adds a window to `grid` or takes one away and lays out anew; the other windows
    /// of the display showing it spring from where they were drawn to their new places (their
    /// sizes are the apps' to redraw).
    pub fn tiles_change<T>(&mut self, grid: usize, change: impl FnOnce(&mut Self) -> T) -> T {
        let displays: Vec<usize> = self.display_of_grid(grid).into_iter().collect();
        self.tiles_change_on(&displays, change)
    }

    /// As `tiles_change`, for the grids every display shows.
    pub fn tiles_change_everywhere<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let displays: Vec<usize> = (0..self.displays.list.len()).collect();
        self.tiles_change_on(&displays, change)
    }

    fn tiles_change_on<T>(&mut self, displays: &[usize], change: impl FnOnce(&mut Self) -> T) -> T {
        let before: Vec<_> = displays
            .iter()
            .map(|&i| {
                self.with_display_at(i, |s| {
                    let lifted = s.lifted().cloned();
                    let mut before = s.drawn_tiles();
                    before.retain(|d| Some(&d.tile) != lifted.as_ref());
                    before
                })
            })
            .collect();
        let out = change(self);
        for (&i, before) in displays.iter().zip(before) {
            if i < self.displays.list.len() {
                self.with_display_at(i, |s| s.tiles_spring_from(before));
            }
        }
        out
    }

    /// Every tile's corner as drawn now, and how fast it moves.
    pub fn drawn_tiles(&self) -> Vec<DrawnTile> {
        let now = Instant::now();
        let tiles = &self.desk().tiles;
        self.layout()
            .tiles()
            .filter_map(|t| {
                Some(DrawnTile {
                    tile: t.clone(),
                    at: self.tile_rect_of(t)?.loc + self.tile_shift(t),
                    velocity: tiles.shift_velocity(t.id(), now),
                })
            })
            .collect()
    }

    /// Tiles whose place changed are drawn where they were and spring to the new place,
    /// keeping their speed.
    pub fn tiles_spring_from(&mut self, before: Vec<DrawnTile>) {
        let (now, omega) = (Instant::now(), self.recognizer.config.spring_omega);
        for DrawnTile {
            tile,
            at: was,
            velocity,
        } in before
        {
            let Some(rect) = self.tile_rect_of(&tile) else {
                continue;
            };
            let d = was - rect.loc;
            let window = tile.id();
            let tiles = &mut self.desk_mut().tiles;
            let scale = tiles
                .shifts
                .iter()
                .find(|(w, ..)| *w == window)
                .map_or(Slide::at(1.0), |(.., scale)| *scale);
            tiles.shifts.retain(|(w, ..)| *w != window);
            if d.x.abs().max(d.y.abs()) < SETTLED_PX
                && velocity.x.abs().max(velocity.y.abs()) < SETTLED_PX * omega
                && !scale.motion.is_moving()
            {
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
    pub fn tile_target(
        &self,
        pos: Point<f64, Logical>,
        lifted: Option<&Tile>,
    ) -> Option<DropTarget> {
        let here = self.current_index()?;
        self.scene()?
            .tile_target(pos, lifted, || Some(self.grid_facts(here)))
    }

    /// An app from the dock opened onto a place: the tile kept for its window goes there at once,
    /// its card grown from `from`.
    pub fn tiles_open(
        &mut self,
        app: usize,
        landing: Landing<Tile>,
        from: Rectangle<i32, Logical>,
    ) {
        let Some(id) = self.app_launch(app, Some(from)) else {
            return;
        };
        let before = self.drawn_tiles();
        if self.layout_mut().drop_tile(&Tile::Coming(id), &landing) {
            self.relayout();
            self.tiles_spring_from(before);
        }
    }
}

impl Tiles {
    /// The shifts spring on and a lifted tile grows; a line let go springs to its sixth. What
    /// the line's split is to become, if anything, and whether it is there.
    pub fn tick(&mut self, now: Instant) -> Option<(SeamRatio, bool)> {
        self.shifts.retain_mut(|(_, x, y, scale)| {
            let moving = x.tick(now, SETTLED_PX) | y.tick(now, SETTLED_PX);
            !scale.settled(now, crate::motion::SETTLED) || moving
        });
        if self.carried.as_ref().is_some_and(|c| {
            !self
                .shifts
                .iter()
                .any(|(w, ..)| *w == crate::state::window_id(c))
        }) {
            self.carried = None;
        }
        if let Some(Claim {
            on: Grip::Lift(lift),
            ..
        }) = &mut self.touch
        {
            lift.scale.settled(now, crate::motion::SETTLED);
        }
        let snap = self.snap.as_mut()?;
        let done = snap.slide.settled(now, SNAP_SETTLED);
        let at = SeamRatio {
            cell: snap.cell,
            split: snap.split,
            stamp: snap.stamp,
            ratio: if done {
                snap.slide.target
            } else {
                snap.slide.value(now)
            },
        };
        if done {
            self.snap = None;
        }
        Some((at, done))
    }

    /// The line still springing, put where it is going at once.
    pub fn snap_now(&mut self) -> Option<SeamRatio> {
        self.snap.take().map(|snap| SeamRatio {
            cell: snap.cell,
            split: snap.split,
            stamp: snap.stamp,
            ratio: snap.slide.target,
        })
    }

    pub fn animating(&self) -> bool {
        !self.shifts.is_empty()
            || self.snap.is_some()
            || self.stowed.is_some()
            || matches!(&self.touch, Some(Claim { on: Grip::Lift(l), .. }) if l.scale.motion.is_moving())
    }

    /// The touched line, the lifted tile with its shadow, and where it (or a dock icon) would land.
    pub fn render<R>(
        &mut self,
        scene: &Scene,
        draw: &mut Draw<R>,
        blurred: Option<&crate::wallpaper::Blurred>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let now = scene.frame;
        let Draw {
            renderer,
            paint,
            scale,
            ..
        } = draw;
        let (renderer, paint, scale) = (&mut **renderer, &mut **paint, *scale);
        let mut elements = Vec::new();
        let [r, g, b] = scene.settings.focus_border_color();
        let lifted = match &self.touch {
            Some(Claim {
                track,
                on: Grip::Lift(lift),
            }) => Some((
                lift.tile.clone(),
                track.last,
                lift.grab,
                lift.size,
                lift.scale.value(now),
                lift.target.clone(),
            )),
            _ => None,
        };
        let hole = lifted.as_ref().and_then(|(tile, .., s, _)| {
            Some((
                scene.rect_of(tile)?,
                ((s - 1.0) / (LIFT - 1.0)).clamp(0.0, 1.0) as f32,
            ))
        });
        if let Some(stowed) = &self.stowed {
            let (rect, kept) = stowed.leaving.drawn(stowed.from, stowed.left.value(now));
            elements.extend(lifted_elements(
                renderer,
                &stowed.window,
                rect,
                stowed.alpha * kept,
                scale,
            ));
        }
        if let Some((tile, last, grab, size, s, _)) = &lifted {
            let rect = Rectangle::new(*last + grab.upscale(*s), size.upscale(*s));
            // A tile with no window yet is its card, which `coming_elements` draws held up.
            if let Some(window) = tile.window() {
                elements.extend(lifted_elements(
                    renderer,
                    window,
                    rect,
                    lifted_alpha(*s),
                    scale,
                ));
            }
            let spread = SHADOW_SPREAD * ((s - 1.0) / (LIFT - 1.0)).clamp(0.0, 1.0);
            let shadow = Rectangle::new(
                rect.loc + Point::from((-spread / 2.0, spread / 2.0)),
                (rect.size.w + spread, rect.size.h + spread).into(),
            )
            .to_i32_round::<i32>();
            let baked = size.to_i32_round::<i32>();
            elements.extend(
                paint
                    .rounded(baked, RADIUS_SMALL, role(Role::WindowsShadow), scale)
                    .shell_sized(renderer, shadow.loc, shadow.size, scale, 1.0),
            );
        }
        let target = lifted
            .and_then(|l| l.5)
            .or_else(|| self.dock_target.clone());
        if let Some(target) = target {
            let rect = target.preview.to_i32_round::<i32>();
            let a = PREVIEW_ALPHA;
            let color = [
                (r as f64 * a) as u8,
                (g as f64 * a) as u8,
                (b as f64 * a) as u8,
                (255.0 * a) as u8,
            ];
            let radius = RADIUS_SMALL.min(rect.size.w / 2).min(rect.size.h / 2);
            elements.extend(
                paint
                    .rounded(rect.size, radius, color, scale)
                    .shell(renderer, rect.loc, scale, 1.0),
            );
        }
        if let Some(line) = self.seam_line(scene) {
            let buffer = self
                .line
                .get_or_insert_with(|| SolidColorBuffer::new((1, 1), [0.0; 4]));
            let color = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0];
            elements.push(ShellElement::Solid(crate::draw::solid(
                buffer, line, color, scale, 1.0,
            )));
        }
        // The place left looks like an empty cell, coming in as the tile lifts.
        if let Some((hole, shown)) = hole {
            let style = scene
                .settings
                .chosen::<subline_config::LiftedStyle>("overview.lifted_style")
                .style(scene.settings.chosen("overview.empty_style"));
            let pane = crate::empty_art::Pane {
                style,
                settled: hole.size.to_i32_round(),
                resting: !self.animating(),
                blurred,
            };
            elements.extend(pane.elements(
                paint,
                renderer,
                scene.settings,
                scene.viewport,
                hole,
                scale,
                shown,
            ));
        }
        elements
    }

    /// The line being dragged, or springing into place, on screen.
    fn seam_line(&self, scene: &Scene) -> Option<Rectangle<i32, Logical>> {
        let (cell, kind, held, stamp) = match (&self.touch, &self.snap) {
            (
                Some(Claim {
                    on: Grip::Seam(drag),
                    ..
                }),
                _,
            ) => (drag.cell, drag.seam.kind, Some(drag.seam), drag.stamp),
            (_, Some(snap)) => (snap.cell, SeamKind::Split(snap.split), None, snap.stamp),
            _ => return None,
        };
        if !stamp.holds(scene.layout, cell) {
            return None;
        }
        let seam = match kind {
            SeamKind::Split(_) => scene
                .layout
                .seams_with(cell, |t| match t {
                    Tile::Window(w) => crate::floating::is_floating(w),
                    Tile::Coming(id) => scene.comings.iter().any(|c| c.id == *id && c.floating),
                })
                .into_iter()
                .find(|s| s.kind == kind)?,
            SeamKind::Fixed => held?,
        };
        let origin = scene.grid_cells.get(cell)?.loc;
        let (from, to) = scene.layout.seam_span(&seam);
        Some(match seam.side_by_side {
            true => Rectangle::new(
                (origin.x + seam.at - LINE / 2, origin.y + from).into(),
                (LINE, to - from).into(),
            ),
            false => Rectangle::new(
                (origin.x + from, origin.y + seam.at - LINE / 2).into(),
                (to - from, LINE).into(),
            ),
        })
    }
}

/// Whether a line moved from `was` to `now` reached one of `SEAM_MARKS`; leaving one does not.
fn crosses_a_mark(was: f64, now: f64) -> bool {
    SEAM_MARKS
        .iter()
        .any(|m| was != *m && (was - m) * (now - m) <= 0.0)
}

#[cfg(test)]
#[test]
fn a_line_is_felt_reaching_a_third_or_a_half_not_leaving_it() {
    assert!(crosses_a_mark(0.45, 0.55), "across a half");
    assert!(crosses_a_mark(0.6, 0.5), "onto it");
    assert!(!crosses_a_mark(0.5, 0.45), "off it, either way");
    assert!(!crosses_a_mark(0.5, 0.55));
    assert!(
        crosses_a_mark(0.3, 0.7),
        "past a third, a half and two thirds at once is one tick"
    );
    assert!(!crosses_a_mark(0.2, 0.3));
}

#[cfg(test)]
#[test]
fn a_tile_dropped_on_the_dock_leaves_as_the_setting_says() {
    let from = Rectangle::new((100.0, 200.0).into(), (400.0, 300.0).into());
    let to = Rectangle::new((650.0, 850.0).into(), (100.0, 100.0).into());
    assert_eq!(Leaving::of(DrawerDrop::None, to), None);
    assert_eq!(Leaving::of(DrawerDrop::Fade, to), Some(Leaving::Fade));
    let shrink = Leaving::of(DrawerDrop::Shrink, to).unwrap();
    assert_eq!(shrink, Leaving::Shrink(to));

    assert_eq!(shrink.drawn(from, 1.0), (from, 1.0), "as let go");
    let (half, alpha) = shrink.drawn(from, 0.5);
    assert_eq!(
        half.size,
        (250.0, 187.5).into(),
        "half way to the place's width"
    );
    assert_eq!(
        half.loc + half.size.downscale(2.0).to_point(),
        (500.0, 625.0).into(),
        "its middle half way to the place"
    );
    assert!(alpha > 0.5 && alpha < 1.0, "{alpha}");
    let (gone, alpha) = shrink.drawn(from, 0.0);
    assert_eq!(
        (gone.loc, gone.size, alpha),
        ((650.0, 862.5).into(), (100.0, 75.0).into(), 0.0),
        "as wide as the place, on its middle, faded out"
    );

    assert_eq!(Leaving::Fade.drawn(from, 0.25), (from, 0.25), "in place");
    assert_eq!(Leaving::Fade.drawn(from, -0.1), (from, 0.0));
}

/// How opaque a tile held up to `scale` is drawn.
pub fn lifted_alpha(scale: f64) -> f32 {
    1.0 - (1.0 - LIFTED_ALPHA) * ((scale - 1.0) / (LIFT - 1.0)).clamp(0.0, 1.0) as f32
}

fn lifted_elements<R>(
    renderer: &mut R,
    window: &Window,
    rect: Rectangle<f64, Logical>,
    alpha: f32,
    scale: f64,
) -> Vec<ShellElement<R>>
where
    R: crate::bake::Bake,
{
    let zoom = rect.size.w / window.geometry().size.w.max(1) as f64;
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
        if let Some(window) = self.displays.list[here.display].desk.tiles.stowed_gone(now) {
            self.drawer_stowed(&window);
        }
        let tiles = &mut self.displays.list[here.display].desk.tiles;
        let layout = self.grids.get(here.grid);
        if tiles
            .snap
            .as_ref()
            .is_some_and(|s| !s.stamp.holds(layout, s.cell))
        {
            tiles.snap = None;
        }
        let Some((at, done)) = tiles.tick(now) else {
            return;
        };
        if self
            .grids
            .get_mut(here.grid)
            .set_seam_ratio(at.cell, at.split, at.ratio)
            || done
        {
            self.relayout();
        }
    }

    pub fn tiles_elements<R>(
        &mut self,
        here: &Here,
        renderer: &mut R,
        scale: f64,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        self.parts(here, |p| {
            let Desk {
                tiles,
                shell,
                wallpaper,
                scene: scenery,
                ..
            } = &mut *p.desk;
            let scene = Scene::of(&p.cx, shell, scenery, p.drag, p.space, p.dialogs);
            tiles.render(
                &scene,
                &mut crate::surfaces::draw!(p, renderer, scale),
                wallpaper.blurred.as_deref(),
            )
        })
    }
}

impl Scene<'_> {
    /// What is under `pos` to drop `lifted` (a new window from the dock if none) on: a tile, by
    /// the part of it held over; an empty cell; a row of the overview's cell list. Nothing
    /// over the tile itself, the top bar, or the dock.
    pub fn tile_target(
        &self,
        pos: Point<f64, Logical>,
        lifted: Option<&Tile>,
        facts: impl FnOnce() -> Option<crate::overview::GridFacts>,
    ) -> Option<DropTarget> {
        let view = self.viewport.to_f64();
        if self.view == View::Home || pos.y < view.loc.y + self.insets.top as f64 {
            return None;
        }
        if lifted.is_some()
            && let Some(chip) = self
                .grid_rows(facts)
                .iter()
                .flat_map(|(_, _, chips)| chips.iter())
                .find(|c| c.rect.to_f64().contains(pos))
                .cloned()
        {
            return (chip.grid != self.grid).then(|| DropTarget {
                landing: Landing::Into(0),
                preview: chip.rect.to_f64(),
                grid: Some(chip.grid),
            });
        }
        if self.dock && pos.y > view.loc.y + view.size.h - crate::dock::height(self.band) as f64 {
            return None;
        }
        let layout = self.layout;
        let from = lifted.and_then(|t| layout.locate_tile(t));
        if self.view == View::Overview {
            for row in self.cell_rows().iter() {
                if !row.row.to_f64().contains(pos) {
                    continue;
                }
                if from.is_some_and(|(cell, _)| cell == row.index) {
                    return None;
                }
                return Some(DropTarget {
                    landing: Landing::Into(row.index),
                    preview: row.row.to_f64(),
                    grid: None,
                });
            }
        }
        let tiles = self.tiles();
        let over = tiles.iter().find(|(_, rect)| rect.contains(pos)).cloned();
        let empty = self
            .empty_cells()
            .into_iter()
            .find(|(_, r)| r.contains(pos));
        // In a gap between tiles or at their cell's edge, the nearest tile's nearest side.
        let beside = || {
            let gaps = layout.gaps();
            let reach = gaps.tile.max(gaps.edge) as f64 * self.camera.zoom(self.frame);
            (reach > 0.0).then_some(())?;
            tiles
                .iter()
                .filter_map(|(tile, rect)| {
                    let dx = (rect.loc.x - pos.x).max(pos.x - rect.loc.x - rect.size.w);
                    let dy = (rect.loc.y - pos.y).max(pos.y - rect.loc.y - rect.size.h);
                    let far = dx.max(dy);
                    (far <= reach + 1.0).then_some((far, tile, rect))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, tile, rect)| (tile.clone(), *rect))
        };
        if let Some((window, rect)) = over.or_else(|| empty.is_none().then(beside).flatten()) {
            if Some(&window) == lifted {
                return None;
            }
            let (u, v) = (
                ((pos.x - rect.loc.x) / rect.size.w).clamp(0.0, 1.0),
                ((pos.y - rect.loc.y) / rect.size.h).clamp(0.0, 1.0),
            );
            let zone = if (u - 0.5).abs() < MIDDLE && (v - 0.5).abs() < MIDDLE {
                Zone::Middle
            } else {
                let sides = [
                    (u, Dir::Left),
                    (1.0 - u, Dir::Right),
                    (v, Dir::Up),
                    (1.0 - v, Dir::Down),
                ];
                Zone::Side(
                    sides
                        .into_iter()
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, d)| d)?,
                )
            };
            let landing = layout.landing(lifted, &window, zone)?;
            let (cell, place) = layout.drop_rect(lifted, &landing)?;
            return Some(DropTarget {
                preview: self.cell_place(cell, place)?,
                landing,
                grid: None,
            });
        }
        let (cell, rect) = empty?;
        if from.is_some_and(|(c, _)| c == cell) {
            return None;
        }
        Some(DropTarget {
            landing: Landing::Into(cell),
            preview: rect,
            grid: None,
        })
    }

    /// A place in cell `cell` (cell coordinates) where the camera shows it.
    fn cell_place(&self, cell: usize, place: crate::bsp::Rect) -> Option<Rectangle<f64, Logical>> {
        let cell_rect = self.grid_cells.get(cell)?.to_f64();
        let place = place.to_f64().to_smithay();
        let rect = Rectangle::new(cell_rect.loc + place.loc, place.size);
        Some(self.zoomed(
            rect,
            cell_rect.loc + cell_rect.size.downscale(2.0).to_point(),
            Instant::now(),
        ))
    }
}
