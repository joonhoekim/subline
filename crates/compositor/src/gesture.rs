use std::time::Instant;

use subline_gesture::{
    Axis, Edge, EdgeAction, EdgeZone, Ladder, Output, TouchEvent, projected, rubber_band,
};
use subline_ipc::{Action, EdgeOutcome, View};

use crate::bsp::Dir;
use crate::{motion::Motion, state::Subline};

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
    /// Out a level: the cell view to the overview, the overview to the whole grid.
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

/// What the stage a pull landed on is, for the thing it pulls.
fn landed(
    action: EdgeAction,
    outcome: subline_gesture::EdgeOutcome,
    config: &subline_gesture::Config,
) -> EdgeOutcome {
    let stage = match outcome {
        subline_gesture::EdgeOutcome::Tap => return EdgeOutcome::Tap,
        subline_gesture::EdgeOutcome::Stage(stage) => stage,
    };
    match (action, stage) {
        (_, 0) => EdgeOutcome::Cancel,
        (EdgeAction::DockHome, 1) => EdgeOutcome::Dock,
        (EdgeAction::DockHome, 2) if config.bottom_overview => EdgeOutcome::Overview,
        (EdgeAction::DockHome, _) => EdgeOutcome::Home,
        (EdgeAction::Zoom, 1) => EdgeOutcome::Overview,
        (EdgeAction::Zoom, _) => EdgeOutcome::Whole,
        (EdgeAction::Notifications | EdgeAction::ControlCenter, 1) => EdgeOutcome::TopBar,
        (EdgeAction::Notifications, _) => EdgeOutcome::Notifications,
        (EdgeAction::ControlCenter, _) => EdgeOutcome::ControlCenter,
        (EdgeAction::Keyboard, _) => EdgeOutcome::Keyboard,
        (EdgeAction::Drawer, _) => EdgeOutcome::Drawer,
        (EdgeAction::Once, _) => EdgeOutcome::Action,
    }
}

pub(crate) fn axis_of(dir: Dir) -> (Axis, isize) {
    match dir.delta() {
        (dx, 0) => (Axis::Horizontal, dx),
        (_, dy) => (Axis::Vertical, dy),
    }
}

/// A pull in from an edge zone under way: where it began, what it does and how far it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgePull {
    pub zone: EdgeZone,
    pub action: EdgeAction,
    pub progress: f64,
}

/// `gain` turns the recognizer's delta into this motion's own: the fraction of the screen the
/// cell view has moved along `axis`.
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

/// A gesture the shell follows by itself rather than by moving the cell view.
#[derive(Debug, Clone, Copy)]
pub enum Swipe {
    Zoom(ZoomSwipe),
    Action(ActionSwipe),
}

/// A gesture moving the camera a level in or out: the cell view, the overview, the whole grid.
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
    Cell,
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
        // The pad's top bar and panels: its display at hand for the finger, the keyboard elsewhere.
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
            let touched = device
                .and_then(|d| self.touch_display_of(&d))
                .or_else(|| self.touch_displays().first().copied());
            if let Some(i) = touched
                && !self.touching()
            {
                self.focus_display(i);
            }
        }
        // Nothing new starts while the screen turns; lifts still go through.
        if self.rotation.turning
            && matches!(event, TouchEvent::Down { .. } | TouchEvent::Motion { .. })
        {
            return;
        }
        // The rotation is the main display's; a touch monitor stands as it is.
        let event = self.turned_touch(self.current_index().unwrap_or(0), event);
        match event {
            TouchEvent::Cancel => tracing::debug!(
                t_us,
                swiping = self.recognizer.is_swiping(),
                "touch cancelled by the backend"
            ),
            TouchEvent::Down { slot, x, y } => {
                tracing::debug!(slot, x, y, before = ?self.recognizer.fingers(), "touch down")
            }
            TouchEvent::Up { slot } => {
                tracing::debug!(slot, before = ?self.recognizer.fingers(), "touch up")
            }
            _ => {}
        }
        let outputs = self.recognizer.handle(t_us, event);
        self.handle_outputs(t_us, outputs);
    }

    /// Every finger, and the pointer pressed on the shell, lets go of whatever holds it, as when
    /// the backend cancels the touch: a lock coming mid-gesture leaves nothing half done under it.
    pub fn touch_cancel_all(&mut self) {
        self.shell_pointer = false;
        let clock = if self.caps.libinput {
            self.monotonic()
        } else {
            self.start_time.elapsed()
        };
        self.on_touch(clock.as_micros() as u64, TouchEvent::Cancel);
    }

    pub fn handle_outputs(&mut self, t_us: u64, outputs: Vec<Output>) {
        if let Some(modal) = self.modal() {
            self.drawer_pull_drop();
            let lock = modal == crate::surfaces::ModalKind::Lock;
            for output in outputs {
                match output {
                    Output::Forward(event) => self.surfaces_touch(t_us, event),
                    Output::Late { t_us, event } => self.surfaces_touch(t_us, event),
                    Output::CancelApp => self.surfaces_touch(t_us, TouchEvent::Cancel),
                    // Only the bottom edge, and only to unlock: it brings up the keyboard.
                    Output::EdgeBegin {
                        edge: edge @ Edge::Bottom,
                        zone,
                        action,
                        ..
                    } if lock => {
                        self.edge = Some(EdgePull {
                            zone: EdgeZone { edge, zone },
                            action,
                            progress: 0.0,
                        })
                    }
                    Output::EdgeUpdate { progress } if lock && self.edge.is_some() => {
                        self.lock_edge(t_us, Some(progress), false)
                    }
                    Output::EdgeEnd { .. } if lock && self.edge.take().is_some() => {
                        self.lock_edge(t_us, None, true)
                    }
                    Output::EdgeBegin { .. }
                    | Output::SwipeBegin { .. }
                    | Output::PinchBegin { .. }
                        if lock =>
                    {
                        self.cue(crate::feedback::Cue::Refused)
                    }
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
                    self.gesture_begin(
                        fingers,
                        gesture,
                        self.extent(axis),
                        2.0 / self.extent(Axis::Vertical),
                    );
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
                Output::EdgeBegin {
                    edge,
                    zone,
                    action,
                    along,
                } => {
                    self.edge = Some(EdgePull {
                        zone: EdgeZone { edge, zone },
                        action,
                        progress: 0.0,
                    });
                    if edge == Edge::Top {
                        self.top_zone = Some(self.top_zone_at(along));
                        self.top_unseen = !self.top_bar_shown_at_hand();
                    }
                    if action == EdgeAction::Keyboard && self.osk.is_up() {
                        self.recognizer
                            .set_ladder(Ladder::keyboard(&self.recognizer.config, false));
                    }
                    if action == EdgeAction::Drawer {
                        self.drawer_pull_begin(EdgeZone { edge, zone });
                    }
                    if action == EdgeAction::Zoom {
                        self.recognizer
                            .set_ladder(Ladder::zoom(&self.recognizer.config, self.whole_stage()));
                        if !self.desk().shell.whole {
                            self.whole_pan_reset();
                        }
                    }
                }
                Output::EdgeUpdate { progress } => {
                    if let Some(pull) = &mut self.edge {
                        pull.progress = progress;
                        let action = pull.action;
                        match action {
                            EdgeAction::DockHome if self.desk().shell.view == View::Home => {
                                self.empty_edge_drag(progress)
                            }
                            EdgeAction::DockHome if self.desk().shell.view == View::Cell => {
                                let (zoom, presence) = self.bottom_drag_camera(progress);
                                self.desk_mut().camera.drag(zoom, presence);
                            }
                            EdgeAction::DockHome => {}
                            EdgeAction::Zoom
                            | EdgeAction::Notifications
                            | EdgeAction::ControlCenter => self.top_edge_drag(action, progress),
                            EdgeAction::Keyboard => self.osk_edge_drag(progress),
                            EdgeAction::Drawer => self.drawer_pull(progress),
                            EdgeAction::Once => {}
                        }
                    }
                }
                Output::EdgeChange(_) => self.cue(crate::feedback::Cue::Tick),
                Output::EdgeEnd { outcome, velocity } => {
                    let Some(EdgePull {
                        zone,
                        action,
                        progress,
                    }) = self.edge.take()
                    else {
                        continue;
                    };
                    let zoom_velocity = match action {
                        EdgeAction::DockHome if self.desk().shell.view == View::Cell => {
                            carried(|p| Some(self.bottom_drag_camera(p).0), progress, velocity)
                        }
                        EdgeAction::Zoom => carried(|p| self.left_pull_zoom(p), progress, velocity),
                        _ => 0.0,
                    };
                    self.displays.desk_mut().camera.release(
                        zoom_velocity,
                        Instant::now(),
                        self.recognizer.config.spring_omega,
                    );
                    let outcome = landed(action, outcome, &self.recognizer.config);
                    // A keyboard that came in with the finger goes on from where it is, not toggled.
                    let followed = action == EdgeAction::Keyboard
                        && self.osk_edge_let_go(outcome == EdgeOutcome::Keyboard, velocity);
                    let view = self.desk().shell.view;
                    self.edge_outcome(
                        Some(action),
                        if followed {
                            EdgeOutcome::Cancel
                        } else {
                            outcome
                        },
                        progress,
                        velocity,
                    );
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
                    if action == EdgeAction::DockHome {
                        self.dock_release(progress, velocity);
                    }
                    // A drawer out already was pulled by nothing: its zone did nothing.
                    let outcome = if action == EdgeAction::Drawer {
                        let opens = outcome == EdgeOutcome::Drawer;
                        if opens
                            && self.drawers.pulling()
                            && progress * self.recognizer.config.screen_mm.1
                                < self.recognizer.config.action_mm
                        {
                            self.cue(crate::feedback::Cue::Tick);
                        }
                        if self.drawer_pull_end(opens, velocity) && opens {
                            EdgeOutcome::Drawer
                        } else {
                            EdgeOutcome::Cancel
                        }
                    } else {
                        outcome
                    };
                    if outcome == EdgeOutcome::Action
                        && let Some(bound) =
                            self.edge_bounds[zone.edge as usize][zone.zone as usize].clone()
                    {
                        // Carried there without the finger crossing the stop: the tick it missed.
                        let config = &self.recognizer.config;
                        if progress * config.screen_mm.1 < config.action_mm {
                            self.cue(crate::feedback::Cue::Tick);
                        }
                        self.perform_bound(bound);
                    }
                    self.emit(subline_ipc::Event::EdgeEnded {
                        edge: match zone.edge {
                            Edge::Top => subline_ipc::EdgeKind::Top,
                            Edge::Bottom => subline_ipc::EdgeKind::Bottom,
                            Edge::Left => subline_ipc::EdgeKind::Left,
                            Edge::Right => subline_ipc::EdgeKind::Right,
                        },
                        zone: zone.name().to_owned(),
                        outcome,
                    });
                }
            }
        }
    }

    /// What `[gestures]` binds the gesture to here. Bound to the overview, it zooms out a level;
    /// its mirror in the overview zooms back in one. A four-finger gesture whose action cannot be
    /// done here does what three fingers would.
    fn gesture_bound(&self, fingers: usize, gesture: Gesture) -> GestureBound {
        let counts: &[&str] = if fingers >= 4 {
            &["four", "three"]
        } else {
            &["three"]
        };
        let action = |count: &str, gesture: Gesture| {
            let name = self
                .settings
                .choice(&format!("gestures.{count}.{}", gesture.name()));
            serde_json::from_value::<Action>(name.into()).ok()
        };
        for count in counts {
            if self.desk().shell.view == View::Overview
                && action(count, gesture.mirror()) == Some(Action::Overview)
            {
                return GestureBound::LeaveOverview;
            }
            return match action(count, gesture) {
                None => GestureBound::None,
                Some(Action::Overview) if !self.can_zoom_out() => continue,
                Some(Action::Overview) => GestureBound::Overview,
                Some(Action::FocusRight) => GestureBound::Cell(Dir::Right),
                Some(Action::FocusLeft) => GestureBound::Cell(Dir::Left),
                Some(Action::FocusDown) => GestureBound::Cell(Dir::Down),
                Some(Action::FocusUp) => GestureBound::Cell(Dir::Up),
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
            if on_screen {
                config.commit_of(px / s.mm(1.0))
            } else {
                config.commit_fraction
            }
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
                let sign = if bound == GestureBound::Overview {
                    -1.0
                } else {
                    1.0
                };
                let gain = sign * along * zoom_per_px / 2.0;
                let from = match self.desk().shell.view {
                    View::Overview if self.desk().shell.whole && !self.overview_fits() => {
                        Level::Whole
                    }
                    View::Overview => Level::Overview,
                    _ => Level::Cell,
                };
                let to = match (from, bound) {
                    (Level::Cell, _) => Level::Overview,
                    (Level::Overview, GestureBound::Overview) => Level::Whole,
                    (Level::Overview, _) => Level::Cell,
                    (Level::Whole, _) => Level::Overview,
                };
                if to == Level::Whole || from == Level::Cell {
                    self.whole_pan_reset();
                }
                // A pinch keeps the content under the fingers whatever the screen's size.
                let pinch = matches!(gesture, Gesture::PinchIn | Gesture::PinchOut);
                let span = (self.level_zoom(to) - self.level_zoom(from)).abs() / zoom_per_px;
                let commit = if pinch {
                    self.recognizer.config.commit_fraction
                } else {
                    commit_over(self, span)
                };
                self.swipe = Some(Swipe::Zoom(ZoomSwipe {
                    from,
                    to,
                    base: self.desk().camera.view_zoom(Instant::now()),
                    gain,
                    commit,
                }));
            }
            GestureBound::Action(action) => {
                let mm = along * self.recognizer.config.screen_mm.1 / self.extent(Axis::Vertical);
                self.swipe = Some(Swipe::Action(ActionSwipe {
                    action,
                    mm,
                    past: false,
                }));
            }
        }
    }

    /// From an empty cell's home the neighbors come in as on the cell view.
    fn leave_empty_home(&mut self) {
        if self.desk().shell.view == View::Home && self.layout().active_is_empty() {
            self.desk_mut().shell.view = View::Cell;
            self.shell_changed();
        }
    }

    pub(crate) fn drag_begin(&mut self, axis: Axis, gain: f64, commit: f64) {
        let base = self.pan_drag(axis);
        self.drag = Some(Drag {
            axis,
            base,
            gain,
            commit,
            past_commit: false,
            blocked: false,
            landing: 0,
        });
    }

    fn action_swipe_update(&mut self, delta: f64) {
        let limit = self.recognizer.config.action_mm;
        let Some(Swipe::Action(swipe)) = &mut self.swipe else {
            return;
        };
        let past = delta * swipe.mm > limit;
        if past != swipe.past {
            swipe.past = past;
            self.cue(crate::feedback::Cue::Tick);
        }
    }

    fn action_swipe_end(&mut self, delta: f64, velocity: f64) {
        let Some(Swipe::Action(swipe)) = self.swipe.take() else {
            return;
        };
        let config = &self.recognizer.config;
        let committed =
            projected(delta, velocity, config.projection_decel_s) * swipe.mm > config.action_mm;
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
        let offset = if has_neighbor {
            px
        } else {
            rubber_band(px, extent * crate::theme::GIVE)
        };
        if let Motion::Drag { offset: o } = self.motion_mut(drag.axis) {
            *o = drag.base + offset;
        }
        if !has_neighbor
            && !drag.blocked
            && px.abs() > self.mm(self.recognizer.config.move_threshold_mm)
        {
            drag.blocked = true;
            self.move_blocked(dir_of(drag.axis, if px < 0.0 { 1 } else { -1 }), false);
        }
        let past = has_neighbor && px.abs() > step * drag.commit;
        drag.landing = if past {
            if px < 0.0 { 1 } else { -1 }
        } else {
            0
        };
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
        self.motion_mut(drag.axis)
            .release(release_velocity, Instant::now(), omega);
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
            View::Cell | View::Home => true,
            View::Overview => !self.desk().shell.whole && self.whole_stage(),
        }
    }

    fn level_zoom(&self, level: Level) -> f64 {
        match level {
            Level::Cell => 1.0,
            Level::Overview => self.overview_rest(),
            Level::Whole => self.whole_zoom().unwrap_or(self.overview_zoom()),
        }
    }

    fn zoom_swipe_at(&self, delta: f64) -> f64 {
        let Some(Swipe::Zoom(swipe)) = self.swipe else {
            return 1.0;
        };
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
        let Some(Swipe::Zoom(swipe)) = self.swipe else {
            return;
        };
        let (omega, fraction, decel) =
            (config.spring_omega, swipe.commit, config.projection_decel_s);
        let (delta, velocity) = (delta * swipe.gain, velocity * swipe.gain);
        let projected = swipe.base + 2.0 * projected(delta, velocity, decel);
        let (from, to) = (self.level_zoom(swipe.from), self.level_zoom(swipe.to));
        let committed = (projected - from) / (to - from) > fraction;
        let level = if committed { swipe.to } else { swipe.from };
        self.swipe = None;
        self.desk_mut()
            .camera
            .release(2.0 * velocity, Instant::now(), omega);
        tracing::debug!(
            delta,
            velocity,
            projected,
            committed,
            ?level,
            "zoom swipe end"
        );
        match level {
            Level::Cell => self.set_view(View::Cell),
            Level::Overview => self.set_view(View::Overview),
            Level::Whole => self.set_whole(),
        }
    }

    fn step(&self, axis: Axis, px: f64) -> (f64, bool) {
        let towards = if px < 0.0 { 1 } else { -1 };
        (
            self.extent(axis),
            self.layout().has_cell(dir_of(axis, towards)),
        )
    }

    /// The zoom and the presence of the windows a pull to the dock and home has come to. Past
    /// the dock, where it goes home, the window shrinks and fades as home's camera has it. With
    /// the overview stage it shrinks toward its place in the cell view until the overview has
    /// settled, and from there the cell view fades out to home.
    fn bottom_drag_camera(&self, progress: f64) -> (f64, f64) {
        let config = &self.recognizer.config;
        let depth = Ladder::dock_home(config).depth(progress * config.screen_mm.1);
        let past = |stage: f64| (depth - stage).clamp(0.0, 1.0);
        if config.bottom_overview {
            return (
                1.0 - past(1.0) * (1.0 - self.overview_rest()),
                1.0 - past(2.0),
            );
        }
        // Home as a panel comes over the windows where they are.
        let zoom = if self.home_panel().is_some() {
            1.0
        } else {
            1.0 - past(1.0) * (1.0 - self.overview_zoom())
        };
        (zoom, 1.0 - past(1.0))
    }

    pub fn extent(&self, axis: Axis) -> f64 {
        let size = self.viewport().map_or((1, 1), |g| (g.size.w, g.size.h));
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

#[cfg(test)]
mod tests {
    use super::Gesture;

    #[test]
    fn every_gesture_key_built_is_a_choice_knob() {
        let all = [
            Gesture::Left,
            Gesture::Right,
            Gesture::Up,
            Gesture::Down,
            Gesture::PinchIn,
            Gesture::PinchOut,
        ];
        for gesture in all {
            // A gesture added fails to compile here until it is in `all` too.
            match gesture {
                Gesture::Left
                | Gesture::Right
                | Gesture::Up
                | Gesture::Down
                | Gesture::PinchIn
                | Gesture::PinchOut => {}
            }
        }
        let mut missing = Vec::new();
        for count in ["three", "four"] {
            for gesture in all.into_iter().chain(all.map(Gesture::mirror)) {
                let key = format!("gestures.{count}.{}", gesture.name());
                if !subline_config::Knob::get(&key)
                    .is_some_and(|k| matches!(k.kind, subline_config::Kind::Choice(_)))
                {
                    missing.push(key);
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
    }
}
