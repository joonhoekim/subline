//! Reduced motion: the pace is the process's, so this has a binary of its own.

use std::time::{Duration, Instant};

use subline_motion::{Ease, SETTLED, Slide, named_curve, pace, reduced, set_pace};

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
    assert!(!reduced());
    let ease = Ease {
        curve: named_curve("smooth", "").unwrap(),
        seconds: 0.3,
    };
    let (normal_mid, normal_speed) = ease.at(0.15);
    assert_eq!(ease.at(0.3), (1.0, 0.0));
    let normal = settles_in(20.0);
    set_pace(3.0);
    assert!(reduced());
    let quick = settles_in(20.0);
    let ratio = normal.as_secs_f64() / quick.as_secs_f64();
    assert!((ratio - 3.0).abs() < 0.1, "{normal:?} against {quick:?}");
    let (mid, speed) = ease.at(0.05);
    assert!(
        (mid - normal_mid).abs() < 1e-9 && (speed - 3.0 * normal_speed).abs() < 1e-6,
        "a curve a third as long"
    );
    assert_eq!(ease.at(0.1), (1.0, 0.0));
    let mut held = Slide::at(0.0);
    held.hold(0.4);
    assert_eq!(
        held.value(Instant::now()),
        0.4,
        "what a finger holds is where it is"
    );
    set_pace(1.0);
    assert!(!reduced());
    assert_eq!(settles_in(20.0), normal);
}
