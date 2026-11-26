//! A touchpad's swipes and pinches, as libinput reports them, turned into the touchscreen
//! recognizer's outputs: the shell follows three or four fingers on a touchpad as it does on the
//! screen.

use crate::{Axis, Output, VelocityTracker};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadConfig {
    /// How far the fingers go (libinput's units, a pointer's pixels) for the whole screen.
    pub distance: f64,
    /// The axis is chosen once the fingers have gone this far.
    pub lock: f64,
    pub velocity_window_us: u64,
}

impl Default for PadConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl PadConfig {
    pub const DEFAULT: Self = Self {
        distance: 400.0,
        lock: 6.0,
        velocity_window_us: 100_000,
    };
}

/// What libinput says of a touchpad gesture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PadEvent {
    SwipeBegin {
        fingers: usize,
    },
    SwipeUpdate {
        dx: f64,
        dy: f64,
    },
    SwipeEnd {
        cancelled: bool,
    },
    PinchBegin {
        fingers: usize,
    },
    /// `scale`: the fingers' spread against the begin's.
    PinchUpdate {
        scale: f64,
    },
    PinchEnd {
        cancelled: bool,
    },
}

/// The spread a pinch is said to start at, in screen heights: the delta is the change of the
/// spread, so the zoom that follows it goes as `scale`.
const SPREAD: f64 = 0.25;

#[derive(Debug, Clone)]
enum State {
    Idle,
    /// Fingers down, the axis not chosen yet.
    Choosing {
        fingers: usize,
        moved: (f64, f64),
    },
    /// Fingers down for a pinch, before its first scale.
    Gathering {
        fingers: usize,
    },
    Swiping {
        axis: Axis,
        delta: f64,
        tracker: VelocityTracker,
    },
    Pinching {
        delta: f64,
        tracker: VelocityTracker,
    },
}

#[derive(Debug, Clone)]
pub struct Touchpad {
    pub config: PadConfig,
    state: State,
}

impl Default for Touchpad {
    fn default() -> Self {
        Self {
            config: PadConfig::default(),
            state: State::Idle,
        }
    }
}

impl Touchpad {
    pub fn is_active(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    /// A begin is followed by its first update at once, which says the way it goes.
    pub fn handle(&mut self, t_us: u64, event: PadEvent) -> Vec<Output> {
        let window = self.config.velocity_window_us;
        match (event, &mut self.state) {
            (PadEvent::SwipeBegin { fingers }, _) => {
                self.state = State::Choosing {
                    fingers,
                    moved: (0.0, 0.0),
                };
                Vec::new()
            }
            (PadEvent::SwipeUpdate { dx, dy }, State::Choosing { fingers, moved }) => {
                let (x, y) = (moved.0 + dx, moved.1 + dy);
                *moved = (x, y);
                if x.hypot(y) < self.config.lock {
                    return Vec::new();
                }
                let fingers = *fingers;
                let (axis, along) = if x.abs() >= y.abs() {
                    (Axis::Horizontal, x)
                } else {
                    (Axis::Vertical, y)
                };
                let delta = along / self.config.distance;
                let mut tracker = VelocityTracker::new(window);
                tracker.push(t_us, delta);
                self.state = State::Swiping {
                    axis,
                    delta,
                    tracker,
                };
                vec![
                    Output::SwipeBegin { axis, fingers },
                    Output::SwipeUpdate { delta },
                ]
            }
            (
                PadEvent::SwipeUpdate { dx, dy },
                State::Swiping {
                    axis,
                    delta,
                    tracker,
                },
            ) => {
                let along = if *axis == Axis::Horizontal { dx } else { dy };
                *delta += along / self.config.distance;
                tracker.push(t_us, *delta);
                vec![Output::SwipeUpdate { delta: *delta }]
            }
            (PadEvent::PinchBegin { fingers }, _) => {
                self.state = State::Gathering { fingers };
                Vec::new()
            }
            (PadEvent::PinchUpdate { scale }, State::Gathering { fingers }) => {
                let fingers = *fingers;
                let delta = (scale - 1.0) * SPREAD;
                let mut tracker = VelocityTracker::new(window);
                tracker.push(t_us, delta);
                self.state = State::Pinching { delta, tracker };
                vec![
                    Output::PinchBegin {
                        fingers,
                        spread: SPREAD,
                    },
                    Output::SwipeUpdate { delta },
                ]
            }
            (PadEvent::PinchUpdate { scale }, State::Pinching { delta, tracker }) => {
                *delta = (scale - 1.0) * SPREAD;
                tracker.push(t_us, *delta);
                vec![Output::SwipeUpdate { delta: *delta }]
            }
            (PadEvent::SwipeEnd { cancelled } | PadEvent::PinchEnd { cancelled }, _) => {
                let ended = match std::mem::replace(&mut self.state, State::Idle) {
                    State::Swiping { delta, tracker, .. } | State::Pinching { delta, tracker } => {
                        (delta, tracker.velocity())
                    }
                    _ => return Vec::new(),
                };
                // Cancelled (a finger more or fewer): back to where it began.
                let (delta, velocity) = if cancelled { (0.0, 0.0) } else { ended };
                vec![Output::SwipeEnd { delta, velocity }]
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swipe(pad: &mut Touchpad, steps: &[(f64, f64)]) -> Vec<Output> {
        let mut out = pad.handle(0, PadEvent::SwipeBegin { fingers: 3 });
        for (i, &(dx, dy)) in steps.iter().enumerate() {
            out.extend(pad.handle((i as u64 + 1) * 10_000, PadEvent::SwipeUpdate { dx, dy }));
        }
        out
    }

    #[test]
    fn a_swipe_chooses_its_axis_and_goes_by_the_screen() {
        let mut pad = Touchpad::default();
        let out = swipe(&mut pad, &[(-2.0, 1.0), (-8.0, 1.0), (-30.0, 2.0)]);
        assert_eq!(
            out[0],
            Output::SwipeBegin {
                axis: Axis::Horizontal,
                fingers: 3
            }
        );
        assert_eq!(
            out[1],
            Output::SwipeUpdate {
                delta: -10.0 / 400.0
            },
            "begun with what moved so far"
        );
        assert_eq!(
            out[2],
            Output::SwipeUpdate {
                delta: -40.0 / 400.0
            }
        );
        let end = pad.handle(40_000, PadEvent::SwipeEnd { cancelled: false });
        let [Output::SwipeEnd { delta, velocity }] = end[..] else {
            panic!("{end:?}")
        };
        assert_eq!(delta, -0.1);
        assert!(velocity < -1.0, "{velocity}");
        assert!(!pad.is_active());
    }

    #[test]
    fn up_and_down_and_a_cancel() {
        let mut pad = Touchpad::default();
        let out = swipe(&mut pad, &[(1.0, 20.0)]);
        assert_eq!(
            out[0],
            Output::SwipeBegin {
                axis: Axis::Vertical,
                fingers: 3
            }
        );
        assert_eq!(
            pad.handle(20_000, PadEvent::SwipeEnd { cancelled: true }),
            [Output::SwipeEnd {
                delta: 0.0,
                velocity: 0.0
            }]
        );
        assert!(
            swipe(&mut pad, &[(1.0, 1.0)]).is_empty(),
            "not far enough to choose"
        );
        assert!(
            pad.handle(20_000, PadEvent::SwipeEnd { cancelled: false })
                .is_empty(),
            "nothing begun, nothing ends"
        );
    }

    #[test]
    fn a_pinch_goes_by_its_scale() {
        let mut pad = Touchpad::default();
        assert!(
            pad.handle(0, PadEvent::PinchBegin { fingers: 4 })
                .is_empty()
        );
        let out = pad.handle(10_000, PadEvent::PinchUpdate { scale: 0.9 });
        assert_eq!(
            out[0],
            Output::PinchBegin {
                fingers: 4,
                spread: SPREAD
            }
        );
        let Output::SwipeUpdate { delta } = out[1] else {
            panic!()
        };
        assert!(
            (delta / SPREAD + 0.1).abs() < 1e-9,
            "the zoom goes as the scale"
        );
        pad.handle(20_000, PadEvent::PinchUpdate { scale: 0.5 });
        let end = pad.handle(30_000, PadEvent::PinchEnd { cancelled: false });
        assert!(
            matches!(end[..], [Output::SwipeEnd { delta, .. }] if (delta + 0.5 * SPREAD).abs() < 1e-9)
        );
    }
}
