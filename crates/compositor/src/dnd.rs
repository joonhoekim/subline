//! Drag and drop between apps: a client's wl_data_device drag follows the pointer or the finger
//! that started it with Smithay's grab. The icon goes over everything at that point; over the
//! shell (top bar, panel, dock, keyboard, banner, home, the overview) there is nothing to drop on,
//! so a drop there cancels. Escape, the source going away, a lock, the screen going off, another
//! VT and a display going away cancel. With `dnd.edge_dwell`, held at a display's edge the drag
//! moves the grid a cell that way, the way the cells always move.

use std::{
    any::Any,
    os::fd::OwnedFd,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use smithay::{
    backend::{
        input::InputTime,
        renderer::element::{
            Kind,
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            utils::RescaleRenderElement,
        },
    },
    input::{
        Seat,
        dnd::{DnDGrab, DndAction, GrabType, Source, SourceMetadata},
        pointer::{Focus, MotionEvent},
        touch::MotionEvent as TouchMotionEvent,
    },
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{IsAlive, Logical, Point, Rectangle, SERIAL_COUNTER, Serial},
    wayland::{
        compositor::{SurfaceAttributes, with_states},
        shell::wlr_layer::Layer,
    },
};
use subline_gesture::TouchEvent;
use subline_ipc::View;

use crate::bsp::Dir;
use crate::{render::ShellElement, state::Subline};

/// How long a drag stays at an edge before the cells move, and again while it stays \[잠정\].
pub const DWELL: Duration = Duration::from_millis(500);
/// How near an edge counts as at it \[잠정\].
const EDGE_MM: f64 = 6.0;

/// What the drag follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Pointer,
    Touch(u32),
}

/// The edge of the display within `margin` of `pos` in `view`, along the sides first: the way
/// the cells move for a drag waiting there.
pub fn edge_of(
    view: Rectangle<f64, Logical>,
    pos: Point<f64, Logical>,
    margin: f64,
) -> Option<Dir> {
    if !view.contains(pos) {
        return None;
    }
    let (right, bottom) = (view.loc.x + view.size.w, view.loc.y + view.size.h);
    if pos.x < view.loc.x + margin {
        Some(Dir::Left)
    } else if pos.x >= right - margin {
        Some(Dir::Right)
    } else if pos.y < view.loc.y + margin {
        Some(Dir::Up)
    } else if pos.y >= bottom - margin {
        Some(Dir::Down)
    } else {
        None
    }
}

/// Waiting at an edge: each new edge gets a token, and a timer that runs out with a token no
/// longer current (another edge, another drag) does nothing.
#[derive(Debug, Default)]
pub struct Dwell {
    side: Option<Dir>,
    token: u64,
}

static TOKENS: AtomicU64 = AtomicU64::new(1);

impl Dwell {
    /// The drag is at `side` now. Coming to an edge gives the token for its timer.
    pub fn at(&mut self, side: Option<Dir>) -> Option<u64> {
        if side == self.side {
            return None;
        }
        self.side = side;
        self.token = TOKENS.fetch_add(1, Ordering::Relaxed);
        side.map(|_| self.token)
    }

    /// The timer with `token` ran out: the edge to move towards, if the drag waits there still.
    pub fn due(&self, token: u64) -> Option<Dir> {
        if token == self.token { self.side } else { None }
    }
}

/// A drag under way.
pub struct Drag {
    pub by: By,
    /// The finger's point; the pointer's is the pointer's own.
    at: Point<f64, Logical>,
    icon: Option<WlSurface>,
    /// Where the icon stands from the point, moved by its commits.
    offset: Point<i32, Logical>,
    source: Arc<dyn IsAlive + Send + Sync>,
    /// The surface the drag was last over, to find when another comes under a still point.
    target: Option<WlSurface>,
    dwell: Dwell,
}

/// The client's source, shared with the drag so it can tell when the source is gone.
struct Shared<S>(Arc<S>);

impl<S: Source> IsAlive for Shared<S> {
    fn alive(&self) -> bool {
        self.0.alive()
    }
}

impl<S: Source> Source for Shared<S> {
    fn is_client_local(&self, target: &dyn Any) -> bool {
        self.0.is_client_local(target)
    }
    fn metadata(&self) -> Option<SourceMetadata> {
        self.0.metadata()
    }
    fn accepted(&self, mime_type: Option<String>) {
        self.0.accepted(mime_type)
    }
    fn choose_action(&self, action: DndAction) {
        self.0.choose_action(action)
    }
    fn send(&self, mime_type: &str, fd: OwnedFd) {
        self.0.send(mime_type, fd)
    }
    fn drop_performed(&self) {
        self.0.drop_performed()
    }
    fn cancel(&self) {
        self.0.cancel()
    }
    fn finished(&self) {
        self.0.finished()
    }
}

impl Subline {
    /// A client starts a drag from a press or a touch it has. Not while something modal is up.
    pub fn dnd_start<S: Source>(
        &mut self,
        source: S,
        icon: Option<WlSurface>,
        seat: Seat<Self>,
        serial: Serial,
        by: GrabType,
    ) {
        if self.modal().is_some() || self.dnd.is_some() {
            source.cancel();
            return;
        }
        let source = Arc::new(source);
        let alive: Arc<dyn IsAlive + Send + Sync> = source.clone();
        let source = Shared(source);
        let dh = self.display_handle.clone();
        let (by, at) = match by {
            GrabType::Pointer => {
                let pointer = seat.get_pointer().unwrap();
                let Some(start) = pointer.grab_start_data() else {
                    return source.cancel();
                };
                let at = start.location;
                pointer.set_grab(
                    self,
                    DnDGrab::new_pointer(&dh, start, source, seat),
                    serial,
                    Focus::Keep,
                );
                (By::Pointer, at)
            }
            GrabType::Touch => {
                let touch = seat.get_touch().unwrap();
                let Some(start) = touch.grab_start_data() else {
                    return source.cancel();
                };
                let (slot, at) = (i32::from(start.slot).max(0) as u32, start.location);
                touch.set_grab(self, DnDGrab::new_touch(&dh, start, source, seat), serial);
                (By::Touch(slot), at)
            }
        };
        tracing::debug!(?by, icon = icon.is_some(), "drag started");
        self.dnd = Some(Drag {
            by,
            at,
            icon,
            offset: Point::default(),
            source: alive,
            target: None,
            dwell: Dwell::default(),
        });
        self.request_redraw();
    }

    /// The grab ended, dropped or cancelled. Smithay holds the pointer or touch while it says
    /// so: the pointer goes by what is under it once that is let go.
    pub fn dnd_ended(&mut self) {
        if self.dnd.take().is_none() {
            return;
        }
        tracing::debug!("drag ended");
        self.request_redraw();
        self.loop_handle
            .insert_idle(|state| state.pointer_refocus());
    }

    /// Lets go of the drag under way, if there is one: its source hears it was cancelled.
    pub fn dnd_cancel(&mut self) {
        let Some(by) = self.dnd.as_ref().map(|d| d.by) else {
            return;
        };
        tracing::debug!(?by, "drag cancelled");
        match by {
            By::Pointer => {
                let time = InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
                self.seat.get_pointer().unwrap().unset_grab(
                    self,
                    SERIAL_COUNTER.next_serial(),
                    time,
                );
            }
            By::Touch(_) => self.seat.get_touch().unwrap().unset_grab(self),
        }
        // A grab that went before it said so (another took its place) leaves nothing behind.
        self.dnd_ended();
        self.pointer_refocus();
    }

    /// After clients were heard: a source that went away cancels its drag; an icon that did
    /// is no longer drawn.
    pub fn dnd_check(&mut self) {
        let Some(drag) = &mut self.dnd else { return };
        if drag.icon.as_ref().is_some_and(|icon| !icon.alive()) {
            drag.icon = None;
        }
        if !drag.source.alive() {
            self.dnd_cancel();
        }
    }

    /// What `by` moving to `pos` is over, if a drag follows it; None if none does.
    pub fn dnd_moved(
        &mut self,
        by: By,
        pos: Point<f64, Logical>,
    ) -> Option<Option<(WlSurface, Point<f64, Logical>)>> {
        let drag = self.dnd.as_mut().filter(|d| d.by == by)?;
        drag.at = pos;
        let dwells = self.settings.flag("dnd.edge_dwell");
        let side = self
            .viewport()
            .filter(|_| dwells)
            .and_then(|view| edge_of(view.to_f64(), pos, self.mm(EDGE_MM)));
        if let Some(token) = self.dnd.as_mut().unwrap().dwell.at(side) {
            self.dnd_dwell(token);
        }
        Some(self.dnd_under(pos))
    }

    /// A drag drops on clients only: over the shell there is nothing to drop on.
    fn dnd_under(&mut self, pos: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        let under = if self.modal().is_some() {
            None
        } else if let Some(over) = self.layer_surface_under(pos, &[Layer::Overlay]) {
            Some(over)
        } else if self
            .output_at(pos)
            .and_then(|o| self.with_display(&o, |s| s.shell_covers(pos)))
            .unwrap_or(true)
        {
            None
        } else {
            self.pointer_under(pos)
        };
        if let Some(drag) = &mut self.dnd {
            drag.target = under.as_ref().map(|(s, _)| s.clone());
        }
        under
    }

    /// The shell's own surfaces at `pos`, on the display at hand (the one `pos` is on), those
    /// over the windows.
    fn shell_covers(&mut self, pos: Point<f64, Logical>) -> bool {
        let Some(here) = self.here_at_hand() else {
            return true;
        };
        let view = here.viewport.to_f64();
        if self.desk().shell.panel.kind.is_some() {
            return true;
        }
        if !self.top_bar_covered(here.display) && pos.y < view.loc.y + self.top_bar_reserve() as f64
        {
            return true;
        }
        if self.osk.is_up()
            && self
                .osk_rect()
                .is_some_and(|(_, rect)| rect.to_f64().contains(pos))
        {
            return true;
        }
        let (x, y) = (
            (pos.x - view.loc.x) / view.size.w,
            (pos.y - view.loc.y) / view.size.h,
        );
        self.banner_claims(
            &here,
            TouchEvent::Down {
                slot: u32::MAX,
                x,
                y,
            },
        ) || self.dock_covers(&here, pos)
    }

    /// Waits at an edge for `token`'s time; still there then, the cells move that way and it
    /// waits again.
    fn dnd_dwell(&mut self, token: u64) {
        let _ = self
            .loop_handle
            .insert_source(Timer::from_duration(DWELL), move |_, _, state| {
                let Some(side) = state.dnd.as_ref().and_then(|d| d.dwell.due(token)) else {
                    return TimeoutAction::Drop;
                };
                if state.modal().is_some() || state.desk().shell.view != View::Cell {
                    return TimeoutAction::ToDuration(DWELL);
                }
                tracing::debug!(?side, "drag held at the edge");
                if state.layout_mut().go(side) {
                    state.relayout();
                    state.cue(crate::feedback::Cue::Tick);
                }
                TimeoutAction::ToDuration(DWELL)
            });
    }

    /// Once a frame: when the windows moved under a still drag, it hears it is over another.
    pub fn dnd_follow(&mut self) {
        let Some(drag) = &self.dnd else { return };
        let (by, at, was) = (drag.by, drag.at, drag.target.clone());
        let at = match by {
            By::Pointer => self.seat.get_pointer().unwrap().current_location(),
            By::Touch(_) => at,
        };
        let under = self.dnd_under(at);
        if under.as_ref().map(|(s, _)| s) == was.as_ref() {
            return;
        }
        let time = InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
        match by {
            By::Pointer => {
                let pointer = self.seat.get_pointer().unwrap();
                pointer.motion(
                    self,
                    under,
                    &MotionEvent {
                        location: at,
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
                pointer.frame(self);
            }
            By::Touch(slot) => {
                let touch = self.seat.get_touch().unwrap();
                touch.motion(
                    self,
                    under,
                    &TouchMotionEvent {
                        slot: Some(slot).into(),
                        location: at,
                        time,
                    },
                );
                touch.frame(self);
            }
        }
    }

    /// The icon's commit moves it by the offset its buffer was attached at.
    pub fn dnd_commit(&mut self, surface: &WlSurface) -> bool {
        let Some(drag) = self
            .dnd
            .as_mut()
            .filter(|d| d.icon.as_ref() == Some(surface))
        else {
            return false;
        };
        let delta = with_states(surface, |states| {
            states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .buffer_delta
                .take()
        });
        drag.offset += delta.unwrap_or_default();
        self.request_redraw();
        true
    }

    pub fn dnd_send_frames(&self, output: &Output, time: Duration) {
        if let Some(icon) = self.dnd.as_ref().and_then(|d| d.icon.as_ref()) {
            smithay::desktop::utils::send_frames_surface_tree(icon, output, time, None, |_, _| {
                Some(output.clone())
            });
        }
    }

    /// The icon at the point the drag follows, on the display showing `view`.
    pub fn dnd_elements<R>(
        &self,
        renderer: &mut R,
        scale: f64,
        view: Rectangle<i32, Logical>,
    ) -> Vec<ShellElement<R>>
    where
        R: crate::bake::Bake,
    {
        let Some(drag) = &self.dnd else {
            return Vec::new();
        };
        let Some(icon) = drag.icon.as_ref().filter(|i| i.alive()) else {
            return Vec::new();
        };
        let at = match drag.by {
            By::Pointer => self.seat.get_pointer().unwrap().current_location(),
            By::Touch(_) => drag.at,
        };
        if !view.to_f64().contains(at) {
            return Vec::new();
        }
        let origin = (at + drag.offset.to_f64()).to_physical_precise_round(scale);
        render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
            renderer,
            icon,
            origin,
            scale,
            1.0,
            Kind::Unspecified,
        )
        .into_iter()
        .map(|e| ShellElement::Window(RescaleRenderElement::from_element(e, origin, 1.0)))
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> Rectangle<f64, Logical> {
        Rectangle::new((0.0, 0.0).into(), (1000.0, 600.0).into())
    }

    #[test]
    fn a_side_is_near_an_edge_and_the_sides_go_first() {
        assert_eq!(edge_of(view(), (5.0, 300.0).into(), 20.0), Some(Dir::Left));
        assert_eq!(
            edge_of(view(), (990.0, 5.0).into(), 20.0),
            Some(Dir::Right),
            "a corner counts as the side"
        );
        assert_eq!(edge_of(view(), (500.0, 10.0).into(), 20.0), Some(Dir::Up));
        assert_eq!(
            edge_of(view(), (500.0, 590.0).into(), 20.0),
            Some(Dir::Down)
        );
        assert_eq!(edge_of(view(), (500.0, 300.0).into(), 20.0), None);
        assert_eq!(
            edge_of(view(), (1500.0, 300.0).into(), 20.0),
            None,
            "off the display"
        );
    }

    #[test]
    fn a_dwell_goes_off_only_while_the_drag_stays_at_the_edge() {
        let mut dwell = Dwell::default();
        assert_eq!(dwell.at(None), None);
        let token = dwell.at(Some(Dir::Right)).expect("a timer");
        assert_eq!(
            dwell.at(Some(Dir::Right)),
            None,
            "staying is not a new wait"
        );
        assert_eq!(dwell.due(token), Some(Dir::Right));
        assert_eq!(
            dwell.due(token),
            Some(Dir::Right),
            "and again while it stays"
        );
        dwell.at(None);
        assert_eq!(dwell.due(token), None, "it left");
        let again = dwell.at(Some(Dir::Right)).unwrap();
        assert_eq!(dwell.due(token), None, "an old timer does nothing");
        assert_eq!(dwell.due(again), Some(Dir::Right));
        let other = dwell.at(Some(Dir::Left)).unwrap();
        assert_eq!(dwell.due(again), None);
        assert_eq!(dwell.due(other), Some(Dir::Left));
    }
}
