use std::collections::BTreeMap;

use crate::{Edge, EdgeChange, EdgeDrag, EdgeOutcome, TouchEvent, VelocityTracker};

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub screen_mm: (f64, f64),
    pub shell_fingers: usize,
    /// The last shell finger must land this soon after the first one.
    pub decision_window_us: u64,
    pub move_threshold_mm: f64,
    pub velocity_window_us: u64,
    /// Release projection: position + velocity × this.
    pub projection_decel_s: f64,
    /// Fraction of the step the projection must pass to commit.
    pub commit_fraction: f64,
    pub spring_omega: f64,
    /// Touches starting this close to the top or bottom edge belong to the shell at once.
    pub edge_mm: f64,
    /// The top edge's zone, which also covers the strip so a tap anywhere on it is the shell's.
    pub top_edge_mm: f64,
    pub dock_threshold_mm: f64,
    pub control_center_mm: f64,
    /// An edge drag released closer than this to the edge does nothing.
    pub edge_cancel_mm: f64,
    /// Past this the bottom edge asks for home rather than the overview.
    pub home_mm: f64,
    /// A bottom-edge release this fast upward is a flick home; this fast downward cancels.
    pub edge_flick_mm_s: f64,
    /// The right edge calls the keyboard below this fraction of the height.
    pub keyboard_edge_from: f64,
    pub keyboard_mm: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            screen_mm: (189.5, 118.4),
            shell_fingers: 3,
            decision_window_us: 60_000,
            move_threshold_mm: 3.0,
            velocity_window_us: 100_000,
            projection_decel_s: 0.4,
            commit_fraction: 0.5,
            spring_omega: 20.0,
            edge_mm: 3.5,
            top_edge_mm: 5.0,
            dock_threshold_mm: 25.0,
            control_center_mm: 40.0,
            edge_cancel_mm: 2.0,
            home_mm: 50.0,
            edge_flick_mm_s: 300.0,
            keyboard_edge_from: 0.6,
            keyboard_mm: 10.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// Distances are in screen-normalized units along the swipe axis (1.0 = the screen's extent).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Output {
    Forward(TouchEvent),
    CancelApp,
    /// `fingers`: how many landed inside the decision window; later ones ride along uncounted.
    SwipeBegin { axis: Axis, fingers: usize },
    SwipeUpdate { delta: f64 },
    SwipeEnd { delta: f64, velocity: f64 },
    /// `along`: where it started along the edge (0..1), which picks the top edge's zone.
    EdgeBegin { edge: Edge, along: f64 },
    /// Distance from the edge as a fraction of the screen height.
    EdgeUpdate { progress: f64 },
    EdgeChange(EdgeChange),
    EdgeEnd { outcome: EdgeOutcome },
}

#[derive(Debug, Clone)]
enum State {
    Idle,
    Observing { first_down_us: u64 },
    Candidate { slots: Vec<u32>, start: (f64, f64), first_down_us: u64 },
    Swiping { slots: Vec<u32>, start: (f64, f64), axis: Axis, delta: f64, tracker: VelocityTracker },
    Edge { slot: u32, drag: EdgeDrag },
    /// A finger on the keyboard's part of the right edge: the app's unless it swipes inward.
    SideCandidate { slot: u32, start: (f64, f64), first_down_us: u64 },
    Draining,
    AppOnly,
}

#[derive(Debug, Clone)]
pub struct Recognizer {
    pub config: Config,
    state: State,
    fingers: BTreeMap<u32, (f64, f64)>,
    /// Latest positions not yet passed to the app while its motion is held back.
    held: BTreeMap<u32, (f64, f64)>,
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
            fingers: BTreeMap::new(),
            held: BTreeMap::new(),
            sent: BTreeMap::new(),
            dirty: false,
        }
    }

    pub fn fingers(&self) -> Vec<u32> {
        self.fingers.keys().copied().collect()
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

        let mut side = false;
        if let (State::Idle, TouchEvent::Down { slot, x, y }) = (&self.state, event) {
            let edge_y = self.config.edge_mm / self.config.screen_mm.1;
            let edge_x = self.config.edge_mm / self.config.screen_mm.0;
            let edge = if y >= 1.0 - edge_y {
                Some(Edge::Bottom)
            } else if y <= self.config.top_edge_mm.max(self.config.edge_mm) / self.config.screen_mm.1 {
                Some(Edge::Top)
            } else {
                None
            };
            if let Some(edge) = edge {
                let drag = EdgeDrag::new(edge, t_us, (x, y), &self.config);
                out.extend([Output::EdgeBegin { edge, along: x }, Output::EdgeUpdate { progress: drag.progress(&self.config) }]);
                self.state = State::Edge { slot, drag };
                return out;
            }
            side = x >= 1.0 - edge_x && y >= self.config.keyboard_edge_from;
        }
        if let State::Observing { first_down_us } = self.state
            && t_us > first_down_us + self.config.decision_window_us
        {
            self.flush_held(&mut out);
        }
        if matches!(
            self.state,
            State::Idle | State::Observing { .. } | State::Candidate { .. } | State::SideCandidate { .. } | State::AppOnly
        ) {
            self.forward(t_us, event, &mut out);
        }

        let state = std::mem::replace(&mut self.state, State::Idle);
        self.state = match (state, event) {
            (State::Swiping { delta, .. }, TouchEvent::Cancel) => {
                out.push(Output::SwipeEnd { delta, velocity: 0.0 });
                State::Idle
            }
            (State::Edge { .. }, TouchEvent::Cancel) => {
                out.push(Output::EdgeEnd { outcome: EdgeOutcome::Cancel });
                State::Idle
            }
            (_, TouchEvent::Cancel) => State::Idle,

            (State::Idle, TouchEvent::Down { slot, x, y }) if side => {
                State::SideCandidate { slot, start: (x, y), first_down_us: t_us }
            }
            (State::Idle, TouchEvent::Down { .. }) => self.after_down(t_us, t_us),
            (State::SideCandidate { first_down_us, .. }, TouchEvent::Down { .. }) => self.after_down(first_down_us, t_us),
            (State::SideCandidate { slot, start, first_down_us }, TouchEvent::Frame) => {
                let now = self.fingers.get(&slot).copied().unwrap_or(start);
                let (inward, along) = self.mm(start.0 - now.0, now.1 - start.1);
                if inward.hypot(along) <= self.config.move_threshold_mm {
                    State::SideCandidate { slot, start, first_down_us }
                } else if inward > along.abs() {
                    self.take_from_app(&mut out);
                    let mut drag = EdgeDrag::new(Edge::Right, t_us, start, &self.config);
                    out.push(Output::EdgeBegin { edge: Edge::Right, along: start.1 });
                    out.extend(drag.update(t_us, now, &self.config).map(Output::EdgeChange));
                    out.push(Output::EdgeUpdate { progress: drag.progress(&self.config) });
                    State::Edge { slot, drag }
                } else {
                    // Along the edge (a scrollbar) or outward: the app's.
                    self.flush_held(&mut out);
                    State::AppOnly
                }
            }
            (State::SideCandidate { slot, .. }, TouchEvent::Up { slot: s }) if s == slot => State::AppOnly,
            (State::Observing { first_down_us }, TouchEvent::Down { .. }) => self.after_down(first_down_us, t_us),

            (State::Candidate { mut slots, first_down_us, .. }, TouchEvent::Down { slot, .. })
                if t_us - first_down_us <= self.config.decision_window_us =>
            {
                slots.push(slot);
                State::Candidate { start: self.centroid(&slots), slots, first_down_us }
            }
            (State::Candidate { slots, start, first_down_us }, TouchEvent::Frame) => {
                let now = self.centroid(&slots);
                let (dx, dy) = self.mm(now.0 - start.0, now.1 - start.1);
                if dx.hypot(dy) > self.config.move_threshold_mm {
                    let axis = if dx.abs() >= dy.abs() { Axis::Horizontal } else { Axis::Vertical };
                    let delta = along(axis, start, now);
                    let mut tracker = VelocityTracker::new(self.config.velocity_window_us);
                    tracker.push(t_us, delta);
                    self.take_from_app(&mut out);
                    out.extend([Output::SwipeBegin { axis, fingers: slots.len() }, Output::SwipeUpdate { delta }]);
                    State::Swiping { slots, start, axis, delta, tracker }
                } else {
                    State::Candidate { slots, start, first_down_us }
                }
            }
            (State::Candidate { slots, .. }, TouchEvent::Up { slot }) if slots.contains(&slot) => {
                self.flush_held(&mut out);
                State::AppOnly
            }

            (State::Swiping { slots, start, axis, mut tracker, .. }, TouchEvent::Frame) => {
                let delta = along(axis, start, self.centroid(&slots));
                tracker.push(t_us, delta);
                out.push(Output::SwipeUpdate { delta });
                State::Swiping { slots, start, axis, delta, tracker }
            }
            (State::Swiping { slots, delta, tracker, .. }, TouchEvent::Up { slot }) if slots.contains(&slot) => {
                out.push(Output::SwipeEnd { delta, velocity: tracker.velocity() });
                State::Draining
            }
            (State::Edge { slot, mut drag }, TouchEvent::Motion { slot: s, x, y }) if s == slot => {
                out.extend(drag.update(t_us, (x, y), &self.config).map(Output::EdgeChange));
                out.push(Output::EdgeUpdate { progress: drag.progress(&self.config) });
                State::Edge { slot, drag }
            }
            (State::Edge { slot, mut drag }, TouchEvent::Up { slot: s }) if s == slot => {
                out.push(Output::EdgeEnd { outcome: drag.release(&self.config) });
                State::Draining
            }
            (state, _) => state,
        };
        // Reset only on the frame that closes the last lift, so that frame follows the old owner.
        if event == TouchEvent::Frame && self.fingers.is_empty() {
            self.state = State::Idle;
            self.held.clear();
            self.sent.clear();
        }
        out
    }

    /// Ends the app's view of the touch with wl_touch.cancel and drops what it has not seen yet.
    fn take_from_app(&mut self, out: &mut Vec<Output>) {
        // smithay sends a touch cancel only to close a frame with events pending, so the cancel
        // replaces this frame, or follows a motion that goes nowhere.
        if out.last() == Some(&Output::Forward(TouchEvent::Frame)) {
            out.pop();
        } else if let Some((&slot, &(x, y))) = self.sent.iter().next() {
            out.push(Output::Forward(TouchEvent::Motion { slot, x, y }));
        }
        self.held.clear();
        self.dirty = false;
        out.push(Output::CancelApp);
    }

    /// Motion is held back during the decision window and while three fingers are a candidate,
    /// so a swipe's first fingers do not drag in the app before the shell takes them.
    fn holding(&self, t_us: u64) -> bool {
        match self.state {
            State::Observing { first_down_us } => t_us <= first_down_us + self.config.decision_window_us,
            State::Candidate { .. } | State::SideCandidate { .. } => true,
            _ => false,
        }
    }

    fn forward(&mut self, t_us: u64, event: TouchEvent, out: &mut Vec<Output>) {
        match event {
            TouchEvent::Motion { slot, x, y } if self.holding(t_us) => {
                self.held.insert(slot, (x, y));
            }
            TouchEvent::Up { slot } => {
                if let Some((x, y)) = self.held.remove(&slot) {
                    self.send(TouchEvent::Motion { slot, x, y }, out);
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
                self.held.clear();
                self.send(event, out);
                self.dirty = false;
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

    fn flush_held(&mut self, out: &mut Vec<Output>) {
        for (slot, (x, y)) in std::mem::take(&mut self.held) {
            self.send(TouchEvent::Motion { slot, x, y }, out);
        }
    }

    fn after_down(&self, first_down_us: u64, t_us: u64) -> State {
        let n = self.config.shell_fingers;
        match self.fingers.len() {
            len if len < n => State::Observing { first_down_us },
            len if len == n && t_us - first_down_us <= self.config.decision_window_us => {
                let slots: Vec<u32> = self.fingers.keys().copied().collect();
                State::Candidate { start: self.centroid(&slots), slots, first_down_us }
            }
            _ => State::AppOnly,
        }
    }

    fn centroid(&self, slots: &[u32]) -> (f64, f64) {
        let points: Vec<_> = slots.iter().filter_map(|s| self.fingers.get(s)).collect();
        let n = points.len().max(1) as f64;
        (points.iter().map(|p| p.0).sum::<f64>() / n, points.iter().map(|p| p.1).sum::<f64>() / n)
    }

    fn mm(&self, dx: f64, dy: f64) -> (f64, f64) {
        (dx * self.config.screen_mm.0, dy * self.config.screen_mm.1)
    }
}

fn along(axis: Axis, start: (f64, f64), now: (f64, f64)) -> f64 {
    match axis {
        Axis::Horizontal => now.0 - start.0,
        Axis::Vertical => now.1 - start.1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TouchEvent::*;

    fn feed(r: &mut Recognizer, events: &[(u64, TouchEvent)]) -> Vec<Output> {
        events.iter().flat_map(|&(t, e)| r.handle(t, e)).collect()
    }

    fn three_down(t: u64) -> Vec<(u64, TouchEvent)> {
        vec![
            (t, Down { slot: 0, x: 0.4, y: 0.5 }),
            (t, Down { slot: 1, x: 0.5, y: 0.5 }),
            (t, Down { slot: 2, x: 0.6, y: 0.5 }),
            (t, Frame),
        ]
    }

    fn move_all(t: u64, dx: f64) -> Vec<(u64, TouchEvent)> {
        vec![
            (t, Motion { slot: 0, x: 0.4 + dx, y: 0.5 }),
            (t, Motion { slot: 1, x: 0.5 + dx, y: 0.5 }),
            (t, Motion { slot: 2, x: 0.6 + dx, y: 0.5 }),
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
            &[(0, Down { slot: 0, x: 0.4, y: 0.5 }), (0, Down { slot: 1, x: 0.5, y: 0.5 }), (0, Frame),
              (50_000, Motion { slot: 0, x: 0.1, y: 0.5 }), (50_000, Motion { slot: 1, x: 0.2, y: 0.5 }), (50_000, Frame)],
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
        assert!(matches!(out[cancel - 1], Output::Forward(TouchEvent::Motion { .. })), "cancel takes the frame's place");
        assert!(!has(&out, |o| *o == Output::Forward(TouchEvent::Frame)));
        assert!(has(&out, |o| *o == Output::SwipeBegin { axis: Axis::Horizontal, fingers: 3 }));
        out = feed(&mut r, &move_all(128_000, -0.2));
        assert!(!has(&out, |o| matches!(o, Output::Forward(_))));
        assert!(has(&out, |o| matches!(o, Output::SwipeUpdate { delta } if (*delta + 0.2).abs() < 1e-9)));
        out = feed(&mut r, &[(136_000, Up { slot: 0 }), (136_000, Frame)]);
        assert!(has(&out, |o| matches!(o, Output::SwipeEnd { delta, velocity } if *delta < -0.19 && *velocity < 0.0)));
        out = feed(&mut r, &[(140_000, Up { slot: 1 }), (140_000, Up { slot: 2 }), (140_000, Frame)]);
        assert!(out.is_empty());
        out = feed(&mut r, &[(500_000, Down { slot: 0, x: 0.5, y: 0.5 }), (500_000, Frame)]);
        assert_eq!(out.len(), 2, "the next touch goes to the app again");
    }

    #[test]
    fn motion_inside_the_window_is_held_then_caught_up() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(&mut r, &[(0, Down { slot: 0, x: 0.5, y: 0.5 }), (0, Frame)]);
        assert_eq!(out.len(), 2, "the landing goes to the app at once");
        let out = feed(&mut r, &[(20_000, Motion { slot: 0, x: 0.52, y: 0.5 }), (20_000, Frame)]);
        assert!(out.is_empty(), "held: {out:?}");
        let out = feed(&mut r, &[(70_000, Motion { slot: 0, x: 0.55, y: 0.5 }), (70_000, Frame)]);
        assert_eq!(
            out,
            [
                Output::Forward(Motion { slot: 0, x: 0.52, y: 0.5 }),
                Output::Forward(Motion { slot: 0, x: 0.55, y: 0.5 }),
                Output::Forward(Frame)
            ]
        );
    }

    #[test]
    fn a_quick_tap_still_ends_where_the_finger_left() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[(0, Down { slot: 0, x: 0.5, y: 0.5 }), (0, Frame), (16_000, Motion { slot: 0, x: 0.51, y: 0.5 }),
              (16_000, Frame), (30_000, Up { slot: 0 }), (30_000, Frame)],
        );
        assert_eq!(
            out[2..],
            [Output::Forward(Motion { slot: 0, x: 0.51, y: 0.5 }), Output::Forward(Up { slot: 0 }), Output::Forward(Frame)]
        );
    }

    #[test]
    fn a_swipe_never_moves_the_app() {
        let mut r = Recognizer::new(Config::default());
        let mut out = feed(&mut r, &three_down(0));
        out.extend(feed(&mut r, &move_all(10_000, -0.01)));
        out.extend(feed(&mut r, &move_all(120_000, -0.03)));
        let moved = out.iter().any(|o| match o {
            Output::Forward(Motion { slot, x, .. }) => (*x - (0.4 + *slot as f64 * 0.1)).abs() > 1e-9,
            _ => false,
        });
        assert!(!moved, "{out:?}");
        assert!(has(&out, |o| *o == Output::CancelApp));
    }

    #[test]
    fn edge_touches_never_reach_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[(0, Down { slot: 0, x: 0.5, y: 0.995 }), (0, Frame), (50_000, Motion { slot: 0, x: 0.5, y: 0.8 }),
              (50_000, Frame), (60_000, Up { slot: 0 }), (60_000, Frame)],
        );
        assert!(!has(&out, |o| matches!(o, Output::Forward(_))), "{out:?}");
        assert!(matches!(out[0], Output::EdgeBegin { edge: Edge::Bottom, .. }));
        assert!(has(&out, |o| *o == Output::EdgeEnd { outcome: EdgeOutcome::Home }));
        let out = feed(&mut r, &[(500_000, Down { slot: 0, x: 0.5, y: 0.5 }), (500_000, Frame)]);
        assert_eq!(out.len(), 2, "the next interior touch goes to the app");
    }

    #[test]
    fn right_edge_taps_and_scrolls_stay_with_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(&mut r, &[(0, Down { slot: 0, x: 0.995, y: 0.8 }), (0, Frame), (50_000, Up { slot: 0 }), (50_000, Frame)]);
        assert_eq!(out.len(), 4, "a tap is the app's: {out:?}");
        let out = feed(
            &mut r,
            &[(100_000, Down { slot: 0, x: 0.995, y: 0.8 }), (100_000, Frame), (180_000, Motion { slot: 0, x: 0.995, y: 0.7 }), (180_000, Frame)],
        );
        assert!(out.iter().all(|o| matches!(o, Output::Forward(_))), "dragging along the edge is the app's: {out:?}");
    }

    #[test]
    fn right_edge_swiped_inward_calls_the_keyboard() {
        let mut r = Recognizer::new(Config::default());
        let mut out = feed(&mut r, &[(0, Down { slot: 0, x: 0.995, y: 0.8 }), (0, Frame)]);
        out.extend(feed(&mut r, &[(80_000, Motion { slot: 0, x: 0.93, y: 0.8 }), (80_000, Frame)]));
        assert!(has(&out, |o| *o == Output::CancelApp));
        assert!(has(&out, |o| matches!(o, Output::EdgeBegin { edge: Edge::Right, .. })));
        let out = feed(&mut r, &[(120_000, Up { slot: 0 }), (120_000, Frame)]);
        assert!(has(&out, |o| *o == Output::EdgeEnd { outcome: EdgeOutcome::Keyboard }));
    }

    #[test]
    fn app_sequences_keep_their_closing_frame() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(&mut r, &[(0, Down { slot: 0, x: 0.4, y: 0.5 }), (0, Frame), (9_000, Up { slot: 0 }), (9_000, Frame)]);
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn third_finger_after_the_window_stays_with_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[(0, Down { slot: 0, x: 0.4, y: 0.5 }), (0, Down { slot: 1, x: 0.5, y: 0.5 }), (0, Frame),
              (80_000, Down { slot: 2, x: 0.6, y: 0.5 }), (80_000, Frame),
              (120_000, Motion { slot: 0, x: 0.1, y: 0.5 }), (120_000, Frame)],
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
            &[(100_000, Motion { slot: 0, x: 0.4, y: 0.6 }), (100_000, Motion { slot: 1, x: 0.5, y: 0.6 }),
              (100_000, Motion { slot: 2, x: 0.6, y: 0.6 }), (100_000, Frame)],
        );
        assert!(has(&out, |o| *o == Output::SwipeBegin { axis: Axis::Vertical, fingers: 3 }));
    }
    fn swipe_up(r: &mut Recognizer, t: u64, slots: u32) -> Vec<Output> {
        let mut events: Vec<_> = (0..slots).map(|s| (t, Motion { slot: s, x: 0.35 + s as f64 * 0.1, y: 0.4 })).collect();
        events.push((t, Frame));
        feed(r, &events)
    }

    #[test]
    fn a_fourth_finger_inside_the_window_makes_a_four_finger_swipe() {
        let mut r = Recognizer::new(Config::default());
        let mut events = three_down(0);
        events.extend([(30_000, Down { slot: 3, x: 0.65, y: 0.5 }), (30_000, Frame)]);
        feed(&mut r, &events);
        let out = swipe_up(&mut r, 120_000, 4);
        assert!(has(&out, |o| *o == Output::SwipeBegin { axis: Axis::Vertical, fingers: 4 }), "{out:?}");
        assert!(has(&out, |o| *o == Output::CancelApp));
        let out = feed(&mut r, &[(140_000, Up { slot: 3 }), (140_000, Frame)]);
        assert!(has(&out, |o| matches!(o, Output::SwipeEnd { .. })), "lifting the fourth ends it too");
    }

    #[test]
    fn a_fourth_finger_after_the_window_is_not_counted() {
        let mut r = Recognizer::new(Config::default());
        let mut events = three_down(0);
        events.extend([(80_000, Down { slot: 3, x: 0.65, y: 0.5 }), (80_000, Frame)]);
        feed(&mut r, &events);
        let out = swipe_up(&mut r, 120_000, 4);
        assert!(has(&out, |o| *o == Output::SwipeBegin { axis: Axis::Vertical, fingers: 3 }), "{out:?}");
    }

    #[test]
    fn third_and_fourth_fingers_after_the_window_stay_with_the_app() {
        let mut r = Recognizer::new(Config::default());
        let out = feed(
            &mut r,
            &[(0, Down { slot: 0, x: 0.35, y: 0.5 }), (0, Down { slot: 1, x: 0.45, y: 0.5 }), (0, Frame),
              (70_000, Down { slot: 2, x: 0.55, y: 0.5 }), (75_000, Down { slot: 3, x: 0.65, y: 0.5 }), (75_000, Frame)],
        );
        assert!(out.iter().all(|o| matches!(o, Output::Forward(_))));
        let out = swipe_up(&mut r, 120_000, 4);
        assert!(out.iter().all(|o| matches!(o, Output::Forward(_))), "{out:?}");
    }
}
