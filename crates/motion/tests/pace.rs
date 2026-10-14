//! Reduced motion: the pace is the process's, so this has a binary of its own.

use std::time::{Duration, Instant};

use subline_motion::{SETTLED, Slide, pace, set_pace};

/// How long a slide from 0 to 1 takes to settle.
fn settles_in(omega: f64) -> Duration {
    let start = Instant::now();
    let mut slide = Slide::at(0.0);
    slide.go(1.0, 0.0, start, omega);
    let mut t = Duration::ZERO;
    while !slide.settled(start + t, SETTLED) {
        t += Duration::from_millis(1);
    }
    t
}

#[test]
fn a_faster_pace_ends_springs_sooner_and_leaves_held_values_alone() {
    assert_eq!(pace(), 1.0);
    let normal = settles_in(20.0);
    set_pace(3.0);
    let reduced = settles_in(20.0);
    let ratio = normal.as_secs_f64() / reduced.as_secs_f64();
    assert!((ratio - 3.0).abs() < 0.1, "{normal:?} against {reduced:?}");
    let mut held = Slide::at(0.0);
    held.hold(0.4);
    assert_eq!(held.value(Instant::now()), 0.4, "what a finger holds is where it is");
    set_pace(1.0);
    assert_eq!(settles_in(20.0), normal);
}
