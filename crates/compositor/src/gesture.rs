use std::time::Instant;

use subline_gesture::{Axis, Edge, EdgeChange, EdgeOutcome, Output, TouchEvent, projected, rubber_band};

use crate::{
    motion::{Motion, SETTLED_PX},
    state::Subline,
};

/// How the touch device's native axes sit on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchRotation {
    Normal,
    Rot90,
    Rot180,
    Rot270,
}

impl TouchRotation {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "0" => Self::Normal,
            "90" => Self::Rot90,
            "180" => Self::Rot180,
            "270" => Self::Rot270,
            _ => return None,
        })
    }

    fn apply(self, x: f64, y: f64) -> (f64, f64) {
        match self {
            Self::Normal => (x, y),
            Self::Rot90 => (1.0 - y, x),
            Self::Rot180 => (1.0 - x, 1.0 - y),
            Self::Rot270 => (y, 1.0 - x),
        }
    }

    pub fn to_screen(self, event: TouchEvent) -> TouchEvent {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let (x, y) = self.apply(x, y);
                TouchEvent::Down { slot, x, y }
            }
            TouchEvent::Motion { slot, x, y } => {
                let (x, y) = self.apply(x, y);
                TouchEvent::Motion { slot, x, y }
            }
            other => other,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Drag {
    pub axis: Axis,
    base: f64,
    past_commit: bool,
    /// Where a release now would move the focus: -1, 0 or 1.
    pub landing: isize,
}

impl Subline {
    /// Every touch, live or replayed from a trace, enters here in device coordinates.
    pub fn on_touch(&mut self, t_us: u64, event: TouchEvent) {
        let event = self.touch_rotation.to_screen(event);
        match event {
            TouchEvent::Cancel => tracing::debug!(t_us, swiping = self.recognizer.is_swiping(), "touch cancelled by the backend"),
            TouchEvent::Down { slot, x, y } => tracing::debug!(slot, x, y, before = ?self.recognizer.fingers(), "touch down"),
            TouchEvent::Up { slot } => tracing::debug!(slot, before = ?self.recognizer.fingers(), "touch up"),
            _ => {}
        }
        self.last_touch = Some((t_us, Instant::now()));
        let outputs = self.recognizer.handle(t_us, event);
        self.handle_outputs(t_us, outputs);
    }

    fn handle_outputs(&mut self, t_us: u64, outputs: Vec<Output>) {
        for output in outputs {
            match output {
                Output::Forward(event) if self.shell.control_center => self.control_center_touch(event),
                Output::Forward(event) if self.dock_claims(event) => self.dock_touch(event),
                Output::Forward(event) if self.shell.view != subline_ipc::View::Ribbon => self.shell_touch(t_us, event),
                Output::Forward(event) => self.forward_touch(t_us, event),
                Output::CancelApp => self.seat.get_touch().unwrap().cancel(self),
                Output::SwipeBegin { axis } => {
                    tracing::debug!(?axis, fingers = ?self.recognizer.fingers(), "swipe begin");
                    let now = Instant::now();
                    let motion = self.motion_mut(axis);
                    let base = motion.value(now);
                    *motion = Motion::Drag { offset: base };
                    self.drag = Some(Drag { axis, base, past_commit: false, landing: 0 });
                }
                Output::SwipeUpdate { delta } => self.swipe_update(delta),
                Output::SwipeEnd { delta, velocity } => self.swipe_end(delta, velocity),
                Output::EdgeBegin { edge } => {
                    self.edge = Some((edge, 0.0));
                    self.edge_held = false;
                }
                Output::EdgeUpdate { progress } => {
                    if let Some((edge, p)) = &mut self.edge {
                        *p = progress;
                        if *edge == Edge::Bottom && !self.edge_held && self.shell.view == subline_ipc::View::Ribbon {
                            let zoom = self.bottom_drag_zoom(progress);
                            self.camera.drag(zoom);
                        }
                    }
                }
                Output::EdgeChange(EdgeChange::Threshold { .. }) => self.haptic("tick"),
                Output::EdgeChange(EdgeChange::Hold { armed }) => {
                    self.edge_held = armed;
                    if armed {
                        self.haptic("tick");
                        // Show what a release now gives: the ribbon from afar (4장).
                        let omega = self.recognizer.config.spring_omega;
                        let now = Instant::now();
                        self.camera.release(now, omega);
                        self.camera.aim(crate::render::OVERVIEW_ZOOM, now, omega);
                    } else {
                        self.camera.aim(self.camera_target(), Instant::now(), self.recognizer.config.spring_omega);
                    }
                }
                Output::EdgeEnd { outcome } => {
                    let Some((edge, _)) = self.edge.take() else { continue };
                    self.camera.release(Instant::now(), self.recognizer.config.spring_omega);
                    self.edge_outcome(outcome);
                    self.emit(subline_ipc::Event::EdgeEnded {
                        edge: match edge {
                            Edge::Top => subline_ipc::EdgeKind::Top,
                            Edge::Bottom => subline_ipc::EdgeKind::Bottom,
                        },
                        outcome: match outcome {
                            EdgeOutcome::Cancel => subline_ipc::EdgeOutcome::Cancel,
                            EdgeOutcome::Dock => subline_ipc::EdgeOutcome::Dock,
                            EdgeOutcome::Home => subline_ipc::EdgeOutcome::Home,
                            EdgeOutcome::Overview => subline_ipc::EdgeOutcome::Overview,
                            EdgeOutcome::Strip => subline_ipc::EdgeOutcome::Strip,
                            EdgeOutcome::ControlCenter => subline_ipc::EdgeOutcome::ControlCenter,
                        },
                    });
                }
            }
        }
    }

    fn swipe_update(&mut self, delta: f64) {
        let Some(mut drag) = self.drag else { return };
        let extent = self.extent(drag.axis);
        let px = delta * extent;
        let (step, has_neighbor) = self.step(drag.axis, px);
        let offset = if has_neighbor { px } else { rubber_band(px, extent * 0.1) };
        if let Motion::Drag { offset: o } = self.motion_mut(drag.axis) {
            *o = drag.base + offset;
        }
        let past = has_neighbor && px.abs() > step * self.recognizer.config.commit_fraction;
        drag.landing = if past { if px < 0.0 { 1 } else { -1 } } else { 0 };
        if past != drag.past_commit {
            drag.past_commit = past;
            self.haptic("tick");
        }
        self.drag = Some(drag);
        self.relayout();
    }

    fn swipe_end(&mut self, delta: f64, velocity: f64) {
        let Some(drag) = self.drag.take() else { return };
        let config = &self.recognizer.config;
        let (omega, fraction) = (config.spring_omega, config.commit_fraction);
        let extent = self.extent(drag.axis);
        let projection = projected(delta, velocity, config.projection_decel_s) * extent;
        let (step, has_neighbor) = self.step(drag.axis, projection);
        let committed = has_neighbor && projection.abs() > step * fraction;
        // Content follows the fingers, so dragging left brings in what is to the right.
        let towards = if projection < 0.0 { 1 } else { -1 };
        if committed {
            match drag.axis {
                Axis::Horizontal => self.ribbon.focus_column(towards),
                Axis::Vertical => self.ribbon.focus_workspace(towards),
            };
        }
        let release_velocity = if has_neighbor { velocity * extent } else { 0.0 };
        self.motion_mut(drag.axis).release(release_velocity, Instant::now(), omega);
        tracing::debug!(?drag.axis, delta, velocity, projection, step, committed, "swipe end");
        self.emit(subline_ipc::Event::SwipeEnded {
            axis: match drag.axis {
                Axis::Horizontal => subline_ipc::SwipeAxis::Horizontal,
                Axis::Vertical => subline_ipc::SwipeAxis::Vertical,
            },
            committed,
        });
        self.relayout();
    }

    /// Distance to the neighbor in the direction of `px`, and whether there is one.
    fn step(&self, axis: Axis, px: f64) -> (f64, bool) {
        let towards = if px < 0.0 { 1 } else { -1 };
        match axis {
            Axis::Horizontal => match self.ribbon.neighbor_column_width(towards) {
                Some(width) => (width.pixels(self.extent(axis) as i32) as f64, true),
                None => (self.extent(axis), false),
            },
            Axis::Vertical => (self.extent(axis), self.ribbon.has_neighbor_workspace(towards)),
        }
    }

    /// Past the dock threshold the current window shrinks toward its place in the ribbon,
    /// reaching the overview's zoom 60 mm further up [잠정].
    fn bottom_drag_zoom(&self, progress: f64) -> f64 {
        let config = &self.recognizer.config;
        let past = progress * config.screen_mm.1 - config.dock_threshold_mm;
        let t = (past / 60.0).clamp(0.0, 1.0);
        1.0 - t * (1.0 - crate::render::OVERVIEW_ZOOM)
    }

    pub fn extent(&self, axis: Axis) -> f64 {
        let size = self
            .space
            .outputs()
            .next()
            .and_then(|o| self.space.output_geometry(o))
            .map_or((1, 1), |g| (g.size.w, g.size.h));
        match axis {
            Axis::Horizontal => size.0 as f64,
            Axis::Vertical => size.1 as f64,
        }
    }

    pub fn motion_mut(&mut self, axis: Axis) -> &mut Motion {
        match axis {
            Axis::Horizontal => &mut self.motion.0,
            Axis::Vertical => &mut self.motion.1,
        }
    }

    /// Advances springs; called once per output frame.
    pub fn tick_motion(&mut self) {
        // Touch timestamps use the device's clock, so extrapolate from the last event.
        if let Some((t_us, at)) = self.last_touch {
            let outputs = self.recognizer.tick(t_us + at.elapsed().as_micros() as u64);
            self.handle_outputs(t_us, outputs);
        }
        let now = Instant::now();
        self.camera.tick(now);
        let moving = (self.motion.0.is_moving(), self.motion.1.is_moving());
        self.motion.0.tick(now, SETTLED_PX);
        self.motion.1.tick(now, SETTLED_PX);
        if moving != (false, false) {
            self.relayout();
        }
    }

    pub fn haptic(&mut self, pattern: &str) {
        // TODO(P5): play through the force-feedback motor (3장 햅틱).
        tracing::debug!(pattern, "haptic");
    }
}
