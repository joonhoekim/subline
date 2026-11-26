//! What a shell surface keeps of a finger: where it landed and went, which way it moves, how
//! fast, and a long press.

use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use smithay::{
    reexports::calloop::{
        LoopHandle,
        timer::{TimeoutAction, Timer},
    },
    utils::{Logical, Point},
};
use subline_gesture::{Axis, VelocityTracker};

use crate::state::{State, Subline};

#[derive(Debug, Clone)]
pub struct TouchTrack {
    pub slot: u32,
    pub start: Point<f64, Logical>,
    pub last: Point<f64, Logical>,
    /// Which way it moves, once it has gone far enough to tell.
    pub axis: Option<Axis>,
    pub velocity: VelocityTracker,
}

impl TouchTrack {
    pub fn new(slot: u32, pos: Point<f64, Logical>, window_us: u64) -> Self {
        Self {
            slot,
            start: pos,
            last: pos,
            axis: None,
            velocity: VelocityTracker::new(window_us),
        }
    }

    /// From where it landed to where it is.
    pub fn moved(&self) -> Point<f64, Logical> {
        self.last - self.start
    }

    pub fn past(&self, threshold: f64) -> bool {
        let d = self.moved();
        d.x.hypot(d.y) > threshold
    }

    /// Past `threshold` the finger keeps to the way it went further, `ties` when it went as far
    /// both ways. The axis, on the move that picks it.
    pub fn lock_axis(&mut self, threshold: f64, ties: Axis) -> Option<Axis> {
        if self.axis.is_some() || !self.past(threshold) {
            return None;
        }
        let d = self.moved();
        let axis = if d.x.abs() > d.y.abs() {
            Axis::Horizontal
        } else if d.y.abs() > d.x.abs() {
            Axis::Vertical
        } else {
            ties
        };
        self.axis = Some(axis);
        self.axis
    }
}

/// A finger a screen took, and what it took it on.
#[derive(Debug, Clone)]
pub struct Claim<T> {
    pub track: TouchTrack,
    pub on: T,
}

/// How far `d` goes along `axis`.
pub fn along(axis: Axis, d: Point<f64, Logical>) -> f64 {
    match axis {
        Axis::Horizontal => d.x,
        Axis::Vertical => d.y,
    }
}

pub fn other(axis: Axis) -> Axis {
    match axis {
        Axis::Horizontal => Axis::Vertical,
        Axis::Vertical => Axis::Horizontal,
    }
}

/// Long presses armed whose time has not come yet; a test holds a finger until there are none.
pub static LONG_PRESSES_WAITING: AtomicU32 = AtomicU32::new(0);

/// A finger held still for `after` from `at`. Its timer fires once with the press and the token
/// it was armed with; whoever it reaches checks the press is still theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LongPress {
    pub at: Instant,
    pub after: Duration,
}

impl LongPress {
    pub fn arm<T: Clone + 'static>(
        handle: &LoopHandle<'static, State>,
        after: Duration,
        token: T,
        fire: fn(&mut Subline, Self, T),
    ) -> Self {
        let press = Self {
            at: Instant::now(),
            after,
        };
        LONG_PRESSES_WAITING.fetch_add(1, Ordering::Relaxed);
        let _ = handle.insert_source(Timer::from_duration(after), move |_, _, state| {
            LONG_PRESSES_WAITING.fetch_sub(1, Ordering::Relaxed);
            fire(state, press, token.clone());
            TimeoutAction::Drop
        });
        press
    }

    /// How much of the hold has passed, 0 to 1.
    pub fn fraction(&self, now: Instant) -> f64 {
        (now.saturating_duration_since(self.at).as_secs_f64() / self.after.as_secs_f64()).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_keeps_to_the_way_it_went_first() {
        let mut t = TouchTrack::new(0, (0.0, 0.0).into(), 50_000);
        t.last = (3.0, 1.0).into();
        assert_eq!(t.lock_axis(5.0, Axis::Horizontal), None, "not far enough");
        t.last = (4.0, 8.0).into();
        assert_eq!(t.lock_axis(5.0, Axis::Horizontal), Some(Axis::Vertical));
        t.last = (40.0, 8.0).into();
        assert_eq!(t.lock_axis(5.0, Axis::Horizontal), None, "already locked");
        assert_eq!(t.axis, Some(Axis::Vertical));
        let mut tie = TouchTrack::new(0, (0.0, 0.0).into(), 50_000);
        tie.last = (6.0, 6.0).into();
        assert_eq!(tie.lock_axis(5.0, Axis::Vertical), Some(Axis::Vertical));
    }

    #[test]
    fn a_long_press_fills_up() {
        let press = LongPress {
            at: Instant::now(),
            after: Duration::from_millis(500),
        };
        assert_eq!(press.fraction(press.at), 0.0);
        assert!((press.fraction(press.at + Duration::from_millis(250)) - 0.5).abs() < 1e-9);
        assert_eq!(press.fraction(press.at + Duration::from_secs(2)), 1.0);
    }
}
