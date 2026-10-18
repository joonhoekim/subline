//! Fingers on the input pad's touchpad as a touchpad's: one moves the pointer, taps click, two
//! scroll, three or more swipe as on a real touchpad. Points are in mm on the pad, times in µs.

use subline_ipc::PadGesture;

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;

/// A tap lifts within this and moves less than `TAP_MM`.
const TAP_US: u64 = 220_000;
const TAP_MM: f64 = 2.0;
/// After a tap, a finger down within this drags with the button held.
pub(super) const DRAG_US: u64 = 180_000;
/// Fingers together move this far before they scroll or swipe.
const START_MM: f64 = 1.5;
/// libinput's gesture units are 1/1000 inch.
const UNITS_PER_MM: f64 = 1000.0 / 25.4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    /// Pointer px for a mm of a slow finger; a fast one goes further.
    pub gain: f64,
    /// Scroll units for a mm.
    pub scroll: f64,
    pub natural: bool,
    pub tap: bool,
    pub tap_drag: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PadAction {
    Move(f64, f64),
    Button(u32, bool),
    Scroll(f64, f64),
    ScrollStop,
    Gesture(PadGesture),
}

#[derive(Debug, Clone, Copy)]
struct Finger {
    slot: u32,
    start: (f64, f64),
    at: (f64, f64),
    t_us: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Mode {
    #[default]
    Undecided,
    Point,
    Scroll,
    Swipe,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Drag {
    #[default]
    Idle,
    /// A tap's button is down until then, unless a finger comes to drag.
    Waiting { until: u64 },
    Dragging,
}

#[derive(Debug, Default)]
pub struct Trackpad {
    fingers: Vec<Finger>,
    /// Since the first finger came down: how many at most, when, and whether one went past a tap.
    most: usize,
    since: u64,
    moved: bool,
    mode: Mode,
    drag: Drag,
}

fn mean(fingers: &[Finger]) -> (f64, f64) {
    let n = fingers.len().max(1) as f64;
    (fingers.iter().map(|f| f.at.0).sum::<f64>() / n, fingers.iter().map(|f| f.at.1).sum::<f64>() / n)
}

impl Trackpad {
    /// When `tick` has something to do.
    pub fn deadline(&self) -> Option<u64> {
        match self.drag {
            Drag::Waiting { until } => Some(until),
            _ => None,
        }
    }

    pub fn down(&mut self, slot: u32, at: (f64, f64), t_us: u64) -> Vec<PadAction> {
        if self.fingers.is_empty() {
            self.most = 0;
            self.since = t_us;
            self.moved = false;
            self.mode = Mode::Undecided;
            if let Drag::Waiting { until } = self.drag
                && t_us < until
            {
                self.drag = Drag::Dragging;
            }
        }
        self.fingers.push(Finger { slot, start: at, at, t_us });
        self.most = self.most.max(self.fingers.len());
        if self.mode == Mode::Point {
            self.mode = Mode::Undecided;
        }
        Vec::new()
    }

    pub fn motion(&mut self, slot: u32, at: (f64, f64), t_us: u64, config: &Config) -> Vec<PadAction> {
        let before = mean(&self.fingers);
        let Some(finger) = self.fingers.iter_mut().find(|f| f.slot == slot) else { return Vec::new() };
        let (dx, dy) = (at.0 - finger.at.0, at.1 - finger.at.1);
        let dt = t_us.saturating_sub(finger.t_us).max(1) as f64 / 1e6;
        finger.at = at;
        finger.t_us = t_us;
        if (at.0 - finger.start.0).hypot(at.1 - finger.start.1) > TAP_MM {
            self.moved = true;
        }
        let n = self.fingers.len();
        let after = mean(&self.fingers);
        let (mx, my) = ((after.0 - before.0), (after.1 - before.1));
        let travelled = self.fingers.iter().map(|f| (f.at.0 - f.start.0).hypot(f.at.1 - f.start.1)).fold(0.0, f64::max);
        let mut out = Vec::new();
        match (n, self.mode) {
            (1, Mode::Undecided | Mode::Point) => {
                self.mode = Mode::Point;
                let speed = dx.hypot(dy) / dt;
                let gain = config.gain * (1.0 + (speed / 150.0).min(1.5));
                out.push(PadAction::Move(dx * gain, dy * gain));
            }
            (2, Mode::Undecided) if travelled > START_MM => self.mode = Mode::Scroll,
            (3.., Mode::Undecided) if travelled > START_MM => {
                self.mode = Mode::Swipe;
                out.push(PadAction::Gesture(PadGesture::SwipeBegin { fingers: n as u32 }));
            }
            _ => {}
        }
        match self.mode {
            Mode::Scroll => {
                // As libinput: the page goes the fingers' way only when natural.
                let sign = if config.natural { -1.0 } else { 1.0 };
                out.push(PadAction::Scroll(sign * mx * config.scroll, sign * my * config.scroll));
            }
            Mode::Swipe => out.push(PadAction::Gesture(PadGesture::SwipeUpdate { dx: mx * UNITS_PER_MM, dy: my * UNITS_PER_MM })),
            _ => {}
        }
        out
    }

    pub fn up(&mut self, slot: u32, t_us: u64, config: &Config) -> Vec<PadAction> {
        let Some(i) = self.fingers.iter().position(|f| f.slot == slot) else { return Vec::new() };
        self.fingers.remove(i);
        let mut out = Vec::new();
        match self.mode {
            Mode::Scroll if self.fingers.len() < 2 => {
                out.push(PadAction::ScrollStop);
                self.mode = Mode::Undecided;
            }
            Mode::Swipe if self.fingers.is_empty() => out.push(PadAction::Gesture(PadGesture::SwipeEnd { cancelled: false })),
            _ => {}
        }
        if !self.fingers.is_empty() {
            return out;
        }
        let tapped = config.tap && !self.moved && t_us.saturating_sub(self.since) < TAP_US && self.mode != Mode::Swipe;
        match self.drag {
            Drag::Dragging => {
                out.push(PadAction::Button(BTN_LEFT, false));
                self.drag = Drag::Idle;
                // Tapped twice: the second tap is a click of its own.
                if tapped && self.most == 1 {
                    out.extend([PadAction::Button(BTN_LEFT, true), PadAction::Button(BTN_LEFT, false)]);
                }
            }
            _ if tapped => {
                let button = match self.most {
                    1 => BTN_LEFT,
                    2 => BTN_RIGHT,
                    3 => BTN_MIDDLE,
                    _ => return out,
                };
                out.push(PadAction::Button(button, true));
                if button == BTN_LEFT && config.tap_drag {
                    self.drag = Drag::Waiting { until: t_us + DRAG_US };
                } else {
                    out.push(PadAction::Button(button, false));
                }
            }
            _ => {}
        }
        self.mode = Mode::Undecided;
        out
    }

    /// A tap's button goes up once no finger came to drag.
    pub fn tick(&mut self, t_us: u64) -> Vec<PadAction> {
        match self.drag {
            Drag::Waiting { until } if t_us >= until && self.fingers.is_empty() => {
                self.drag = Drag::Idle;
                vec![PadAction::Button(BTN_LEFT, false)]
            }
            _ => Vec::new(),
        }
    }

    /// Whatever is held lets go.
    pub fn cancel(&mut self) -> Vec<PadAction> {
        let mut out = Vec::new();
        match self.mode {
            Mode::Scroll => out.push(PadAction::ScrollStop),
            Mode::Swipe => out.push(PadAction::Gesture(PadGesture::SwipeEnd { cancelled: true })),
            _ => {}
        }
        if self.drag != Drag::Idle {
            out.push(PadAction::Button(BTN_LEFT, false));
        }
        *self = Self::default();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Config = Config { gain: 10.0, scroll: 10.0, natural: false, tap: true, tap_drag: true };

    fn buttons(actions: &[PadAction]) -> Vec<(u32, bool)> {
        actions.iter().filter_map(|a| if let PadAction::Button(b, p) = a { Some((*b, *p)) } else { None }).collect()
    }

    #[test]
    fn one_finger_moves_the_pointer_faster_when_quick() {
        let mut t = Trackpad::default();
        t.down(0, (10.0, 10.0), 0);
        let slow = t.motion(0, (11.0, 10.0), 100_000, &C);
        let quick = t.motion(0, (12.0, 10.0), 101_000, &C);
        let (PadAction::Move(slow, _), PadAction::Move(quick, _)) = (&slow[0], &quick[0]) else { panic!("{slow:?} {quick:?}") };
        assert!((slow - 10.0).abs() < 1.0 && *quick > 2.0 * slow, "{slow} {quick}");
        assert!(buttons(&t.up(0, 300_000, &C)).is_empty(), "a move is no tap");
    }

    #[test]
    fn taps_click_by_how_many_fingers() {
        let mut t = Trackpad::default();
        t.down(0, (10.0, 10.0), 0);
        t.down(1, (20.0, 10.0), 10_000);
        t.up(0, 80_000, &C);
        assert_eq!(buttons(&t.up(1, 90_000, &C)), [(BTN_RIGHT, true), (BTN_RIGHT, false)]);
        t.down(0, (10.0, 10.0), 1_000_000);
        assert_eq!(buttons(&t.up(0, 1_100_000, &C)), [(BTN_LEFT, true)], "held a moment for a drag");
        assert_eq!(t.deadline(), Some(1_100_000 + DRAG_US));
        assert_eq!(buttons(&t.tick(1_100_000 + DRAG_US)), [(BTN_LEFT, false)]);
        t.down(0, (10.0, 10.0), 2_000_000);
        assert!(buttons(&t.up(0, 2_000_000 + TAP_US + 1, &C)).is_empty(), "too long for a tap");
    }

    #[test]
    fn tap_then_hold_drags_and_two_taps_click_twice() {
        let mut t = Trackpad::default();
        t.down(0, (10.0, 10.0), 0);
        t.up(0, 50_000, &C);
        t.down(0, (10.0, 10.0), 120_000);
        assert!(buttons(&t.tick(400_000)).is_empty(), "the button stays down while dragging");
        assert!(matches!(t.motion(0, (20.0, 10.0), 500_000, &C)[0], PadAction::Move(..)));
        assert_eq!(buttons(&t.up(0, 600_000, &C)), [(BTN_LEFT, false)]);
        t.down(0, (10.0, 10.0), 1_000_000);
        t.up(0, 1_050_000, &C);
        t.down(0, (10.0, 10.0), 1_100_000);
        assert_eq!(buttons(&t.up(0, 1_150_000, &C)), [(BTN_LEFT, false), (BTN_LEFT, true), (BTN_LEFT, false)]);
    }

    #[test]
    fn two_fingers_scroll_and_three_swipe() {
        let mut t = Trackpad::default();
        t.down(0, (10.0, 10.0), 0);
        t.down(1, (20.0, 10.0), 0);
        assert!(t.motion(0, (10.0, 11.0), 10_000, &C).is_empty(), "not yet");
        t.motion(1, (20.0, 11.0), 20_000, &C);
        let out = t.motion(0, (10.0, 13.0), 30_000, &C);
        assert_eq!(out, [PadAction::Scroll(0.0, 10.0)], "fingers down scroll down, as libinput's unless natural");
        t.up(0, 40_000, &C);
        assert!(buttons(&t.up(1, 50_000, &C)).is_empty());

        let mut t = Trackpad::default();
        for slot in 0..3 {
            t.down(slot, (10.0 * slot as f64, 10.0), 0);
        }
        let begin = (0..3).flat_map(|slot| t.motion(slot, (10.0 * slot as f64 + 3.0, 10.0), 10_000, &C)).collect::<Vec<_>>();
        assert_eq!(begin.first(), Some(&PadAction::Gesture(PadGesture::SwipeBegin { fingers: 3 })));
        let end: Vec<_> = (0..3).flat_map(|slot| t.up(slot, 100_000, &C)).collect();
        assert_eq!(end, [PadAction::Gesture(PadGesture::SwipeEnd { cancelled: false })], "a swipe is no tap");
    }

    #[test]
    fn a_cancel_lets_go_of_the_button() {
        let mut t = Trackpad::default();
        t.down(0, (10.0, 10.0), 0);
        t.up(0, 50_000, &C);
        t.down(0, (10.0, 10.0), 100_000);
        assert_eq!(buttons(&t.cancel()), [(BTN_LEFT, false)]);
        assert!(t.fingers.is_empty());
    }
}
