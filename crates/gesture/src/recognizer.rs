use std::{collections::BTreeMap, ops::ControlFlow};

use crate::{
    Edge, EdgeAction, EdgeChange, EdgeDrag, EdgeOutcome, EdgeZone, Ladder, Splits, TouchEvent,
    VelocityTracker, Zone,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub screen_mm: (f64, f64),
    pub shell_fingers: usize,
    /// The last shell finger must land this soon after the first one.
    pub decision_window_us: u64,
    pub move_threshold_mm: f64,
    /// The fingers' spread must change this much, and more than their centroid travels, for a pinch.
    pub pinch_threshold_mm: f64,
    pub velocity_window_us: u64,
    /// Release projection: position + velocity × this.
    pub projection_decel_s: f64,
    /// Fraction of the step the projection must pass to commit.
    pub commit_fraction: f64,
    /// But no further than this: a big screen asks no longer a swipe than a small one.
    pub commit_mm: f64,
    pub spring_omega: f64,
    /// Touches starting this close to the top edge belong to the shell at once; at the bottom
    /// edge only once they go up.
    pub edge_mm: f64,
    /// The top edge's zone, which also covers the top bar so a tap anywhere on it is the shell's.
    pub top_edge_mm: f64,
    pub dock_threshold_mm: f64,
    /// The bottom edge has an overview stage between the dock and home, which starts at `home_mm`.
    pub bottom_overview: bool,
    pub home_mm: f64,
    pub control_center_mm: f64,
    /// An edge drag released closer than this to the edge does nothing.
    pub edge_cancel_mm: f64,
    /// A bottom-edge release this fast upward is a flick home; this fast downward cancels. The
    /// top edge's zoom takes it the other way round.
    pub edge_flick_mm_s: f64,
    /// A zooming top-edge drag released past these opens the overview, then the whole grid.
    pub top_overview_mm: f64,
    pub top_whole_mm: f64,
    /// Where each edge's zones meet.
    pub zones: Splits,
    /// What each zone does, by edge and zone; a zone with none leaves its touches to the app.
    pub zone_actions: [[Option<EdgeAction>; 3]; 4],
    pub keyboard_mm: f64,
    /// A gesture bound to a one-off action fires when released past this.
    pub action_mm: f64,
    /// Off, a touch at an edge is an app's like any other: another shell may own the edges.
    pub edges: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Config {
    /// The recognizer as it comes, which the settings' defaults are.
    pub const DEFAULT: Self = Self {
        screen_mm: (189.5, 118.4),
        shell_fingers: 3,
        decision_window_us: 60_000,
        move_threshold_mm: 3.0,
        pinch_threshold_mm: 3.0,
        velocity_window_us: 100_000,
        projection_decel_s: 0.4,
        commit_fraction: 0.5,
        commit_mm: 20.0,
        spring_omega: 20.0,
        edge_mm: 3.5,
        top_edge_mm: 5.0,
        dock_threshold_mm: 25.0,
        bottom_overview: false,
        home_mm: 50.0,
        control_center_mm: 40.0,
        edge_cancel_mm: 2.0,
        edge_flick_mm_s: 300.0,
        top_overview_mm: 10.0,
        top_whole_mm: 50.0,
        zones: Splits::DEFAULT,
        zone_actions: EdgeAction::defaults(),
        keyboard_mm: 10.0,
        action_mm: 15.0,
        edges: true,
    };

    pub fn action_of(&self, zone: EdgeZone) -> Option<EdgeAction> {
        self.zone_actions[zone.edge as usize][zone.zone as usize]
    }

    /// The zone of `edge` that `along` (0..1 from the left or the top) is in.
    pub fn zone_at(&self, edge: Edge, along: f64) -> EdgeZone {
        EdgeZone {
            edge,
            zone: self.zones.zone_at(edge, along),
        }
    }

    /// The fraction of a drag `length_mm` long its projection must pass to commit.
    pub fn commit_of(&self, length_mm: f64) -> f64 {
        if length_mm > 0.0 {
            self.commit_fraction.min(self.commit_mm / length_mm)
        } else {
            self.commit_fraction
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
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
    pub const ALL: [Self; 6] = [
        Self::Left,
        Self::Right,
        Self::Up,
        Self::Down,
        Self::PinchIn,
        Self::PinchOut,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
            Self::PinchIn => "pinch_in",
            Self::PinchOut => "pinch_out",
        }
    }

    pub fn mirror(self) -> Self {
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
    pub fn sign(self) -> f64 {
        match self {
            Self::Left | Self::Up | Self::PinchIn => -1.0,
            Self::Right | Self::Down | Self::PinchOut => 1.0,
        }
    }
}

/// At most this many motion samples are held back; the oldest go first.
const HELD: usize = 256;

/// Distances are in screen-normalized units along the swipe axis (1.0 = the screen's extent).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Output {
    Forward(TouchEvent),
    /// Held back and passed on late, with the time it came: the app's velocity is of the
    /// samples as they were.
    Late {
        t_us: u64,
        event: TouchEvent,
    },
    CancelApp,
    /// `fingers`: how many landed inside the decision window; later ones ride along uncounted.
    SwipeBegin {
        axis: Axis,
        fingers: usize,
    },
    /// The updates that follow carry the change of the fingers' mean distance from their centroid
    /// (negative gathering), in units of the screen height; `spread` is that distance at the start.
    PinchBegin {
        fingers: usize,
        spread: f64,
    },
    SwipeUpdate {
        delta: f64,
    },
    SwipeEnd {
        delta: f64,
        velocity: f64,
    },
    /// `along`: where it started along the edge (0..1 from the left or the top), in `zone`.
    EdgeBegin {
        edge: Edge,
        zone: Zone,
        action: EdgeAction,
        along: f64,
    },
    /// Distance from the edge as a fraction of the screen height.
    EdgeUpdate {
        progress: f64,
    },
    EdgeChange(EdgeChange),
    /// `velocity`: progress per second at the lift.
    EdgeEnd {
        outcome: EdgeOutcome,
        velocity: f64,
    },
}

#[derive(Debug, Clone, Copy)]
enum Measure {
    Along(Axis),
    /// The spread at the start, in mm.
    Spread(f64),
}

#[derive(Debug, Clone)]
enum State {
    Idle,
    Observing {
        first_down_us: u64,
    },
    /// `spread`: the fingers' mean distance from `start`, in mm.
    Candidate {
        slots: Vec<u32>,
        start: (f64, f64),
        spread: f64,
        first_down_us: u64,
    },
    Swiping {
        slots: Vec<u32>,
        start: (f64, f64),
        measure: Measure,
        delta: f64,
        tracker: VelocityTracker,
    },
    /// A finger in a zone of an edge other than the top: the app's unless it swipes inward.
    SideCandidate {
        zone: EdgeZone,
        slot: u32,
        start: (f64, f64),
        first_down_us: u64,
    },
    Draining,
    AppOnly,
}

/// The one finger at an edge, whatever the others do.
#[derive(Debug, Clone)]
enum EdgeFinger {
    /// Landed in a zone of an edge other than the top beside the app's fingers. The app has not
    /// seen it, and does once it turns out not to swipe inward.
    Candidate {
        zone: EdgeZone,
        slot: u32,
        start: (f64, f64),
        at: (f64, f64),
        down_us: u64,
    },
    Drag {
        slot: u32,
        drag: EdgeDrag,
    },
}

#[derive(Debug, Clone)]
pub struct Recognizer {
    pub config: Config,
    state: State,
    edge: Option<EdgeFinger>,
    fingers: BTreeMap<u32, (f64, f64)>,
    /// The app's motion held back, as it came: time, slot, position.
    held: Vec<(u64, u32, (f64, f64))>,
    sent: BTreeMap<u32, (f64, f64)>,
    /// Something went to the app since its last frame.
    dirty: bool,
}

impl Recognizer {
    /// The compositor's to set, not a setting, so settings applied later keep it.
    pub fn set_screen(&mut self, screen_mm: (f64, f64), top_edge_mm: f64) {
        self.config.screen_mm = screen_mm;
        self.config.top_edge_mm = top_edge_mm;
    }

    pub fn new(config: Config) -> Self {
        Self {
            config,
            state: State::Idle,
            edge: None,
            fingers: BTreeMap::new(),
            held: Vec::new(),
            sent: BTreeMap::new(),
            dirty: false,
        }
    }

    pub fn fingers(&self) -> Vec<u32> {
        self.fingers.keys().copied().collect()
    }

    /// The stages of the pull that has just begun, where the compositor knows of ones the
    /// action's own ladder leaves out.
    pub fn set_ladder(&mut self, ladder: Ladder) {
        if let Some(EdgeFinger::Drag { drag, .. }) = &mut self.edge {
            drag.set_ladder(ladder);
        }
    }

    pub fn is_swiping(&self) -> bool {
        matches!(self.state, State::Swiping { .. })
    }

    pub fn handle(&mut self, t_us: u64, event: TouchEvent) -> Vec<Output> {
        let mut out = Vec::new();
        match event {
            TouchEvent::Down { slot, x, y } | TouchEvent::Motion { slot, x, y } => {
                self.fingers.insert(slot, (x, y));
            }
            TouchEvent::Up { slot } => {
                self.fingers.remove(&slot);
            }
            TouchEvent::Frame => {}
            TouchEvent::Cancel => self.fingers.clear(),
        }
        let side = match event {
            TouchEvent::Down { slot, x, y } => match self.landed(t_us, (slot, x, y), &mut out) {
                ControlFlow::Break(()) => return out,
                ControlFlow::Continue(side) => side,
            },
            TouchEvent::Motion { .. }
            | TouchEvent::Up { .. }
            | TouchEvent::Frame
            | TouchEvent::Cancel => None,
        };
        if self.edge_finger(t_us, event, &mut out).is_break() {
            return out;
        }
        if matches!(
            self.state,
            State::Idle
                | State::Observing { .. }
                | State::Candidate { .. }
                | State::SideCandidate { .. }
                | State::AppOnly
        ) {
            self.forward(t_us, event, &mut out);
        }
        let forwarded = out.len();

        let state = std::mem::replace(&mut self.state, State::Idle);
        self.state = self.step(state, t_us, event, side, forwarded, &mut out);
        // Reset only on the frame that closes the last lift, so that frame follows the old owner.
        if event == TouchEvent::Frame && self.fingers.is_empty() {
            self.state = State::Idle;
            self.edge = None;
        }
        if self.fingers.is_empty() && matches!(event, TouchEvent::Frame | TouchEvent::Cancel) {
            self.held.clear();
            self.sent.clear();
        }
        out
    }

    /// A finger lands. At an edge, away from the app's fingers, it is the edge finger's: taken
    /// (the top at once, another edge as a candidate). Otherwise, landing alone, the zone it
    /// landed in, for the state to weigh.
    fn landed(
        &mut self,
        t_us: u64,
        (slot, x, y): (u32, f64, f64),
        out: &mut Vec<Output>,
    ) -> ControlFlow<(), Option<EdgeZone>> {
        self.candidate_to_app(out);
        let window = self.config.decision_window_us;
        let idle = matches!(self.state, State::Idle);
        let beside = match self.state {
            State::Observing { first_down_us } => t_us > first_down_us + window,
            State::AppOnly => true,
            State::Idle
            | State::Candidate { .. }
            | State::Swiping { .. }
            | State::SideCandidate { .. }
            | State::Draining => false,
        };
        match self.edge_at(x, y).filter(|_| self.edge.is_none()) {
            Some(zone) if zone.edge == Edge::Top && (idle || beside) => {
                let Some(action) = self.config.action_of(zone) else {
                    unreachable!()
                };
                let drag = EdgeDrag::new(Edge::Top, action, t_us, (x, y), &self.config);
                out.extend([
                    Output::EdgeBegin {
                        edge: Edge::Top,
                        zone: zone.zone,
                        action,
                        along: x,
                    },
                    Output::EdgeUpdate {
                        progress: drag.progress(&self.config),
                    },
                ]);
                self.edge = Some(EdgeFinger::Drag { slot, drag });
                if idle {
                    self.state = State::Draining;
                }
                ControlFlow::Break(())
            }
            Some(zone) if beside => {
                self.edge = Some(EdgeFinger::Candidate {
                    zone,
                    slot,
                    start: (x, y),
                    at: (x, y),
                    down_us: t_us,
                });
                ControlFlow::Break(())
            }
            edge if idle => ControlFlow::Continue(edge),
            _ => ControlFlow::Continue(None),
        }
    }

    /// The one finger at an edge moves on: whether it took the event.
    fn edge_finger(
        &mut self,
        t_us: u64,
        event: TouchEvent,
        out: &mut Vec<Output>,
    ) -> ControlFlow<()> {
        match (self.edge.take(), event) {
            (Some(EdgeFinger::Drag { .. }), TouchEvent::Cancel) => {
                out.push(Output::EdgeEnd {
                    outcome: EdgeOutcome::Stage(0),
                    velocity: 0.0,
                });
            }
            (Some(EdgeFinger::Candidate { .. }), TouchEvent::Cancel) => {}
            (Some(EdgeFinger::Drag { slot, mut drag }), TouchEvent::Motion { slot: s, x, y })
                if s == slot =>
            {
                out.extend(
                    drag.update(t_us, (x, y), &self.config)
                        .map(Output::EdgeChange),
                );
                out.push(Output::EdgeUpdate {
                    progress: drag.progress(&self.config),
                });
                self.edge = Some(EdgeFinger::Drag { slot, drag });
                return ControlFlow::Break(());
            }
            (Some(EdgeFinger::Drag { slot, mut drag }), TouchEvent::Up { slot: s })
                if s == slot =>
            {
                let (outcome, velocity) = drag.release(&self.config);
                out.push(Output::EdgeEnd { outcome, velocity });
                return ControlFlow::Break(());
            }
            (
                Some(EdgeFinger::Candidate {
                    zone,
                    slot,
                    start,
                    down_us,
                    ..
                }),
                TouchEvent::Motion { slot: s, x, y },
            ) if s == slot => {
                self.edge = Some(EdgeFinger::Candidate {
                    zone,
                    slot,
                    start,
                    at: (x, y),
                    down_us,
                });
                return ControlFlow::Break(());
            }
            (Some(finger @ EdgeFinger::Candidate { slot, .. }), TouchEvent::Up { slot: s })
                if s == slot =>
            {
                self.edge = Some(finger);
                self.candidate_to_app(out);
                self.send(event, out);
                self.sent.remove(&slot);
                return ControlFlow::Break(());
            }
            (
                Some(EdgeFinger::Candidate {
                    zone,
                    slot,
                    start,
                    at,
                    down_us,
                }),
                TouchEvent::Frame,
            ) => {
                let (inward, along) = self.travel_from_edge(zone.edge, start, at);
                let moved = inward.hypot(along) > self.config.move_threshold_mm;
                if moved && inward > along.abs() {
                    let drag = self.edge_drag(zone, down_us, start, t_us, at, out);
                    self.edge = Some(EdgeFinger::Drag { slot, drag });
                } else {
                    self.edge = Some(EdgeFinger::Candidate {
                        zone,
                        slot,
                        start,
                        at,
                        down_us,
                    });
                    if moved {
                        self.candidate_to_app(out);
                    }
                }
            }
            (finger, _) => self.edge = finger,
        }
        ControlFlow::Continue(())
    }

    /// What the fingers but the edge's are now, after `event`. `side`: the zone a lone finger
    /// landed in; `forwarded`: where in `out` what went to the app for this event ends.
    fn step(
        &mut self,
        state: State,
        t_us: u64,
        event: TouchEvent,
        side: Option<EdgeZone>,
        forwarded: usize,
        out: &mut Vec<Output>,
    ) -> State {
        match (state, event) {
            (State::Swiping { delta, .. }, TouchEvent::Cancel) => {
                out.push(Output::SwipeEnd {
                    delta,
                    velocity: 0.0,
                });
                State::Idle
            }
            (_, TouchEvent::Cancel) => State::Idle,

            (State::Idle, TouchEvent::Down { slot, x, y }) if let Some(zone) = side => {
                State::SideCandidate {
                    zone,
                    slot,
                    start: (x, y),
                    first_down_us: t_us,
                }
            }
            (State::Idle, TouchEvent::Down { .. }) => self.after_down(t_us, t_us),
            (State::SideCandidate { first_down_us, .. }, TouchEvent::Down { .. }) => {
                self.after_down(first_down_us, t_us)
            }
            (
                State::SideCandidate {
                    zone,
                    slot,
                    start,
                    first_down_us,
                },
                TouchEvent::Frame,
            ) => {
                let now = self.fingers.get(&slot).copied().unwrap_or(start);
                let (inward, along) = self.travel_from_edge(zone.edge, start, now);
                if inward.hypot(along) <= self.config.move_threshold_mm {
                    State::SideCandidate {
                        zone,
                        slot,
                        start,
                        first_down_us,
                    }
                } else if inward > along.abs() {
                    self.take_from_app(out);
                    let drag = self.edge_drag(zone, first_down_us, start, t_us, now, out);
                    self.edge = Some(EdgeFinger::Drag { slot, drag });
                    State::Draining
                } else {
                    // Along the edge (a scrollbar, a slider) or outward: the app's.
                    self.flush_held(forwarded, out);
                    State::AppOnly
                }
            }
            (State::SideCandidate { slot, .. }, TouchEvent::Up { slot: s }) if s == slot => {
                State::AppOnly
            }
            (State::Observing { first_down_us }, TouchEvent::Down { .. }) => {
                self.after_down(first_down_us, t_us)
            }

            (
                State::Candidate {
                    mut slots,
                    first_down_us,
                    ..
                },
                TouchEvent::Down { slot, .. },
            ) if t_us - first_down_us <= self.config.decision_window_us => {
                slots.push(slot);
                self.candidate(slots, first_down_us)
            }
            (
                State::Candidate {
                    slots,
                    start,
                    spread,
                    first_down_us,
                },
                TouchEvent::Frame,
            ) => {
                let now = self.centroid(&slots);
                let (dx, dy) = self.mm(now.0 - start.0, now.1 - start.1);
                let travel = dx.hypot(dy);
                let change = self.spread(&slots, now) - spread;
                let begin =
                    if change.abs() > self.config.pinch_threshold_mm && change.abs() > travel {
                        Some((
                            Measure::Spread(spread),
                            Output::PinchBegin {
                                fingers: slots.len(),
                                spread: spread / self.config.screen_mm.1,
                            },
                        ))
                    } else if travel > self.config.move_threshold_mm {
                        let axis = if dx.abs() >= dy.abs() {
                            Axis::Horizontal
                        } else {
                            Axis::Vertical
                        };
                        Some((
                            Measure::Along(axis),
                            Output::SwipeBegin {
                                axis,
                                fingers: slots.len(),
                            },
                        ))
                    } else {
                        None
                    };
                match begin {
                    Some((measure, begin)) => {
                        let delta = self.measured(measure, &slots, start);
                        let mut tracker = VelocityTracker::new(self.config.velocity_window_us);
                        tracker.push(t_us, delta);
                        self.take_from_app(out);
                        out.extend([begin, Output::SwipeUpdate { delta }]);
                        State::Swiping {
                            slots,
                            start,
                            measure,
                            delta,
                            tracker,
                        }
                    }
                    None => State::Candidate {
                        slots,
                        start,
                        spread,
                        first_down_us,
                    },
                }
            }
            (State::Candidate { slots, .. }, TouchEvent::Up { slot }) if slots.contains(&slot) => {
                self.flush_held(forwarded, out);
                State::AppOnly
            }

            (
                State::Swiping {
                    slots,
                    start,
                    measure,
                    mut tracker,
                    ..
                },
                TouchEvent::Frame,
            ) => {
                let delta = self.measured(measure, &slots, start);
                tracker.push(t_us, delta);
                out.push(Output::SwipeUpdate { delta });
                State::Swiping {
                    slots,
                    start,
                    measure,
                    delta,
                    tracker,
                }
            }
            (
                State::Swiping {
                    slots,
                    delta,
                    tracker,
                    ..
                },
                TouchEvent::Up { slot },
            ) if slots.contains(&slot) => {
                out.push(Output::SwipeEnd {
                    delta,
                    velocity: tracker.velocity(),
                });
                State::Draining
            }
            (state, _) => state,
        }
    }

    /// The zone a touch landed in, if it does something. Where bands meet at a corner the top
    /// and the bottom come first.
    fn edge_at(&self, x: f64, y: f64) -> Option<EdgeZone> {
        let (w, h) = self.config.screen_mm;
        let band = self.config.edge_mm;
        let edge = if !self.config.edges {
            return None;
        } else if y <= self.config.top_edge_mm.max(band) / h {
            Edge::Top
        } else if y >= 1.0 - band / h {
            Edge::Bottom
        } else if x >= 1.0 - band / w {
            Edge::Right
        } else if x <= band / w {
            Edge::Left
        } else {
            return None;
        };
        let zone = self
            .config
            .zone_at(edge, if edge.is_horizontal() { x } else { y });
        self.config.action_of(zone).map(|_| zone)
    }

    /// How far a finger went in from `edge` and along it, in mm.
    fn travel_from_edge(&self, edge: Edge, start: (f64, f64), now: (f64, f64)) -> (f64, f64) {
        let (dx, dy) = self.mm(now.0 - start.0, now.1 - start.1);
        match edge {
            Edge::Top => (dy, dx),
            Edge::Bottom => (-dy, dx),
            Edge::Left => (dx, dy),
            Edge::Right => (-dx, dy),
        }
    }

    fn edge_drag(
        &self,
        zone: EdgeZone,
        down_us: u64,
        start: (f64, f64),
        t_us: u64,
        now: (f64, f64),
        out: &mut Vec<Output>,
    ) -> EdgeDrag {
        let Some(action) = self.config.action_of(zone) else {
            unreachable!("edge_at leaves out the zones with no action")
        };
        let mut drag = EdgeDrag::new(zone.edge, action, down_us, start, &self.config);
        let along = if zone.edge.is_horizontal() {
            start.0
        } else {
            start.1
        };
        out.push(Output::EdgeBegin {
            edge: zone.edge,
            zone: zone.zone,
            action,
            along,
        });
        out.extend(drag.update(t_us, now, &self.config).map(Output::EdgeChange));
        out.push(Output::EdgeUpdate {
            progress: drag.progress(&self.config),
        });
        drag
    }

    /// The candidate is the app's after all: it lands there only now, and goes to where it is.
    fn candidate_to_app(&mut self, out: &mut Vec<Output>) {
        let Some(&EdgeFinger::Candidate {
            slot, start, at, ..
        }) = self.edge.as_ref()
        else {
            return;
        };
        self.edge = None;
        self.send(
            TouchEvent::Down {
                slot,
                x: start.0,
                y: start.1,
            },
            out,
        );
        if at != start {
            self.send(
                TouchEvent::Motion {
                    slot,
                    x: at.0,
                    y: at.1,
                },
                out,
            );
        }
    }

    /// Ends the app's view of the touch with wl_touch.cancel and drops what it has not seen yet.
    fn take_from_app(&mut self, out: &mut Vec<Output>) {
        self.cancel_ahead(out);
        self.sent.clear();
        out.push(Output::CancelApp);
    }

    /// smithay cancels only the fingers with events since the last frame, and sends nothing
    /// without one: the cancel takes the place of this frame, and each of the app's fingers
    /// moves where it is first.
    fn cancel_ahead(&mut self, out: &mut Vec<Output>) {
        if out.last() == Some(&Output::Forward(TouchEvent::Frame)) {
            out.pop();
        }
        for (&slot, &(x, y)) in &self.sent {
            out.push(Output::Forward(TouchEvent::Motion { slot, x, y }));
        }
        self.held.clear();
        self.dirty = false;
    }

    /// What the app's fingers rest on is no longer under them: its touch ends here, and they are
    /// no one's until they lift. Fingers landing after them are the app's as ever.
    pub fn drop_app(&mut self) -> Vec<Output> {
        let mut out = Vec::new();
        if !self.sent.is_empty() {
            self.take_from_app(&mut out);
        }
        out
    }

    /// Motion is held back while three fingers are a candidate, so a swipe does not drag in the
    /// app before the shell takes it. Fewer fingers move the app at once, or a flick done within
    /// the decision window would reach it only at the lift, all at one time, and apps that time
    /// motion as it arrives (Chrome) see no speed to fling with; a swipe the later fingers start
    /// takes the touch back with wl_touch.cancel.
    fn holding(&self) -> bool {
        matches!(
            self.state,
            State::Candidate { .. } | State::SideCandidate { .. }
        )
    }

    fn forward(&mut self, t_us: u64, event: TouchEvent, out: &mut Vec<Output>) {
        match event {
            TouchEvent::Motion { slot, .. } | TouchEvent::Up { slot }
                if !self.sent.contains_key(&slot) => {}
            TouchEvent::Motion { slot, x, y } if self.holding() => {
                if self.held.len() == HELD {
                    self.held.remove(0);
                }
                self.held.push((t_us, slot, (x, y)));
            }
            TouchEvent::Up { slot } => {
                if self.held.iter().any(|h| h.1 == slot) {
                    let at = out.len();
                    self.flush_held(at, out);
                }
                self.send(event, out);
                self.sent.remove(&slot);
            }
            TouchEvent::Frame => {
                if std::mem::take(&mut self.dirty) {
                    out.push(Output::Forward(event));
                }
            }
            TouchEvent::Cancel => {
                self.cancel_ahead(out);
                self.sent.clear();
                out.push(Output::Forward(event));
            }
            _ => self.send(event, out),
        }
    }

    fn send(&mut self, event: TouchEvent, out: &mut Vec<Output>) {
        if let TouchEvent::Down { slot, x, y } | TouchEvent::Motion { slot, x, y } = event {
            self.sent.insert(slot, (x, y));
        }
        out.push(Output::Forward(event));
        self.dirty = true;
    }

    /// The held motion goes out at `at` in `out`, ahead of what the event at hand sent, a frame
    /// for each time it came at.
    fn flush_held(&mut self, at: usize, out: &mut Vec<Output>) {
        let held = std::mem::take(&mut self.held);
        let mut late = Vec::with_capacity(held.len() * 2);
        for (i, &(t_us, slot, (x, y))) in held.iter().enumerate() {
            self.sent.insert(slot, (x, y));
            late.push(Output::Late {
                t_us,
                event: TouchEvent::Motion { slot, x, y },
            });
            if held.get(i + 1).is_none_or(|next| next.0 != t_us) {
                late.push(Output::Late {
                    t_us,
                    event: TouchEvent::Frame,
                });
            }
        }
        out.splice(at..at, late);
    }

    fn after_down(&self, first_down_us: u64, t_us: u64) -> State {
        let n = self.config.shell_fingers;
        match self.fingers.len() {
            len if len < n => State::Observing { first_down_us },
            len if len == n && t_us - first_down_us <= self.config.decision_window_us => {
                self.candidate(self.fingers.keys().copied().collect(), first_down_us)
            }
            _ => State::AppOnly,
        }
    }

    fn candidate(&self, slots: Vec<u32>, first_down_us: u64) -> State {
        let start = self.centroid(&slots);
        State::Candidate {
            spread: self.spread(&slots, start),
            start,
            slots,
            first_down_us,
        }
    }

    /// The fingers' mean distance from `center`, in mm.
    fn spread(&self, slots: &[u32], center: (f64, f64)) -> f64 {
        let points: Vec<_> = slots.iter().filter_map(|s| self.fingers.get(s)).collect();
        let sum: f64 = points
            .iter()
            .map(|p| {
                let (dx, dy) = self.mm(p.0 - center.0, p.1 - center.1);
                dx.hypot(dy)
            })
            .sum();
        sum / points.len().max(1) as f64
    }

    fn measured(&self, measure: Measure, slots: &[u32], start: (f64, f64)) -> f64 {
        let now = self.centroid(slots);
        match measure {
            Measure::Along(Axis::Horizontal) => now.0 - start.0,
            Measure::Along(Axis::Vertical) => now.1 - start.1,
            Measure::Spread(spread) => (self.spread(slots, now) - spread) / self.config.screen_mm.1,
        }
    }

    fn centroid(&self, slots: &[u32]) -> (f64, f64) {
        let points: Vec<_> = slots.iter().filter_map(|s| self.fingers.get(s)).collect();
        let n = points.len().max(1) as f64;
        (
            points.iter().map(|p| p.0).sum::<f64>() / n,
            points.iter().map(|p| p.1).sum::<f64>() / n,
        )
    }

    fn mm(&self, dx: f64, dy: f64) -> (f64, f64) {
        (dx * self.config.screen_mm.0, dy * self.config.screen_mm.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TouchEvent::*;

    fn feed(r: &mut Recognizer, events: &[(u64, TouchEvent)]) -> Vec<Output> {
        events.iter().flat_map(|&(t, e)| r.handle(t, e)).collect()
    }

    #[test]
    fn every_gesture_is_in_all_with_its_mirror() {
        for gesture in Gesture::ALL {
            match gesture {
                Gesture::Left
                | Gesture::Right
                | Gesture::Up
                | Gesture::Down
                | Gesture::PinchIn
                | Gesture::PinchOut => {}
            }
            assert!(Gesture::ALL.contains(&gesture.mirror()));
        }
        assert_eq!(Gesture::ALL.len(), 6, "a gesture added is added to ALL");
    }

    fn three_down(t: u64) -> Vec<(u64, TouchEvent)> {
        vec![
            (
                t,
                Down {
                    slot: 0,
                    x: 0.4,
                    y: 0.5,
                },
            ),
            (
                t,
                Down {
                    slot: 1,
                    x: 0.5,
                    y: 0.5,
                },
            ),
            (
                t,
                Down {
                    slot: 2,
                    x: 0.6,
                    y: 0.5,
                },
            ),
            (t, Frame),
        ]
    }

    fn move_all(t: u64, dx: f64) -> Vec<(u64, TouchEvent)> {
        vec![
            (
                t,
                Motion {
                    slot: 0,
                    x: 0.4 + dx,
                    y: 0.5,
                },
            ),
            (
                t,
                Motion {
                    slot: 1,
                    x: 0.5 + dx,
                    y: 0.5,
                },
            ),
            (
                t,
                Motion {
                    slot: 2,
                    x: 0.6 + dx,
                    y: 0.5,
                },
            ),
            (t, Frame),
        ]
    }

    fn has(out: &[Output], f: impl Fn(&Output) -> bool) -> bool {
        out.iter().any(f)
    }

    #[test]
    fn two_fingers_always_belong_to_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.4,
                        y: 0.5,
                    },
                ),
                (
                    0,
                    Down {
                        slot: 1,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (0, Frame),
                (
                    50_000,
                    Motion {
                        slot: 0,
                        x: 0.1,
                        y: 0.5,
                    },
                ),
                (
                    50_000,
                    Motion {
                        slot: 1,
                        x: 0.2,
                        y: 0.5,
                    },
                ),
                (50_000, Frame),
            ],
        );
        assert!(out.iter().all(|o| matches!(o, Output::Forward(_))));
    }

    #[test]
    fn three_fingers_resting_then_moving_become_a_swipe() {
        let mut r = Recognizer::new(Config::default());
        let mut out = feed(&mut r, &three_down(0));
        assert!(!has(&out, |o| matches!(o, Output::CancelApp)));
        out = feed(&mut r, &move_all(120_000, -0.03));
        assert!(has(&out, |o| matches!(o, Output::CancelApp)));
        let cancel = out.iter().position(|o| *o == Output::CancelApp).unwrap();
        assert!(
            matches!(out[cancel - 1], Output::Forward(TouchEvent::Motion { .. })),
            "cancel takes the frame's place"
        );
        assert!(!has(&out, |o| *o == Output::Forward(TouchEvent::Frame)));
        assert!(has(&out, |o| *o
            == Output::SwipeBegin {
                axis: Axis::Horizontal,
                fingers: 3
            }));
        out = feed(&mut r, &move_all(128_000, -0.2));
        assert!(!has(&out, |o| matches!(o, Output::Forward(_))));
        assert!(has(
            &out,
            |o| matches!(o, Output::SwipeUpdate { delta } if (*delta + 0.2).abs() < 1e-9)
        ));
        out = feed(&mut r, &[(136_000, Up { slot: 0 }), (136_000, Frame)]);
        assert!(has(
            &out,
            |o| matches!(o, Output::SwipeEnd { delta, velocity } if *delta < -0.19 && *velocity < 0.0)
        ));
        out = feed(
            &mut r,
            &[
                (140_000, Up { slot: 1 }),
                (140_000, Up { slot: 2 }),
                (140_000, Frame),
            ],
        );
        assert!(out.is_empty());
        out = feed(
            &mut r,
            &[
                (
                    500_000,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (500_000, Frame),
            ],
        );
        assert_eq!(out.len(), 2, "the next touch goes to the app again");
    }

    #[test]
    fn one_or_two_fingers_move_the_app_at_once() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (0, Frame),
                (
                    16_000,
                    Motion {
                        slot: 0,
                        x: 0.51,
                        y: 0.5,
                    },
                ),
                (16_000, Frame),
            ],
        );
        assert_eq!(
            out[2..],
            [
                Output::Forward(Motion {
                    slot: 0,
                    x: 0.51,
                    y: 0.5
                }),
                Output::Forward(Frame)
            ],
            "a flick inside the window is not held"
        );
        let out = feed(
            &mut r,
            &[
                (
                    20_000,
                    Down {
                        slot: 1,
                        x: 0.6,
                        y: 0.5,
                    },
                ),
                (20_000, Frame),
                (
                    30_000,
                    Motion {
                        slot: 1,
                        x: 0.61,
                        y: 0.5,
                    },
                ),
                (30_000, Frame),
            ],
        );
        assert_eq!(
            out[2..],
            [
                Output::Forward(Motion {
                    slot: 1,
                    x: 0.61,
                    y: 0.5
                }),
                Output::Forward(Frame)
            ]
        );
    }

    #[test]
    fn every_held_sample_goes_out_with_its_time() {
        let mut r = Recognizer::new(Config::default());
        feed(&mut r, &three_down(0));
        let mut events = Vec::new();
        for (i, t) in [8_000, 16_000, 24_000].into_iter().enumerate() {
            let d = (i + 1) as f64 * 0.001;
            events.extend([
                (
                    t,
                    Motion {
                        slot: 0,
                        x: 0.4,
                        y: 0.5 + d,
                    },
                ),
                (
                    t,
                    Motion {
                        slot: 1,
                        x: 0.5,
                        y: 0.5 + d,
                    },
                ),
                (t, Frame),
            ]);
        }
        assert!(
            feed(&mut r, &events).is_empty(),
            "three fingers, a candidate: held"
        );
        let out = feed(&mut r, &[(40_000, Up { slot: 0 }), (40_000, Frame)]);
        let late: Vec<_> = out
            .iter()
            .filter_map(|o| {
                if let Output::Late { t_us, event } = o {
                    Some((*t_us, *event))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            late.len(),
            9,
            "two fingers and a frame, three times: {out:?}"
        );
        assert_eq!(late[2], (8_000, Frame));
        assert_eq!(
            late[7],
            (
                24_000,
                Motion {
                    slot: 1,
                    x: 0.5,
                    y: 0.503
                }
            )
        );
        assert_eq!(
            out[9..],
            [Output::Forward(Up { slot: 0 }), Output::Forward(Frame)],
            "the lift after what came before it"
        );
    }

    #[test]
    fn a_swipe_never_moves_the_app() {
        let mut r = Recognizer::new(Config::default());
        let mut out = feed(&mut r, &three_down(0));
        out.extend(feed(&mut r, &move_all(10_000, -0.01)));
        out.extend(feed(&mut r, &move_all(120_000, -0.03)));
        let moved = out.iter().any(|o| match o {
            Output::Forward(Motion { slot, x, .. })
            | Output::Late {
                event: Motion { slot, x, .. },
                ..
            } => (*x - (0.4 + *slot as f64 * 0.1)).abs() > 1e-9,
            _ => false,
        });
        assert!(!moved, "{out:?}");
        assert!(has(&out, |o| *o == Output::CancelApp));
    }

    #[test]
    fn bottom_edge_swiped_up_is_the_shells() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.995,
                    },
                ),
                (0, Frame),
                (
                    50_000,
                    Motion {
                        slot: 0,
                        x: 0.5,
                        y: 0.8,
                    },
                ),
                (50_000, Frame),
                (60_000, Up { slot: 0 }),
                (60_000, Frame),
            ],
        );
        let cancel = out
            .iter()
            .position(|o| *o == Output::CancelApp)
            .expect("the app's touch is taken back");
        assert!(!out[cancel..].iter().any(to_app), "{out:?}");
        let away = |o: &Output| matches!(o, Output::Forward(Motion { x, y, .. }) | Output::Late { event: Motion { x, y, .. }, .. } if (*x, *y) != (0.5, 0.995));
        assert!(
            !out[..cancel].iter().any(away),
            "the app saw the finger go nowhere: {out:?}"
        );
        assert!(has(
            &out,
            |o| matches!(o, Output::EdgeBegin { edge: Edge::Bottom, along, .. } if (*along - 0.5).abs() < 1e-9)
        ));
        assert!(
            has(
                &out,
                |o| matches!(*o, Output::EdgeEnd { outcome: EdgeOutcome::Stage(2), velocity } if velocity > 1.0)
            ),
            "{out:?}"
        );
        let out = feed(
            &mut r,
            &[
                (
                    500_000,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (500_000, Frame),
            ],
        );
        assert_eq!(out.len(), 2, "the next interior touch goes to the app");
    }

    #[test]
    fn bottom_edge_taps_and_sideways_drags_stay_with_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.995,
                    },
                ),
                (0, Frame),
                (
                    40_000,
                    Motion {
                        slot: 0,
                        x: 0.505,
                        y: 0.99,
                    },
                ),
                (40_000, Frame),
                (60_000, Up { slot: 0 }),
                (60_000, Frame),
            ],
        );
        assert!(
            out.iter().all(to_app),
            "a tap that rolls a little is the app's: {out:?}"
        );
        assert!(has(&out, |o| matches!(o, Output::Forward(Up { .. }))));
        let out = feed(
            &mut r,
            &[
                (
                    100_000,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.995,
                    },
                ),
                (100_000, Frame),
                (
                    180_000,
                    Motion {
                        slot: 0,
                        x: 0.6,
                        y: 0.99,
                    },
                ),
                (180_000, Frame),
            ],
        );
        assert!(
            out.iter().all(to_app),
            "dragging along the edge is the app's: {out:?}"
        );
    }

    #[test]
    fn without_edges_an_edge_touch_is_the_apps() {
        let mut r = Recognizer::new(Config {
            edges: false,
            ..Config::default()
        });
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.995,
                    },
                ),
                (0, Frame),
                (
                    50_000,
                    Motion {
                        slot: 0,
                        x: 0.5,
                        y: 0.8,
                    },
                ),
                (50_000, Frame),
            ],
        );
        assert!(
            !has(&out, |o| matches!(o, Output::EdgeBegin { .. })),
            "{out:?}"
        );
        assert!(has(&out, |o| matches!(o, Output::Forward(Down { .. }))));
        let out = feed(
            &mut r,
            &[
                (100_000, Up { slot: 0 }),
                (100_000, Frame),
                (
                    200_000,
                    Down {
                        slot: 0,
                        x: 0.995,
                        y: 0.8,
                    },
                ),
                (200_000, Frame),
            ],
        );
        let out2 = feed(
            &mut r,
            &[
                (
                    280_000,
                    Motion {
                        slot: 0,
                        x: 0.93,
                        y: 0.8,
                    },
                ),
                (280_000, Frame),
            ],
        );
        assert!(
            !has(&out, |o| matches!(o, Output::EdgeBegin { .. }))
                && !has(&out2, |o| matches!(o, Output::EdgeBegin { .. })),
            "{out2:?}"
        );
    }

    #[test]
    fn right_edge_taps_and_scrolls_stay_with_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.995,
                        y: 0.8,
                    },
                ),
                (0, Frame),
                (50_000, Up { slot: 0 }),
                (50_000, Frame),
            ],
        );
        assert_eq!(out.len(), 4, "a tap is the app's: {out:?}");
        let out = feed(
            &mut r,
            &[
                (
                    100_000,
                    Down {
                        slot: 0,
                        x: 0.995,
                        y: 0.8,
                    },
                ),
                (100_000, Frame),
                (
                    180_000,
                    Motion {
                        slot: 0,
                        x: 0.995,
                        y: 0.7,
                    },
                ),
                (180_000, Frame),
            ],
        );
        assert!(
            out.iter().all(to_app),
            "dragging along the edge is the app's: {out:?}"
        );
    }

    #[test]
    fn right_edge_swiped_inward_calls_the_keyboard() {
        let mut r = Recognizer::new(Config::default());
        let mut out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.995,
                        y: 0.8,
                    },
                ),
                (0, Frame),
            ],
        );
        out.extend(feed(
            &mut r,
            &[
                (
                    80_000,
                    Motion {
                        slot: 0,
                        x: 0.93,
                        y: 0.8,
                    },
                ),
                (80_000, Frame),
            ],
        ));
        assert!(has(&out, |o| *o == Output::CancelApp));
        assert!(has(&out, |o| matches!(
            o,
            Output::EdgeBegin {
                edge: Edge::Right,
                ..
            }
        )));
        let out = feed(&mut r, &[(120_000, Up { slot: 0 }), (120_000, Frame)]);
        assert!(
            has(&out, |o| matches!(
                *o,
                Output::EdgeEnd {
                    outcome: EdgeOutcome::Stage(1),
                    ..
                }
            )),
            "{out:?}"
        );
    }

    /// A finger resting on an app, past the decision window.
    fn to_app(o: &Output) -> bool {
        matches!(o, Output::Forward(_) | Output::Late { .. })
    }

    fn resting() -> Recognizer {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (0, Frame),
            ],
        );
        assert_eq!(out.len(), 2);
        r
    }

    fn of_slot(out: &[Output], slot: u32) -> bool {
        has(
            out,
            |o| matches!(o, Output::Forward(Down { slot: s, .. } | Motion { slot: s, .. } | Up { slot: s }) if *s == slot),
        )
    }

    #[test]
    fn the_bottom_edge_is_swiped_beside_a_resting_finger() {
        let mut r = resting();
        let out = feed(
            &mut r,
            &[
                (
                    200_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (200_000, Frame),
            ],
        );
        assert!(out.is_empty(), "the app does not see it land: {out:?}");
        let out = feed(
            &mut r,
            &[
                (
                    250_000,
                    Motion {
                        slot: 0,
                        x: 0.51,
                        y: 0.5,
                    },
                ),
                (
                    250_000,
                    Motion {
                        slot: 1,
                        x: 0.3,
                        y: 0.8,
                    },
                ),
                (250_000, Frame),
            ],
        );
        assert_eq!(
            out[0],
            Output::Forward(Motion {
                slot: 0,
                x: 0.51,
                y: 0.5
            })
        );
        assert!(
            matches!(out[1], Output::EdgeBegin { edge: Edge::Bottom, along, .. } if (along - 0.3).abs() < 1e-9),
            "{out:?}"
        );
        assert_eq!(
            out.last(),
            Some(&Output::Forward(Frame)),
            "the resting finger's frame closes: {out:?}"
        );
        assert!(
            has(
                &out,
                |o| matches!(o, Output::EdgeUpdate { progress } if *progress > 0.19)
            ),
            "{out:?}"
        );
        assert!(
            !has(&out, |o| *o == Output::CancelApp) && !of_slot(&out, 1),
            "{out:?}"
        );
        let out = feed(
            &mut r,
            &[
                (
                    258_000,
                    Motion {
                        slot: 1,
                        x: 0.3,
                        y: 0.7,
                    },
                ),
                (258_000, Frame),
            ],
        );
        assert!(
            matches!(out[..], [Output::EdgeChange(_), Output::EdgeUpdate { .. }]),
            "{out:?}"
        );
        let out = feed(&mut r, &[(266_000, Up { slot: 1 }), (266_000, Frame)]);
        assert!(
            matches!(
                out[..],
                [Output::EdgeEnd {
                    outcome: EdgeOutcome::Stage(2),
                    ..
                }]
            ),
            "{out:?}"
        );
        let out = feed(
            &mut r,
            &[
                (
                    300_000,
                    Motion {
                        slot: 0,
                        x: 0.52,
                        y: 0.5,
                    },
                ),
                (300_000, Frame),
                (310_000, Up { slot: 0 }),
                (310_000, Frame),
            ],
        );
        assert_eq!(
            out,
            [
                Output::Forward(Motion {
                    slot: 0,
                    x: 0.52,
                    y: 0.5
                }),
                Output::Forward(Frame),
                Output::Forward(Up { slot: 0 }),
                Output::Forward(Frame)
            ]
        );
        let out = feed(
            &mut r,
            &[
                (
                    500_000,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.995,
                    },
                ),
                (500_000, Frame),
            ],
        );
        assert_eq!(
            out.len(),
            2,
            "alone at the edge it lands in the app at once again: {out:?}"
        );
    }

    #[test]
    fn dropped_fingers_are_no_ones_until_they_lift() {
        let mut r = resting();
        feed(
            &mut r,
            &[
                (
                    200_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (200_000, Frame),
                (
                    250_000,
                    Motion {
                        slot: 1,
                        x: 0.3,
                        y: 0.8,
                    },
                ),
                (250_000, Frame),
                (260_000, Up { slot: 1 }),
                (260_000, Frame),
            ],
        );
        assert_eq!(
            r.drop_app(),
            [
                Output::Forward(Motion {
                    slot: 0,
                    x: 0.5,
                    y: 0.5
                }),
                Output::CancelApp
            ]
        );
        assert!(r.drop_app().is_empty());
        let out = feed(
            &mut r,
            &[
                (
                    300_000,
                    Motion {
                        slot: 0,
                        x: 0.52,
                        y: 0.5,
                    },
                ),
                (300_000, Frame),
            ],
        );
        assert!(out.is_empty(), "{out:?}");
        let out = feed(
            &mut r,
            &[
                (
                    400_000,
                    Down {
                        slot: 1,
                        x: 0.6,
                        y: 0.5,
                    },
                ),
                (400_000, Frame),
                (450_000, Up { slot: 0 }),
                (450_000, Frame),
            ],
        );
        assert_eq!(
            out,
            [
                Output::Forward(Down {
                    slot: 1,
                    x: 0.6,
                    y: 0.5
                }),
                Output::Forward(Frame)
            ],
            "a finger after them is the app's"
        );
        let out = feed(
            &mut r,
            &[
                (
                    500_000,
                    Down {
                        slot: 0,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (500_000, Frame),
                (
                    550_000,
                    Motion {
                        slot: 0,
                        x: 0.3,
                        y: 0.8,
                    },
                ),
                (550_000, Frame),
            ],
        );
        assert!(
            has(&out, |o| matches!(
                o,
                Output::EdgeBegin {
                    edge: Edge::Bottom,
                    ..
                }
            )) && !has(&out, |o| *o == Output::CancelApp),
            "{out:?}"
        );
    }

    #[test]
    fn beside_a_resting_finger_edge_taps_and_sideways_drags_reach_the_app() {
        let mut r = resting();
        let out = feed(
            &mut r,
            &[
                (
                    200_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (200_000, Frame),
                (
                    220_000,
                    Motion {
                        slot: 1,
                        x: 0.302,
                        y: 0.99,
                    },
                ),
                (220_000, Frame),
                (240_000, Up { slot: 1 }),
                (240_000, Frame),
            ],
        );
        assert_eq!(
            out,
            [
                Output::Forward(Down {
                    slot: 1,
                    x: 0.3,
                    y: 0.995
                }),
                Output::Forward(Motion {
                    slot: 1,
                    x: 0.302,
                    y: 0.99
                }),
                Output::Forward(Up { slot: 1 }),
                Output::Forward(Frame)
            ],
            "the tap lands and lifts at the lift"
        );
        let out = feed(
            &mut r,
            &[
                (
                    300_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (300_000, Frame),
                (
                    350_000,
                    Motion {
                        slot: 1,
                        x: 0.4,
                        y: 0.99,
                    },
                ),
                (350_000, Frame),
            ],
        );
        assert_eq!(
            out,
            [
                Output::Forward(Down {
                    slot: 1,
                    x: 0.3,
                    y: 0.995
                }),
                Output::Forward(Motion {
                    slot: 1,
                    x: 0.4,
                    y: 0.99
                }),
                Output::Forward(Frame)
            ],
            "along the edge it is the app's from where it landed"
        );
        let out = feed(
            &mut r,
            &[
                (
                    360_000,
                    Motion {
                        slot: 1,
                        x: 0.4,
                        y: 0.7,
                    },
                ),
                (360_000, Frame),
                (370_000, Up { slot: 1 }),
                (370_000, Frame),
            ],
        );
        assert!(
            out.iter().all(|o| matches!(o, Output::Forward(_))) && of_slot(&out, 1),
            "and stays the app's: {out:?}"
        );

        let out = feed(
            &mut r,
            &[
                (
                    400_000,
                    Down {
                        slot: 1,
                        x: 0.995,
                        y: 0.8,
                    },
                ),
                (400_000, Frame),
                (
                    450_000,
                    Motion {
                        slot: 1,
                        x: 0.93,
                        y: 0.8,
                    },
                ),
                (450_000, Frame),
            ],
        );
        assert!(
            has(&out, |o| matches!(
                o,
                Output::EdgeBegin {
                    edge: Edge::Right,
                    ..
                }
            )) && !of_slot(&out, 1),
            "{out:?}"
        );
        let out = feed(&mut r, &[(460_000, Up { slot: 1 }), (460_000, Frame)]);
        assert!(
            matches!(
                out[..],
                [Output::EdgeEnd {
                    outcome: EdgeOutcome::Stage(1),
                    ..
                }]
            ),
            "{out:?}"
        );
    }

    #[test]
    fn the_resting_finger_lifts_while_the_edge_is_dragged() {
        let mut r = resting();
        feed(
            &mut r,
            &[
                (
                    200_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (200_000, Frame),
                (
                    250_000,
                    Motion {
                        slot: 1,
                        x: 0.3,
                        y: 0.9,
                    },
                ),
                (250_000, Frame),
            ],
        );
        let out = feed(&mut r, &[(260_000, Up { slot: 0 }), (260_000, Frame)]);
        assert_eq!(
            out,
            [Output::Forward(Up { slot: 0 }), Output::Forward(Frame)]
        );
        let out = feed(
            &mut r,
            &[
                (
                    270_000,
                    Motion {
                        slot: 1,
                        x: 0.3,
                        y: 0.85,
                    },
                ),
                (270_000, Frame),
                (280_000, Up { slot: 1 }),
                (280_000, Frame),
            ],
        );
        assert!(
            matches!(
                out[..],
                [
                    Output::EdgeUpdate { .. },
                    Output::EdgeEnd {
                        outcome: EdgeOutcome::Stage(1),
                        ..
                    }
                ]
            ),
            "{out:?}"
        );
        let out = feed(
            &mut r,
            &[
                (
                    500_000,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (500_000, Frame),
            ],
        );
        assert_eq!(out.len(), 2, "the next touch goes to the app");
    }

    #[test]
    fn a_cancel_reaches_every_finger_the_app_holds() {
        let mut r = Recognizer::new(Config::default());
        feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.2,
                        y: 0.5,
                    },
                ),
                (
                    0,
                    Down {
                        slot: 1,
                        x: 0.6,
                        y: 0.5,
                    },
                ),
                (0, Frame),
            ],
        );
        feed(
            &mut r,
            &[
                (
                    100_000,
                    Motion {
                        slot: 1,
                        x: 0.62,
                        y: 0.5,
                    },
                ),
                (100_000, Frame),
            ],
        );
        let out = feed(&mut r, &[(110_000, Cancel)]);
        assert_eq!(
            out,
            [
                Output::Forward(Motion {
                    slot: 0,
                    x: 0.2,
                    y: 0.5
                }),
                Output::Forward(Motion {
                    slot: 1,
                    x: 0.62,
                    y: 0.5
                }),
                Output::Forward(Cancel)
            ]
        );
        let out = feed(&mut r, &[(200_000, Cancel)]);
        assert_eq!(
            out,
            [Output::Forward(Cancel)],
            "nothing of the app's left to move"
        );
    }

    #[test]
    fn a_cancel_ends_the_edge_beside_a_resting_finger() {
        let mut r = resting();
        feed(
            &mut r,
            &[
                (
                    200_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (200_000, Frame),
                (
                    250_000,
                    Motion {
                        slot: 1,
                        x: 0.3,
                        y: 0.9,
                    },
                ),
                (250_000, Frame),
            ],
        );
        let out = feed(&mut r, &[(260_000, Cancel)]);
        let cancel = [
            Output::EdgeEnd {
                outcome: EdgeOutcome::Stage(0),
                velocity: 0.0,
            },
            Output::Forward(Motion {
                slot: 0,
                x: 0.5,
                y: 0.5,
            }),
            Output::Forward(Cancel),
        ];
        assert_eq!(
            out, cancel,
            "the app's finger moves where it is first, or smithay cancels nothing"
        );
        let out = feed(
            &mut r,
            &[
                (
                    500_000,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (500_000, Frame),
            ],
        );
        assert_eq!(out.len(), 2);

        let mut r = resting();
        feed(
            &mut r,
            &[
                (
                    200_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (200_000, Frame),
            ],
        );
        let out = feed(
            &mut r,
            &[
                (260_000, Cancel),
                (
                    300_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.5,
                    },
                ),
                (300_000, Frame),
            ],
        );
        assert_eq!(
            out[..2],
            [
                Output::Forward(Motion {
                    slot: 0,
                    x: 0.5,
                    y: 0.5
                }),
                Output::Forward(Cancel)
            ],
            "a candidate the app never saw ends with nothing: {out:?}"
        );
        assert_eq!(out.len(), 4, "{out:?}");
    }

    #[test]
    fn the_top_edge_is_the_shells_beside_a_resting_finger() {
        let mut r = resting();
        let out = feed(
            &mut r,
            &[
                (
                    200_000,
                    Down {
                        slot: 1,
                        x: 0.9,
                        y: 0.01,
                    },
                ),
                (200_000, Frame),
            ],
        );
        assert!(
            matches!(
                out[..],
                [
                    Output::EdgeBegin {
                        edge: Edge::Top,
                        ..
                    },
                    Output::EdgeUpdate { .. }
                ]
            ),
            "{out:?}"
        );
        let out = feed(&mut r, &[(230_000, Up { slot: 1 }), (230_000, Frame)]);
        assert!(
            matches!(
                out[..],
                [Output::EdgeEnd {
                    outcome: EdgeOutcome::Tap,
                    ..
                }]
            ),
            "{out:?}"
        );
        let out = feed(&mut r, &[(240_000, Up { slot: 0 }), (240_000, Frame)]);
        assert_eq!(
            out,
            [Output::Forward(Up { slot: 0 }), Output::Forward(Frame)]
        );
    }

    #[test]
    fn fingers_landing_together_at_an_edge_are_still_the_apps() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (0, Frame),
                (
                    30_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (30_000, Frame),
                (
                    120_000,
                    Motion {
                        slot: 1,
                        x: 0.3,
                        y: 0.8,
                    },
                ),
                (120_000, Frame),
            ],
        );
        assert!(
            out.iter().all(|o| matches!(o, Output::Forward(_))) && of_slot(&out, 1),
            "{out:?}"
        );
    }

    #[test]
    fn another_finger_landing_gives_the_edge_candidate_to_the_app() {
        let mut r = resting();
        feed(
            &mut r,
            &[
                (
                    200_000,
                    Down {
                        slot: 1,
                        x: 0.3,
                        y: 0.995,
                    },
                ),
                (200_000, Frame),
            ],
        );
        let out = feed(
            &mut r,
            &[
                (
                    300_000,
                    Down {
                        slot: 2,
                        x: 0.6,
                        y: 0.5,
                    },
                ),
                (300_000, Frame),
            ],
        );
        assert_eq!(
            out,
            [
                Output::Forward(Down {
                    slot: 1,
                    x: 0.3,
                    y: 0.995
                }),
                Output::Forward(Down {
                    slot: 2,
                    x: 0.6,
                    y: 0.5
                }),
                Output::Forward(Frame)
            ]
        );
        let out = feed(
            &mut r,
            &[
                (
                    350_000,
                    Motion {
                        slot: 1,
                        x: 0.3,
                        y: 0.8,
                    },
                ),
                (350_000, Frame),
            ],
        );
        assert!(
            out.iter().all(|o| matches!(o, Output::Forward(_))),
            "{out:?}"
        );
    }

    #[test]
    fn app_sequences_keep_their_closing_frame() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.4,
                        y: 0.5,
                    },
                ),
                (0, Frame),
                (9_000, Up { slot: 0 }),
                (9_000, Frame),
            ],
        );
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn third_finger_after_the_window_stays_with_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.4,
                        y: 0.5,
                    },
                ),
                (
                    0,
                    Down {
                        slot: 1,
                        x: 0.5,
                        y: 0.5,
                    },
                ),
                (0, Frame),
                (
                    80_000,
                    Down {
                        slot: 2,
                        x: 0.6,
                        y: 0.5,
                    },
                ),
                (80_000, Frame),
                (
                    120_000,
                    Motion {
                        slot: 0,
                        x: 0.1,
                        y: 0.5,
                    },
                ),
                (120_000, Frame),
            ],
        );
        assert!(out.iter().all(|o| matches!(o, Output::Forward(_))));
    }

    #[test]
    fn small_jitter_is_not_a_swipe() {
        let mut r = Recognizer::new(Config::default());
        let mut out = feed(&mut r, &three_down(0));
        out.extend(feed(&mut r, &move_all(100_000, 0.005)));
        assert!(out.iter().all(|o| matches!(o, Output::Forward(_))));
    }

    #[test]
    fn vertical_motion_locks_vertical() {
        let mut r = Recognizer::new(Config::default());
        feed(&mut r, &three_down(0));
        let out = feed(
            &mut r,
            &[
                (
                    100_000,
                    Motion {
                        slot: 0,
                        x: 0.4,
                        y: 0.6,
                    },
                ),
                (
                    100_000,
                    Motion {
                        slot: 1,
                        x: 0.5,
                        y: 0.6,
                    },
                ),
                (
                    100_000,
                    Motion {
                        slot: 2,
                        x: 0.6,
                        y: 0.6,
                    },
                ),
                (100_000, Frame),
            ],
        );
        assert!(has(&out, |o| *o
            == Output::SwipeBegin {
                axis: Axis::Vertical,
                fingers: 3
            }));
    }
    fn swipe_up(r: &mut Recognizer, t: u64, slots: u32) -> Vec<Output> {
        let mut events: Vec<_> = (0..slots)
            .map(|s| {
                (
                    t,
                    Motion {
                        slot: s,
                        x: 0.35 + s as f64 * 0.1,
                        y: 0.4,
                    },
                )
            })
            .collect();
        events.push((t, Frame));
        feed(r, &events)
    }

    #[test]
    fn a_fourth_finger_inside_the_window_makes_a_four_finger_swipe() {
        let mut r = Recognizer::new(Config::default());
        let mut events = three_down(0);
        events.extend([
            (
                30_000,
                Down {
                    slot: 3,
                    x: 0.65,
                    y: 0.5,
                },
            ),
            (30_000, Frame),
        ]);
        feed(&mut r, &events);
        let out = swipe_up(&mut r, 120_000, 4);
        assert!(
            has(&out, |o| *o
                == Output::SwipeBegin {
                    axis: Axis::Vertical,
                    fingers: 4
                }),
            "{out:?}"
        );
        assert!(has(&out, |o| *o == Output::CancelApp));
        let out = feed(&mut r, &[(140_000, Up { slot: 3 }), (140_000, Frame)]);
        assert!(
            has(&out, |o| matches!(o, Output::SwipeEnd { .. })),
            "lifting the fourth ends it too"
        );
    }

    #[test]
    fn a_fourth_finger_after_the_window_is_not_counted() {
        let mut r = Recognizer::new(Config::default());
        let mut events = three_down(0);
        events.extend([
            (
                80_000,
                Down {
                    slot: 3,
                    x: 0.65,
                    y: 0.5,
                },
            ),
            (80_000, Frame),
        ]);
        feed(&mut r, &events);
        let out = swipe_up(&mut r, 120_000, 4);
        assert!(
            has(&out, |o| *o
                == Output::SwipeBegin {
                    axis: Axis::Vertical,
                    fingers: 3
                }),
            "{out:?}"
        );
    }

    #[test]
    fn third_and_fourth_fingers_after_the_window_stay_with_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.35,
                        y: 0.5,
                    },
                ),
                (
                    0,
                    Down {
                        slot: 1,
                        x: 0.45,
                        y: 0.5,
                    },
                ),
                (0, Frame),
                (
                    70_000,
                    Down {
                        slot: 2,
                        x: 0.55,
                        y: 0.5,
                    },
                ),
                (
                    75_000,
                    Down {
                        slot: 3,
                        x: 0.65,
                        y: 0.5,
                    },
                ),
                (75_000, Frame),
            ],
        );
        assert!(out.iter().all(|o| matches!(o, Output::Forward(_))));
        let out = swipe_up(&mut r, 120_000, 4);
        assert!(
            out.iter().all(|o| matches!(o, Output::Forward(_))),
            "{out:?}"
        );
    }

    /// Four fingers around (cx, cy), `r` mm from it, as one frame of downs or motions.
    fn ring(
        t: u64,
        kind: fn(u32, f64, f64) -> TouchEvent,
        center: (f64, f64),
        r: f64,
    ) -> Vec<(u64, TouchEvent)> {
        let screen = Config::default().screen_mm;
        let mut events: Vec<_> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .enumerate()
            .map(|(s, (ux, uy))| {
                let (dx, dy) = (
                    ux * r / std::f64::consts::SQRT_2 / screen.0,
                    uy * r / std::f64::consts::SQRT_2 / screen.1,
                );
                (t, kind(s as u32, center.0 + dx, center.1 + dy))
            })
            .collect();
        events.push((t, Frame));
        events
    }

    fn down(slot: u32, x: f64, y: f64) -> TouchEvent {
        Down { slot, x, y }
    }

    fn motion(slot: u32, x: f64, y: f64) -> TouchEvent {
        Motion { slot, x, y }
    }

    #[test]
    fn four_fingers_gathering_make_a_pinch_in() {
        let mut r = Recognizer::new(Config::default());
        feed(&mut r, &ring(0, down, (0.5, 0.5), 30.0));
        let out = feed(&mut r, &ring(100_000, motion, (0.5, 0.5), 28.5));
        assert!(
            !has(&out, |o| matches!(o, Output::PinchBegin { .. })),
            "under the threshold: {out:?}"
        );
        let out = feed(&mut r, &ring(108_000, motion, (0.5, 0.5), 26.0));
        let spread = 30.0 / Config::default().screen_mm.1;
        assert!(
            has(
                &out,
                |o| matches!(o, Output::PinchBegin { fingers: 4, spread: s } if (s - spread).abs() < 1e-9)
            ),
            "{out:?}"
        );
        assert!(has(&out, |o| *o == Output::CancelApp));
        assert!(
            has(
                &out,
                |o| matches!(o, Output::SwipeUpdate { delta } if (delta + 4.0 / 118.4).abs() < 1e-9)
            ),
            "{out:?}"
        );
        let out = feed(&mut r, &ring(116_000, motion, (0.5, 0.5), 18.0));
        assert!(
            has(
                &out,
                |o| matches!(o, Output::SwipeUpdate { delta } if (delta + 12.0 / 118.4).abs() < 1e-9)
            ),
            "{out:?}"
        );
        let out = feed(&mut r, &[(124_000, Up { slot: 0 }), (124_000, Frame)]);
        assert!(
            has(
                &out,
                |o| matches!(o, Output::SwipeEnd { delta, velocity } if *delta < 0.0 && *velocity < 0.0)
            ),
            "{out:?}"
        );
    }

    #[test]
    fn three_fingers_spreading_make_a_pinch_out() {
        let mut r = Recognizer::new(Config::default());
        feed(&mut r, &three_down(0));
        let out = feed(
            &mut r,
            &[
                (
                    100_000,
                    Motion {
                        slot: 0,
                        x: 0.37,
                        y: 0.5,
                    },
                ),
                (
                    100_000,
                    Motion {
                        slot: 2,
                        x: 0.63,
                        y: 0.5,
                    },
                ),
                (100_000, Frame),
            ],
        );
        assert!(
            has(&out, |o| matches!(o, Output::PinchBegin { fingers: 3, .. })),
            "{out:?}"
        );
        assert!(has(
            &out,
            |o| matches!(o, Output::SwipeUpdate { delta } if *delta > 0.0)
        ));
    }

    #[test]
    fn a_pinch_that_drifts_stays_a_pinch_and_a_swipe_that_spreads_stays_a_swipe() {
        let mut r = Recognizer::new(Config::default());
        feed(&mut r, &ring(0, down, (0.5, 0.5), 30.0));
        let out = feed(&mut r, &ring(100_000, motion, (0.51, 0.5), 25.0));
        assert!(
            has(&out, |o| matches!(o, Output::PinchBegin { .. })),
            "1.9 mm of drift under 5 mm of gathering: {out:?}"
        );
        assert!(!has(&out, |o| matches!(o, Output::SwipeBegin { .. })));

        let mut r = Recognizer::new(Config::default());
        feed(&mut r, &ring(0, down, (0.5, 0.5), 30.0));
        let out = feed(&mut r, &ring(100_000, motion, (0.5, 0.44), 32.0));
        assert!(
            has(&out, |o| *o
                == Output::SwipeBegin {
                    axis: Axis::Vertical,
                    fingers: 4
                }),
            "7 mm up, 2 mm apart: {out:?}"
        );
        assert!(!has(&out, |o| matches!(o, Output::PinchBegin { .. })));
        let out = feed(&mut r, &ring(108_000, motion, (0.5, 0.40), 40.0));
        assert!(
            has(
                &out,
                |o| matches!(o, Output::SwipeUpdate { delta } if (delta + 0.1).abs() < 1e-9)
            ),
            "once a swipe, spreading does not change it: {out:?}"
        );
    }

    #[test]
    fn the_pinch_threshold_is_in_mm() {
        let config = Config {
            pinch_threshold_mm: 8.0,
            ..Config::default()
        };
        let mut r = Recognizer::new(config);
        feed(&mut r, &ring(0, down, (0.5, 0.5), 30.0));
        let out = feed(&mut r, &ring(100_000, motion, (0.5, 0.5), 24.0));
        assert!(
            out.iter().all(|o| matches!(o, Output::Forward(_))),
            "6 mm is under 8 mm: {out:?}"
        );
        let out = feed(&mut r, &ring(108_000, motion, (0.5, 0.5), 21.0));
        assert!(
            has(&out, |o| matches!(o, Output::PinchBegin { .. })),
            "{out:?}"
        );
    }

    fn swipe_in(r: &mut Recognizer, (x, y): (f64, f64), (dx, dy): (f64, f64)) -> Vec<Output> {
        let mut out = feed(r, &[(0, Down { slot: 0, x, y }), (0, Frame)]);
        out.extend(feed(
            r,
            &[
                (
                    80_000,
                    Motion {
                        slot: 0,
                        x: x + dx,
                        y: y + dy,
                    },
                ),
                (80_000, Frame),
            ],
        ));
        out.extend(feed(r, &[(120_000, Up { slot: 0 }), (120_000, Frame)]));
        out
    }

    #[test]
    fn a_zone_with_no_action_is_the_apps() {
        let out = swipe_in(
            &mut Recognizer::new(Config::default()),
            (0.995, 0.5),
            (-0.07, 0.0),
        );
        assert!(out.iter().all(to_app), "right.center does nothing: {out:?}");
        let out = swipe_in(
            &mut Recognizer::new(Config::default()),
            (0.005, 0.8),
            (0.07, 0.0),
        );
        assert!(out.iter().all(to_app), "nor does the left edge: {out:?}");
    }

    #[test]
    fn the_left_edge_swipes_inward_once_a_zone_has_an_action() {
        let mut config = Config::default();
        config.zone_actions[Edge::Left as usize][Zone::Center as usize] =
            Some(EdgeAction::Keyboard);
        let out = swipe_in(&mut Recognizer::new(config), (0.005, 0.5), (0.07, 0.0));
        assert!(
            has(&out, |o| matches!(
                o,
                Output::EdgeBegin {
                    edge: Edge::Left,
                    zone: Zone::Center,
                    action: EdgeAction::Keyboard,
                    ..
                }
            )),
            "{out:?}"
        );
        assert!(
            has(&out, |o| matches!(
                o,
                Output::EdgeEnd {
                    outcome: EdgeOutcome::Stage(1),
                    ..
                }
            )),
            "{out:?}"
        );
    }

    #[test]
    fn the_zone_follows_where_the_boundaries_are() {
        let mut config = Config::default();
        let out = swipe_in(
            &mut Recognizer::new(config.clone()),
            (0.995, 0.62),
            (-0.07, 0.0),
        );
        assert!(out.iter().all(to_app), "above the bottom third: {out:?}");
        config.zones.0[Edge::Right as usize].1 = 0.6;
        let out = swipe_in(&mut Recognizer::new(config), (0.995, 0.62), (-0.07, 0.0));
        assert!(
            has(&out, |o| matches!(
                o,
                Output::EdgeBegin {
                    zone: Zone::Last,
                    action: EdgeAction::Keyboard,
                    ..
                }
            )),
            "{out:?}"
        );
    }

    #[test]
    fn the_top_edge_says_its_zone() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.5,
                        y: 0.01,
                    },
                ),
                (0, Frame),
            ],
        );
        assert!(
            matches!(
                out[0],
                Output::EdgeBegin {
                    edge: Edge::Top,
                    zone: Zone::Center,
                    action: EdgeAction::Notifications,
                    ..
                }
            ),
            "{out:?}"
        );
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[
                (
                    0,
                    Down {
                        slot: 0,
                        x: 0.1,
                        y: 0.01,
                    },
                ),
                (0, Frame),
            ],
        );
        assert!(
            matches!(
                out[0],
                Output::EdgeBegin {
                    zone: Zone::First,
                    action: EdgeAction::Zoom,
                    ..
                }
            ),
            "{out:?}"
        );
    }
}
