use std::collections::BTreeMap;

use crate::{TouchEvent, VelocityTracker};

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Physical size of the screen in its current orientation.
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
    SwipeBegin { axis: Axis },
    SwipeUpdate { delta: f64 },
    SwipeEnd { delta: f64, velocity: f64 },
}

#[derive(Debug, Clone)]
enum State {
    Idle,
    Observing { first_down_us: u64 },
    Candidate { slots: Vec<u32>, start: (f64, f64) },
    Swiping { slots: Vec<u32>, start: (f64, f64), axis: Axis, delta: f64, tracker: VelocityTracker },
    Draining,
    AppOnly,
}

#[derive(Debug, Clone)]
pub struct Recognizer {
    pub config: Config,
    state: State,
    fingers: BTreeMap<u32, (f64, f64)>,
}

impl Recognizer {
    pub fn new(config: Config) -> Self {
        Self { config, state: State::Idle, fingers: BTreeMap::new() }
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

        let forwarding = matches!(self.state, State::Idle | State::Observing { .. } | State::Candidate { .. } | State::AppOnly);
        if forwarding {
            out.push(Output::Forward(event));
        }

        let state = std::mem::replace(&mut self.state, State::Idle);
        self.state = match (state, event) {
            (State::Swiping { delta, .. }, TouchEvent::Cancel) => {
                out.push(Output::SwipeEnd { delta, velocity: 0.0 });
                State::Idle
            }
            (_, TouchEvent::Cancel) => State::Idle,

            (State::Idle, TouchEvent::Down { .. }) => self.after_down(t_us, t_us),
            (State::Observing { first_down_us }, TouchEvent::Down { .. }) => self.after_down(first_down_us, t_us),

            (State::Candidate { slots, start }, TouchEvent::Frame) => {
                let now = self.centroid(&slots);
                let (dx, dy) = self.mm(now.0 - start.0, now.1 - start.1);
                if dx.hypot(dy) > self.config.move_threshold_mm {
                    let axis = if dx.abs() >= dy.abs() { Axis::Horizontal } else { Axis::Vertical };
                    let delta = along(axis, start, now);
                    let mut tracker = VelocityTracker::new(self.config.velocity_window_us);
                    tracker.push(t_us, delta);
                    // The cancel closes this frame in place of the frame event; a cancel sent after the
                    // frame has nothing pending and smithay drops it.
                    out.pop();
                    out.extend([Output::CancelApp, Output::SwipeBegin { axis }, Output::SwipeUpdate { delta }]);
                    State::Swiping { slots, start, axis, delta, tracker }
                } else {
                    State::Candidate { slots, start }
                }
            }
            (State::Candidate { slots, .. }, TouchEvent::Up { slot }) if slots.contains(&slot) => State::AppOnly,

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
            (state, _) => state,
        };
        // Reset only on the frame that closes the last lift, so that frame follows the old owner.
        if event == TouchEvent::Frame && self.fingers.is_empty() {
            self.state = State::Idle;
        }
        out
    }

    fn after_down(&self, first_down_us: u64, t_us: u64) -> State {
        let n = self.config.shell_fingers;
        match self.fingers.len() {
            len if len < n => State::Observing { first_down_us },
            len if len == n && t_us - first_down_us <= self.config.decision_window_us => {
                let slots: Vec<u32> = self.fingers.keys().copied().collect();
                State::Candidate { start: self.centroid(&slots), slots }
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
        assert!(has(&out, |o| *o == Output::SwipeBegin { axis: Axis::Horizontal }));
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
        assert!(has(&out, |o| *o == Output::SwipeBegin { axis: Axis::Vertical }));
    }
}
