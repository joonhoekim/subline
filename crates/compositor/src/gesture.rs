use std::time::{Duration, Instant};

use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use subline_gesture::{Axis, Edge, EdgeOutcome, Output, TopStages, TouchEvent, projected, rubber_band};
use subline_ipc::{Action, View};

use crate::bsp::Dir;
use crate::{motion::Motion, shell::TopZone, state::Subline};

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
enum GestureBound {
    None,
    /// Towards the cell that way.
    Cell(Dir),
    /// Out a level: the ribbon to the overview, the overview to the whole grid.
    Overview,
    /// In a level.
    LeaveOverview,
    /// Fires once on release.
    Action(Action),
}

/// The way into the next cell along `axis`, `towards` it (1) or back (-1).
pub fn dir_of(axis: Axis, towards: isize) -> Dir {
    match (axis, towards > 0) {
        (Axis::Horizontal, true) => Dir::Right,
        (Axis::Horizontal, false) => Dir::Left,
        (Axis::Vertical, true) => Dir::Down,
        (Axis::Vertical, false) => Dir::Up,
    }
}

/// How far past the dock threshold a pull from the bottom edge shows home whole.
const HOME_REVEAL_MM: f64 = 25.0;

pub(crate) fn axis_of(dir: Dir) -> (Axis, isize) {
    match dir.delta() {
        (dx, 0) => (Axis::Horizontal, dx),
        (_, dy) => (Axis::Vertical, dy),
    }
}

/// `gain` turns the recognizer's delta into this motion's own: the fraction of the screen the
/// ribbon has moved along `axis`.
#[derive(Debug, Clone, Copy)]
pub struct Drag {
    pub axis: Axis,
    base: f64,
    gain: f64,
    /// The fraction of a step a release must carry it to move on.
    commit: f64,
    past_commit: bool,
    /// It has pushed past the grid's end.
    blocked: bool,
    /// Where a release now would move the focus: -1, 0 or 1.
    pub landing: isize,
}

/// A gesture the shell follows by itself rather than by moving the ribbon.
#[derive(Debug, Clone, Copy)]
pub enum Swipe {
    Zoom(ZoomSwipe),
    Action(ActionSwipe),
}

/// A gesture moving the camera a level in or out: the ribbon, the overview, the whole grid.
/// `gain` turns the recognizer's delta into half the zoom's change.
#[derive(Debug, Clone, Copy)]
pub struct ZoomSwipe {
    from: Level,
    to: Level,
    base: f64,
    gain: f64,
    /// The fraction of the way from `from` to `to` a release must carry it to get there.
    commit: f64,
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
    /// The displays a finger acts on draw again, before and after: a finger landing brings its
    /// display to hand.
    pub fn on_touch(&mut self, t_us: u64, event: TouchEvent) {
        self.redraw_where_input_is();
        self.on_touch_routed(t_us, event);
        self.redraw_where_input_is();
    }

    fn on_touch_routed(&mut self, t_us: u64, event: TouchEvent) {
        if self.input_pad_takes(event) {
            self.input_pad_touch(t_us, event);
            return;
        }
        if event == TouchEvent::Cancel {
            self.input_pad_cancel();
        }
        // The pad's strip and panels: its display at hand for the finger, the keyboard elsewhere.
        if let Some(pad) = self.input_pad_shell(event) {
            self.with_display_at(pad, |s| s.on_touch_here(t_us, event));
            return;
        }
        self.on_touch_here(t_us, event);
    }

    fn on_touch_here(&mut self, t_us: u64, event: TouchEvent) {
        // A touch acts on the display it lands on: its grid, its shell. Further fingers join it.
        if matches!(event, TouchEvent::Down { .. }) {
            self.cursor.visible = false;
            let device = self.touch_device.take();
            let touched = device.and_then(|d| self.touch_display_of(&d)).or_else(|| self.touch_displays().first().copied());
            if let Some(i) = touched
                && !self.touching()
            {
                self.focus_display(i);
            }
        }
        // Nothing new starts while the screen turns; lifts still go through.
        if self.rotation.turning && matches!(event, TouchEvent::Down { .. } | TouchEvent::Motion { .. }) {
            return;
        }
        // The rotation is the main display's; a touch monitor stands as it is.
        let event = self.turned_touch(self.current_index().unwrap_or(0), event);
        match event {
            TouchEvent::Cancel => tracing::debug!(t_us, swiping = self.recognizer.is_swiping(), "touch cancelled by the backend"),
            TouchEvent::Down { slot, x, y } => tracing::debug!(slot, x, y, before = ?self.recognizer.fingers(), "touch down"),
            TouchEvent::Up { slot } => tracing::debug!(slot, before = ?self.recognizer.fingers(), "touch up"),
            _ => {}
        }
        let outputs = self.recognizer.handle(t_us, event);
        self.handle_outputs(t_us, outputs);
        self.touch_hold_arm();
    }

    /// The app's motion held back for the decision window goes out as the window ends, not with
    /// the next event: a finger that stops is not left behind. Only libinput's events are on
    /// the clock the timer keeps.
    fn touch_hold_arm(&mut self) {
        if !self.caps.libinput || self.touches.hold_armed {
            return;
        }
        let Some(until) = self.recognizer.held_until() else { return };
        let now = self.monotonic().as_micros() as u64;
        let wait = Duration::from_micros(until.saturating_sub(now) + 1_000);
        self.touches.hold_armed = true;
        let _ = self.loop_handle.insert_source(Timer::from_duration(wait), |_, _, state| {
            state.touches.hold_armed = false;
            let t_us = state.monotonic().as_micros() as u64;
            let out = state.recognizer.release_held(t_us);
            if !out.is_empty() {
                state.redraw_where_input_is();
                state.handle_outputs(t_us, out);
            }
            state.touch_hold_arm();
            TimeoutAction::Drop
        });
    }

    /// Every finger, and the pointer pressed on the shell, lets go of whatever holds it, as when
    /// the backend cancels the touch: a lock coming mid-gesture leaves nothing half done under it.
    pub fn touch_cancel_all(&mut self) {
        self.shell_pointer = false;
        let clock = if self.caps.libinput { self.monotonic() } else { self.start_time.elapsed() };
        self.on_touch(clock.as_micros() as u64, TouchEvent::Cancel);
    }

    pub fn handle_outputs(&mut self, t_us: u64, outputs: Vec<Output>) {
        if let Some(modal) = self.modal() {
            let lock = modal == crate::surfaces::ModalKind::Lock;
            for output in outputs {
                match output {
                    Output::Forward(event) => self.surfaces_touch(t_us, event),
                    Output::Late { t_us, event } => self.surfaces_touch(t_us, event),
                    Output::CancelApp => self.surfaces_touch(t_us, TouchEvent::Cancel),
                    // Only the bottom edge, and only to unlock: it brings up the keyboard.
                    Output::EdgeBegin { edge: Edge::Bottom, .. } if lock => self.edge = Some((Edge::Bottom, 0.0)),
                    Output::EdgeUpdate { progress } if lock && self.edge.is_some() => self.lock_edge(t_us, Some(progress), false),
                    Output::EdgeEnd { .. } if lock && self.edge.take().is_some() => self.lock_edge(t_us, None, true),
                    _ => {}
                }
            }
            return;
        }
        let mut outputs = outputs.into_iter().peekable();
        while let Some(output) = outputs.next() {
            match output {
                Output::Forward(event) => self.surfaces_touch(t_us, event),
                Output::Late { t_us, event } => self.surfaces_touch(t_us, event),
                Output::CancelApp => {
                    self.touch_focus_restore();
                    self.surfaces_touch(t_us, TouchEvent::Cancel);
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
                    let zoom = self.desk().camera.view_zoom(Instant::now());
                    self.gesture_begin(fingers, gesture, height, zoom / (spread * height));
                }
                Output::SwipeUpdate { delta } => match self.swipe {
                    Some(Swipe::Zoom(_)) => self.zoom_swipe_update(delta),
                    Some(Swipe::Action(_)) => self.action_swipe_update(delta),
                    None => self.swipe_update(delta),
                },
                Output::SwipeEnd { delta, velocity } => match self.swipe {
                    Some(Swipe::Zoom(_)) => self.zoom_swipe_end(delta, velocity),
                    Some(Swipe::Action(_)) => self.action_swipe_end(delta, velocity),
                    None => self.swipe_end(delta, velocity),
                },
                Output::EdgeBegin { edge, along } => {
                    self.edge = Some((edge, 0.0));
                    if edge == Edge::Top {
                        let zone = self.top_zone_at(along);
                        self.top_zone = Some(zone);
                        self.top_unseen = !self.strip_shown_at_hand();
                        if let TopZone::Left { .. } = zone {
                            self.recognizer.set_top_stages(TopStages::Zoom { whole: self.whole_stage() });
                            if !self.desk().shell.whole {
                                self.whole_pan_reset();
                            }
                        }
                    }
                }
                Output::EdgeUpdate { progress } => {
                    if let Some((edge, p)) = &mut self.edge {
                        *p = progress;
                        let edge = *edge;
                        if edge == Edge::Bottom && self.desk().shell.view == subline_ipc::View::Home {
                            self.empty_edge_drag(progress);
                        }
                        if edge == Edge::Bottom && self.desk().shell.view == subline_ipc::View::Ribbon {
                            let (zoom, presence) = self.bottom_drag_camera(progress);
                            self.desk_mut().camera.drag(zoom, presence);
                        }
                        if edge == Edge::Top {
                            self.top_edge_drag(progress);
                        }
                        if edge == Edge::Right {
                            self.osk_edge_drag(progress);
                        }
                    }
                }
                Output::EdgeChange(_) => self.cue(crate::feedback::Cue::Tick),
                Output::EdgeEnd { outcome, velocity } => {
                    let Some((edge, progress)) = self.edge.take() else { continue };
                    let zoom_velocity = match (edge, self.top_zone) {
                        (Edge::Bottom, _) if self.desk().shell.view == View::Ribbon => carried(|p| Some(self.bottom_drag_camera(p).0), progress, velocity),
                        (Edge::Top, Some(TopZone::Left { .. })) => carried(|p| self.left_pull_zoom(p), progress, velocity),
                        _ => 0.0,
                    };
                    self.displays.desk_mut().camera.release(zoom_velocity, Instant::now(), self.recognizer.config.spring_omega);
                    let followed = if edge == Edge::Right { self.osk_edge_let_go(progress, velocity) } else { None };
                    let view = self.desk().shell.view;
                    self.edge_outcome(if followed.is_some() { EdgeOutcome::Cancel } else { outcome }, progress, velocity);
                    // In another view the lifts of fingers resting beside the edge's would go to its
                    // surface, never to the app holding them. The cancel's motion skips the claims.
                    if self.desk().shell.view != view {
                        for output in self.recognizer.drop_app() {
                            match output {
                                Output::Forward(event) => self.forward_touch(t_us, event),
                                _ => self.surfaces_touch(t_us, TouchEvent::Cancel),
                            }
                        }
                    }
                    let outcome = match followed {
                        Some(true) => EdgeOutcome::Keyboard,
                        Some(false) => EdgeOutcome::Cancel,
                        None => outcome,
                    };
                    if edge == Edge::Bottom {
                        self.dock_release(progress, velocity);
                    }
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
                            EdgeOutcome::Whole => subline_ipc::EdgeOutcome::Whole,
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
    fn gesture_bound(&self, fingers: usize, gesture: Gesture) -> GestureBound {
        let counts: &[&str] = if fingers >= 4 { &["four", "three"] } else { &["three"] };
        let action = |count: &str, gesture: Gesture| {
            let name = self.settings.choice(&format!("gestures.{count}.{}", gesture.name()));
            serde_json::from_value::<Action>(name.into()).ok()
        };
        for count in counts {
            if self.desk().shell.view == View::Overview && action(count, gesture.mirror()) == Some(Action::Overview) {
                return GestureBound::LeaveOverview;
            }
            return match action(count, gesture) {
                None => GestureBound::None,
                Some(Action::Overview) if !self.can_zoom_out() => continue,
                Some(Action::Overview) => GestureBound::Overview,
                Some(Action::FocusColumnRight) => GestureBound::Cell(Dir::Right),
                Some(Action::FocusColumnLeft) => GestureBound::Cell(Dir::Left),
                Some(Action::FocusWorkspaceDown) => GestureBound::Cell(Dir::Down),
                Some(Action::FocusWorkspaceUp) => GestureBound::Cell(Dir::Up),
                Some(action) => GestureBound::Action(action),
            };
        }
        GestureBound::None
    }

    /// `travel`: pixels the fingers go per unit of the recognizer's delta; `zoom_per_px`: how much
    /// the camera's zoom follows each of those pixels.
    fn gesture_begin(&mut self, fingers: usize, gesture: Gesture, travel: f64, zoom_per_px: f64) {
        let bound = self.gesture_bound(fingers, gesture);
        tracing::debug!(fingers, ?gesture, ?bound, "gesture begin");
        let along = gesture.sign() * travel;
        // A touchpad's travel is no distance on the screen: its commit stays a fraction.
        let on_screen = !self.touchpad.pad.is_active();
        let commit_over = |s: &Self, px: f64| {
            let config = &s.recognizer.config;
            if on_screen { config.commit_of(px / s.mm(1.0)) } else { config.commit_fraction }
        };
        // Content follows the fingers, so going towards the next cell moves the grid back.
        let gain = |axis, towards: isize| -(towards as f64) * along / self.extent(axis);
        match bound {
            GestureBound::None => {}
            GestureBound::Cell(dir) => {
                let (axis, towards) = axis_of(dir);
                let commit = commit_over(self, self.extent(axis));
                self.drag_begin(axis, gain(axis, towards), commit);
                self.leave_empty_home();
            }
            GestureBound::Overview | GestureBound::LeaveOverview => {
                let sign = if bound == GestureBound::Overview { -1.0 } else { 1.0 };
                let gain = sign * along * zoom_per_px / 2.0;
                let from = match self.desk().shell.view {
                    View::Overview if self.desk().shell.whole && !self.overview_fits() => Level::Whole,
                    View::Overview => Level::Overview,
                    _ => Level::Ribbon,
                };
                let to = match (from, bound) {
                    (Level::Ribbon, _) => Level::Overview,
                    (Level::Overview, GestureBound::Overview) => Level::Whole,
                    (Level::Overview, _) => Level::Ribbon,
                    (Level::Whole, _) => Level::Overview,
                };
                if to == Level::Whole || from == Level::Ribbon {
                    self.whole_pan_reset();
                }
                // A pinch keeps the content under the fingers whatever the screen's size.
                let pinch = matches!(gesture, Gesture::PinchIn | Gesture::PinchOut);
                let span = (self.level_zoom(to) - self.level_zoom(from)).abs() / zoom_per_px;
                let commit = if pinch { self.recognizer.config.commit_fraction } else { commit_over(self, span) };
                self.swipe = Some(Swipe::Zoom(ZoomSwipe { from, to, base: self.desk().camera.view_zoom(Instant::now()), gain, commit }));
            }
            GestureBound::Action(action) => {
                let mm = along * self.recognizer.config.screen_mm.1 / self.extent(Axis::Vertical);
                self.swipe = Some(Swipe::Action(ActionSwipe { action, mm, past: false }));
            }
        }
    }

    /// From an empty cell's home the neighbors come in as on the ribbon.
    fn leave_empty_home(&mut self) {
        if self.desk().shell.view == View::Home && self.layout().active_is_empty() {
            self.desk_mut().shell.view = View::Ribbon;
            self.shell_changed();
        }
    }

    pub(crate) fn drag_begin(&mut self, axis: Axis, gain: f64, commit: f64) {
        let base = self.pan_drag(axis);
        self.drag = Some(Drag { axis, base, gain, commit, past_commit: false, blocked: false, landing: 0 });
    }

    fn action_swipe_update(&mut self, delta: f64) {
        let limit = self.recognizer.config.action_mm;
        let Some(Swipe::Action(swipe)) = &mut self.swipe else { return };
        let past = delta * swipe.mm > limit;
        if past != swipe.past {
            swipe.past = past;
            self.cue(crate::feedback::Cue::Tick);
        }
    }

    fn action_swipe_end(&mut self, delta: f64, velocity: f64) {
        let Some(Swipe::Action(swipe)) = self.swipe.take() else { return };
        let config = &self.recognizer.config;
        let committed = projected(delta, velocity, config.projection_decel_s) * swipe.mm > config.action_mm;
        tracing::debug!(?swipe.action, delta, velocity, committed, "action swipe end");
        if committed {
            if !swipe.past {
                self.cue(crate::feedback::Cue::Tick);
            }
            self.perform(swipe.action);
        }
    }

    pub(crate) fn swipe_update(&mut self, delta: f64) {
        let Some(mut drag) = self.drag else { return };
        let delta = delta * drag.gain;
        let extent = self.extent(drag.axis);
        let px = delta * extent;
        let (step, has_neighbor) = self.step(drag.axis, px);
        let offset = if has_neighbor { px } else { rubber_band(px, extent * crate::theme::GIVE) };
        if let Motion::Drag { offset: o } = self.motion_mut(drag.axis) {
            *o = drag.base + offset;
        }
        if !has_neighbor && !drag.blocked && px.abs() > self.mm(self.recognizer.config.move_threshold_mm) {
            drag.blocked = true;
            self.move_blocked(dir_of(drag.axis, if px < 0.0 { 1 } else { -1 }), false);
        }
        let past = has_neighbor && px.abs() > step * drag.commit;
        drag.landing = if past { if px < 0.0 { 1 } else { -1 } } else { 0 };
        if past != drag.past_commit {
            drag.past_commit = past;
            self.cue(crate::feedback::Cue::Tick);
        }
        // The drag is a motion that moves: the frame's tick lays the windows out at it. The dock
        // fades with it from the first step, however fast the steps come.
        self.drag = Some(drag);
        self.dock_fade_tick(Instant::now());
        self.request_redraw();
    }

    pub(crate) fn swipe_end(&mut self, delta: f64, velocity: f64) {
        let Some(drag) = self.drag.take() else { return };
        let (delta, velocity) = (delta * drag.gain, velocity * drag.gain);
        let config = &self.recognizer.config;
        let (omega, fraction) = (config.spring_omega, drag.commit);
        let extent = self.extent(drag.axis);
        let projection = projected(delta, velocity, config.projection_decel_s) * extent;
        let (step, has_neighbor) = self.step(drag.axis, projection);
        let committed = has_neighbor && projection.abs() > step * fraction;
        // Content follows the fingers, so dragging left brings in what is to the right.
        let towards = if projection < 0.0 { 1 } else { -1 };
        if committed {
            self.layout_mut().go(dir_of(drag.axis, towards));
        }
        let release_velocity = if has_neighbor { velocity * extent } else { 0.0 };
        self.motion_mut(drag.axis).release(release_velocity, Instant::now(), omega);
        if !committed {
            self.shell_changed();
        }
        self.desk_mut().overview.landing = true;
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
        match self.desk().shell.view {
            View::Ribbon | View::Home => true,
            View::Overview => !self.desk().shell.whole && self.whole_stage(),
        }
    }

    fn level_zoom(&self, level: Level) -> f64 {
        match level {
            Level::Ribbon => 1.0,
            Level::Overview => self.overview_rest(),
            Level::Whole => self.whole_zoom().unwrap_or(self.overview_zoom()),
        }
    }

    fn zoom_swipe_at(&self, delta: f64) -> f64 {
        let Some(Swipe::Zoom(swipe)) = self.swipe else { return 1.0 };
        let zoom = swipe.base + 2.0 * delta * swipe.gain;
        let (a, b) = (self.level_zoom(swipe.from), self.level_zoom(swipe.to));
        let over = zoom - zoom.clamp(a.min(b), a.max(b));
        zoom - over + rubber_band(over, (a - b).abs() * crate::theme::GIVE)
    }

    fn zoom_swipe_update(&mut self, delta: f64) {
        let zoom = self.zoom_swipe_at(delta);
        self.desk_mut().camera.drag(zoom, 1.0);
    }

    fn zoom_swipe_end(&mut self, delta: f64, velocity: f64) {
        let config = &self.recognizer.config;
        let Some(Swipe::Zoom(swipe)) = self.swipe else { return };
        let (omega, fraction, decel) = (config.spring_omega, swipe.commit, config.projection_decel_s);
        let (delta, velocity) = (delta * swipe.gain, velocity * swipe.gain);
        let projected = swipe.base + 2.0 * projected(delta, velocity, decel);
        let (from, to) = (self.level_zoom(swipe.from), self.level_zoom(swipe.to));
        let committed = (projected - from) / (to - from) > fraction;
        let level = if committed { swipe.to } else { swipe.from };
        self.swipe = None;
        self.desk_mut().camera.release(2.0 * velocity, Instant::now(), omega);
        tracing::debug!(delta, velocity, projected, committed, ?level, "zoom swipe end");
        match level {
            Level::Ribbon => self.set_view(View::Ribbon),
            Level::Overview => self.set_view(View::Overview),
            Level::Whole => self.set_whole(),
        }
    }

    fn step(&self, axis: Axis, px: f64) -> (f64, bool) {
        let towards = if px < 0.0 { 1 } else { -1 };
        (self.extent(axis), self.layout().has_cell(dir_of(axis, towards)))
    }

    /// Past the dock threshold, where it goes home, the window shrinks and fades as home's camera
    /// has it, all the way `HOME_REVEAL_MM` further on. With the overview stage the window shrinks
    /// toward its ribbon place from the dock threshold, reaching the overview's zoom 10 mm short of
    /// the home threshold; from there the ribbon fades out over 20 mm.
    fn bottom_drag_camera(&self, progress: f64) -> (f64, f64) {
        let config = &self.recognizer.config;
        let mm = progress * config.screen_mm.1;
        if config.bottom_overview {
            let settled = config.home_mm - 10.0;
            let shrink = ((mm - config.dock_threshold_mm) / (settled - config.dock_threshold_mm)).clamp(0.0, 1.0);
            let fade = ((mm - settled) / 20.0).clamp(0.0, 1.0);
            return (1.0 - shrink * (1.0 - self.overview_rest()), 1.0 - fade);
        }
        let home = ((mm - config.dock_threshold_mm) / HOME_REVEAL_MM).clamp(0.0, 1.0);
        (1.0 - home * (1.0 - self.overview_zoom()), 1.0 - home)
    }

    pub fn extent(&self, axis: Axis) -> f64 {
        let size = self
            .viewport()
            .map_or((1, 1), |g| (g.size.w, g.size.h));
        match axis {
            Axis::Horizontal => size.0 as f64,
            Axis::Vertical => size.1 as f64,
        }
    }

    pub fn motion_mut(&mut self, axis: Axis) -> &mut Motion {
        match axis {
            Axis::Horizontal => &mut self.desk_mut().motion.0,
            Axis::Vertical => &mut self.desk_mut().motion.1,
        }
    }

    pub fn tick_motion(&mut self) {
        let now = Instant::now();
        self.frame = now;
        let moving = self.displays_tick(now);
        let osk = self.osk.is_moving();
        self.surfaces_tick(now);
        if moving || osk {
            self.reposition();
        }
        // The ticks moved what is laid out; drawing lays it out anew.
        self.layouts_changed();
    }
}

/// How fast what `at` maps from the progress changes while the progress goes at `velocity`,
/// measured on the side it is heading to, past any kink.
pub fn carried(mut at: impl FnMut(f64) -> Option<f64>, progress: f64, velocity: f64) -> f64 {
    let step = 1e-3_f64.copysign(velocity);
    match (at(progress), at(progress + step)) {
        (Some(a), Some(b)) => (b - a) / step * velocity,
        _ => 0.0,
    }
}
