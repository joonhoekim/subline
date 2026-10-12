use std::time::Instant;

use subline_gesture::{Axis, Edge, EdgeOutcome, Output, TouchEvent, projected, rubber_band};
use subline_ipc::{Action, View};

use crate::{
    motion::{Motion, SETTLED_PX},
    state::Subline,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    Normal,
    Rot90,
    Rot180,
    Rot270,
}

impl Rotation {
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

/// A three- or four-finger gesture, as `[gestures]` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Left,
    Right,
    Up,
    Down,
    PinchIn,
    PinchOut,
}

impl Gesture {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
            Self::PinchIn => "pinch_in",
            Self::PinchOut => "pinch_out",
        }
    }

    fn mirror(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Up => Self::Down,
            Self::Down => Self::Up,
            Self::PinchIn => Self::PinchOut,
            Self::PinchOut => Self::PinchIn,
        }
    }

    /// The sign of the recognizer's delta going this way.
    fn sign(self) -> f64 {
        match self {
            Self::Left | Self::Up | Self::PinchIn => -1.0,
            Self::Right | Self::Down | Self::PinchOut => 1.0,
        }
    }
}

/// What a gesture does where it began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    None,
    /// Towards the next column (1) or the previous one (-1).
    Column(isize),
    Workspace(isize),
    /// Out a level: the ribbon to the overview, the overview to the whole grid.
    Overview,
    /// In a level.
    LeaveOverview,
    /// Fires once on release.
    Action(Action),
}

/// `gain` turns the recognizer's delta into this motion's own: the fraction of the screen the
/// ribbon has moved along `axis`.
#[derive(Debug, Clone, Copy)]
pub struct Drag {
    pub axis: Axis,
    base: f64,
    gain: f64,
    past_commit: bool,
    /// Where a release now would move the focus: -1, 0 or 1.
    pub landing: isize,
}

/// A gesture moving the camera a level in or out: the ribbon, the overview, the whole grid.
/// `gain` turns the recognizer's delta into half the zoom's change.
#[derive(Debug, Clone, Copy)]
pub struct ZoomSwipe {
    from: Level,
    to: Level,
    base: f64,
    gain: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Ribbon,
    Overview,
    Whole,
}

/// A gesture bound to a one-off action. `mm`: how far the fingers have gone that way per unit
/// of the recognizer's delta.
#[derive(Debug, Clone, Copy)]
pub struct ActionSwipe {
    action: Action,
    mm: f64,
    past: bool,
}

impl Subline {
    /// Every touch, live or replayed from a trace, enters here in device coordinates.
    pub fn on_touch(&mut self, t_us: u64, event: TouchEvent) {
        self.request_redraw();
        // A touch acts on the display it lands on: its grid, its shell.
        if matches!(event, TouchEvent::Down { .. }) {
            let device = self.touch_device.take();
            let touched = device.and_then(|d| self.touch_screen_of(&d)).or_else(|| self.touch_screens().first().copied());
            if let Some(i) = touched {
                self.focus_display(i);
            }
        }
        // Nothing new starts while the screen turns; lifts still go through.
        if self.rotation.turning && matches!(event, TouchEvent::Down { .. } | TouchEvent::Motion { .. }) {
            return;
        }
        // The rotation is the main display's; a touch monitor stands as it is.
        let event = if self.on_main() { self.rotation.current.to_screen(event) } else { event };
        match event {
            TouchEvent::Cancel => tracing::debug!(t_us, swiping = self.recognizer.is_swiping(), "touch cancelled by the backend"),
            TouchEvent::Down { slot, x, y } => tracing::debug!(slot, x, y, before = ?self.recognizer.fingers(), "touch down"),
            TouchEvent::Up { slot } => tracing::debug!(slot, before = ?self.recognizer.fingers(), "touch up"),
            _ => {}
        }
        let outputs = self.recognizer.handle(t_us, event);
        self.handle_outputs(t_us, outputs);
    }

    pub fn handle_outputs(&mut self, t_us: u64, outputs: Vec<Output>) {
        if self.greeter.is_some() {
            for output in outputs {
                match output {
                    Output::Forward(event) if self.osk_claims(event) => self.osk_touch(event),
                    Output::Forward(event) => self.greeter_touch(event),
                    _ => {}
                }
            }
            return;
        }
        let mut outputs = outputs.into_iter().peekable();
        while let Some(output) = outputs.next() {
            match output {
                Output::Forward(event) if self.banner_claims(event) => self.banner_touch(t_us, event),
                Output::Forward(event) if self.panel_claims(event) => self.panel_touch(t_us, event),
                Output::Forward(event) if self.osk_claims(event) => self.osk_touch(event),
                Output::Forward(event) if self.dock_claims(event) => self.dock_touch(t_us, event),
                Output::Forward(event) if self.tiles_claims(event) => self.tiles_touch(t_us, event),
                Output::Forward(event) if self.shell.view != subline_ipc::View::Ribbon => self.shell_touch(t_us, event),
                Output::Forward(event) => self.forward_touch(t_us, event),
                Output::CancelApp => {
                    self.seat.get_touch().unwrap().cancel(self);
                    self.tiles_touch(t_us, TouchEvent::Cancel);
                    self.shell_touch(t_us, TouchEvent::Cancel);
                }
                Output::SwipeBegin { axis, fingers } => {
                    tracing::debug!(?axis, fingers, slots = ?self.recognizer.fingers(), "swipe begin");
                    let first = match outputs.peek() {
                        Some(Output::SwipeUpdate { delta }) => *delta,
                        _ => 0.0,
                    };
                    let gesture = match (axis, first < 0.0) {
                        (Axis::Horizontal, true) => Gesture::Left,
                        (Axis::Horizontal, false) => Gesture::Right,
                        (Axis::Vertical, true) => Gesture::Up,
                        (Axis::Vertical, false) => Gesture::Down,
                    };
                    // The window's lower edge stays under the fingers: zoom about the center moves
                    // it by half the screen height per unit.
                    self.gesture_begin(fingers, gesture, self.extent(axis), 2.0 / self.extent(Axis::Vertical));
                }
                Output::PinchBegin { fingers, spread } => {
                    tracing::debug!(fingers, spread, slots = ?self.recognizer.fingers(), "pinch begin");
                    let gesture = match outputs.peek() {
                        Some(Output::SwipeUpdate { delta }) if *delta < 0.0 => Gesture::PinchIn,
                        _ => Gesture::PinchOut,
                    };
                    // Zooming by the spread's ratio keeps the content under the fingers.
                    let height = self.extent(Axis::Vertical);
                    let zoom = self.camera.zoom(Instant::now());
                    self.gesture_begin(fingers, gesture, height, zoom / (spread * height));
                }
                Output::SwipeUpdate { delta } if self.zoom_swipe.is_some() => self.zoom_swipe_update(delta),
                Output::SwipeUpdate { delta } if self.action_swipe.is_some() => self.action_swipe_update(delta),
                Output::SwipeUpdate { delta } => self.swipe_update(delta),
                Output::SwipeEnd { delta, velocity } if self.zoom_swipe.is_some() => self.zoom_swipe_end(delta, velocity),
                Output::SwipeEnd { delta, velocity } if self.action_swipe.is_some() => self.action_swipe_end(delta, velocity),
                Output::SwipeEnd { delta, velocity } => self.swipe_end(delta, velocity),
                Output::EdgeBegin { edge, along } => {
                    self.edge = Some((edge, 0.0));
                    if edge == Edge::Top {
                        self.shell.top_zone = Some(self.top_zone_at(along));
                    }
                }
                Output::EdgeUpdate { progress } => {
                    if let Some((edge, p)) = &mut self.edge {
                        *p = progress;
                        let edge = *edge;
                        if edge == Edge::Bottom && self.shell.view == subline_ipc::View::Home {
                            self.empty_edge_drag(progress);
                        }
                        if edge == Edge::Bottom && self.shell.view == subline_ipc::View::Ribbon {
                            let (zoom, presence) = self.bottom_drag_camera(progress);
                            self.camera.drag(zoom, presence);
                        }
                        if edge == Edge::Top {
                            self.top_edge_drag(progress);
                        }
                    }
                }
                // With no windows the bottom edge has no stages to pass.
                Output::EdgeChange(_) if self.edge.is_some_and(|(e, _)| e == Edge::Bottom) && !self.has_windows() => {}
                Output::EdgeChange(_) => self.haptic("tick"),
                Output::EdgeEnd { outcome } => {
                    let Some((edge, _)) = self.edge.take() else { continue };
                    self.camera.release(0.0, Instant::now(), self.recognizer.config.spring_omega);
                    self.edge_outcome(outcome);
                    self.emit(subline_ipc::Event::EdgeEnded {
                        edge: match edge {
                            Edge::Top => subline_ipc::EdgeKind::Top,
                            Edge::Bottom => subline_ipc::EdgeKind::Bottom,
                            Edge::Right => subline_ipc::EdgeKind::Right,
                        },
                        outcome: match outcome {
                            EdgeOutcome::Cancel => subline_ipc::EdgeOutcome::Cancel,
                            EdgeOutcome::Tap => subline_ipc::EdgeOutcome::Tap,
                            EdgeOutcome::Dock => subline_ipc::EdgeOutcome::Dock,
                            EdgeOutcome::Home => subline_ipc::EdgeOutcome::Home,
                            EdgeOutcome::Overview => subline_ipc::EdgeOutcome::Overview,
                            EdgeOutcome::Strip => subline_ipc::EdgeOutcome::Strip,
                            EdgeOutcome::ControlCenter => subline_ipc::EdgeOutcome::ControlCenter,
                            EdgeOutcome::Keyboard => subline_ipc::EdgeOutcome::Keyboard,
                        },
                    });
                }
            }
        }
    }

    /// What `[gestures]` binds the gesture to here. Bound to the overview, it zooms out a level;
    /// its mirror in the overview zooms back in one. A four-finger gesture whose action cannot be
    /// done here does what three fingers would.
    fn gesture_bound(&self, fingers: usize, gesture: Gesture) -> Bound {
        let counts: &[&str] = if fingers >= 4 { &["four", "three"] } else { &["three"] };
        let action = |count: &str, gesture: Gesture| {
            let name = self.settings.choice(&format!("gestures.{count}.{}", gesture.name()));
            serde_json::from_value::<Action>(name.into()).ok()
        };
        for count in counts {
            if self.shell.view == View::Overview && action(count, gesture.mirror()) == Some(Action::Overview) {
                return Bound::LeaveOverview;
            }
            return match action(count, gesture) {
                None => Bound::None,
                Some(Action::Overview) if !self.can_zoom_out() => continue,
                Some(Action::Overview) => Bound::Overview,
                Some(Action::FocusColumnRight) => Bound::Column(1),
                Some(Action::FocusColumnLeft) => Bound::Column(-1),
                Some(Action::FocusWorkspaceDown) => Bound::Workspace(1),
                Some(Action::FocusWorkspaceUp) => Bound::Workspace(-1),
                Some(action) => Bound::Action(action),
            };
        }
        Bound::None
    }

    /// `travel`: pixels the fingers go per unit of the recognizer's delta; `zoom_per_px`: how much
    /// the camera's zoom follows each of those pixels.
    fn gesture_begin(&mut self, fingers: usize, gesture: Gesture, travel: f64, zoom_per_px: f64) {
        let bound = self.gesture_bound(fingers, gesture);
        tracing::debug!(fingers, ?gesture, ?bound, "gesture begin");
        let along = gesture.sign() * travel;
        // Content follows the fingers, so going towards the next column moves the ribbon back.
        let gain = |axis, towards: isize| -(towards as f64) * along / self.extent(axis);
        match bound {
            Bound::None => {}
            Bound::Column(towards) => {
                self.drag_begin(Axis::Horizontal, gain(Axis::Horizontal, towards));
                if self.ribbon.grid().is_some() {
                    self.leave_empty_home();
                }
            }
            Bound::Workspace(towards) => {
                self.drag_begin(Axis::Vertical, gain(Axis::Vertical, towards));
                self.leave_empty_home();
            }
            Bound::Overview | Bound::LeaveOverview => {
                let sign = if bound == Bound::Overview { -1.0 } else { 1.0 };
                let gain = sign * along * zoom_per_px / 2.0;
                let from = match self.shell.view {
                    View::Overview if self.shell.whole => Level::Whole,
                    View::Overview => Level::Overview,
                    _ => Level::Ribbon,
                };
                let to = match (from, bound) {
                    (Level::Ribbon, _) => Level::Overview,
                    (Level::Overview, Bound::Overview) => Level::Whole,
                    (Level::Overview, _) => Level::Ribbon,
                    (Level::Whole, _) => Level::Overview,
                };
                if to == Level::Whole {
                    self.whole_pan_reset();
                }
                self.zoom_swipe = Some(ZoomSwipe { from, to, base: self.camera.zoom(Instant::now()), gain });
            }
            Bound::Action(action) => {
                let mm = along * self.recognizer.config.screen_mm.1 / self.extent(Axis::Vertical);
                self.action_swipe = Some(ActionSwipe { action, mm, past: false });
            }
        }
    }

    /// From an empty workspace's or cell's home the neighbors come in as on the ribbon.
    fn leave_empty_home(&mut self) {
        if self.shell.view == View::Home && self.ribbon.kept() && self.ribbon.active_is_empty() {
            self.shell.view = View::Ribbon;
            self.shell_changed();
        }
    }

    fn drag_begin(&mut self, axis: Axis, gain: f64) {
        let motion = self.motion_mut(axis);
        let base = motion.value(Instant::now());
        *motion = Motion::Drag { offset: base };
        self.drag = Some(Drag { axis, base, gain, past_commit: false, landing: 0 });
    }

    fn action_swipe_update(&mut self, delta: f64) {
        let limit = self.recognizer.config.action_mm;
        let Some(swipe) = &mut self.action_swipe else { return };
        let past = delta * swipe.mm > limit;
        if past != swipe.past {
            swipe.past = past;
            self.haptic("tick");
        }
    }

    fn action_swipe_end(&mut self, delta: f64, velocity: f64) {
        let Some(swipe) = self.action_swipe.take() else { return };
        let config = &self.recognizer.config;
        let committed = projected(delta, velocity, config.projection_decel_s) * swipe.mm > config.action_mm;
        tracing::debug!(?swipe.action, delta, velocity, committed, "action swipe end");
        if committed {
            if !swipe.past {
                self.haptic("tick");
            }
            self.perform(swipe.action);
        }
    }

    fn swipe_update(&mut self, delta: f64) {
        let Some(mut drag) = self.drag else { return };
        let delta = delta * drag.gain;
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
        let (delta, velocity) = (delta * drag.gain, velocity * drag.gain);
        let config = &self.recognizer.config;
        let (omega, fraction) = (config.spring_omega, config.commit_fraction);
        let extent = self.extent(drag.axis);
        let projection = projected(delta, velocity, config.projection_decel_s) * extent;
        let (step, has_neighbor) = self.step(drag.axis, projection);
        let committed = has_neighbor && projection.abs() > step * fraction;
        // Content follows the fingers, so dragging left brings in what is to the right.
        let towards = if projection < 0.0 { 1 } else { -1 };
        if committed {
            self.ribbon.go(drag.axis == Axis::Horizontal, towards);
        }
        let release_velocity = if has_neighbor { velocity * extent } else { 0.0 };
        self.motion_mut(drag.axis).release(release_velocity, Instant::now(), omega);
        if !committed && self.ribbon.kept() {
            self.shell_changed();
        }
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

    fn can_zoom_out(&self) -> bool {
        match self.shell.view {
            View::Ribbon => self.has_windows(),
            View::Overview => !self.shell.whole && self.whole_zoom().is_some(),
            View::Home => false,
        }
    }

    fn level_zoom(&self, level: Level) -> f64 {
        match level {
            Level::Ribbon => 1.0,
            Level::Overview => self.overview_zoom(),
            Level::Whole => self.whole_zoom().unwrap_or(self.overview_zoom()),
        }
    }

    fn zoom_swipe_at(&self, delta: f64) -> f64 {
        let Some(swipe) = self.zoom_swipe else { return 1.0 };
        let zoom = swipe.base + 2.0 * delta * swipe.gain;
        let (a, b) = (self.level_zoom(swipe.from), self.level_zoom(swipe.to));
        let over = zoom - zoom.clamp(a.min(b), a.max(b));
        zoom - over + rubber_band(over, (a - b).abs() * 0.1)
    }

    fn zoom_swipe_update(&mut self, delta: f64) {
        self.camera.drag(self.zoom_swipe_at(delta), 1.0);
    }

    fn zoom_swipe_end(&mut self, delta: f64, velocity: f64) {
        let config = &self.recognizer.config;
        let (omega, fraction, decel) = (config.spring_omega, config.commit_fraction, config.projection_decel_s);
        let Some(swipe) = self.zoom_swipe else { return };
        let (delta, velocity) = (delta * swipe.gain, velocity * swipe.gain);
        let projected = swipe.base + 2.0 * projected(delta, velocity, decel);
        let (from, to) = (self.level_zoom(swipe.from), self.level_zoom(swipe.to));
        let committed = (projected - from) / (to - from) > fraction;
        let level = if committed { swipe.to } else { swipe.from };
        self.zoom_swipe = None;
        self.camera.release(2.0 * velocity, Instant::now(), omega);
        tracing::debug!(delta, velocity, projected, committed, ?level, "zoom swipe end");
        match level {
            Level::Ribbon => self.set_view(View::Ribbon),
            Level::Overview => self.set_view(View::Overview),
            Level::Whole => self.set_whole(),
        }
    }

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

    /// From the dock threshold the window shrinks toward its ribbon place, reaching the overview's
    /// zoom 10 mm short of the home threshold; from there the ribbon fades out over 20 mm.
    fn bottom_drag_camera(&self, progress: f64) -> (f64, f64) {
        let config = &self.recognizer.config;
        let mm = progress * config.screen_mm.1;
        let settled = config.home_mm - 10.0;
        let shrink = ((mm - config.dock_threshold_mm) / (settled - config.dock_threshold_mm)).clamp(0.0, 1.0);
        let fade = ((mm - settled) / 20.0).clamp(0.0, 1.0);
        (1.0 - shrink * (1.0 - self.overview_zoom()), 1.0 - fade)
    }

    pub fn extent(&self, axis: Axis) -> f64 {
        let size = self
            .view()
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

    pub fn tick_motion(&mut self) {
        let now = Instant::now();
        self.frame = now;
        let moving = self.desks_tick(now);
        let osk = self.osk.is_moving();
        self.osk.tick(now);

        self.home.tick(now);
        self.launch_tick(now);
        self.notes_tick(now);
        self.cc_tick();
        if moving || osk {
            self.relayout();
        }
    }

    /// The display at hand's own motion; whether its ribbon was moving.
    pub fn desk_tick(&mut self, now: Instant) -> bool {
        self.camera.tick(now);
        self.shell.panel.tick(now);
        self.empty_tick(now);
        self.overview_tick(now);
        self.dock_tick(now);
        self.highlight_tick(now);
        self.tiles_tick(now);
        let moving = self.motion.0.is_moving() || self.motion.1.is_moving();
        self.motion.0.tick(now, SETTLED_PX);
        self.motion.1.tick(now, SETTLED_PX);
        moving
    }

    pub fn haptic(&mut self, pattern: &str) {
        let on = match pattern {
            "key" => self.settings.flag("haptics.keys"),
            _ => self.settings.flag("haptics.enabled"),
        };
        tracing::debug!(pattern, on, "haptic");
        if on {
            self.haptics.play(pattern);
        }
    }
}
