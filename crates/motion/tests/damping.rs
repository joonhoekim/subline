//! The damping ratio is the process's, so this has a binary of its own.

use std::time::{Duration, Instant};

use subline_motion::{Camera, Reveal, SETTLED, Slide, damping, set_damping, set_pace};

/// The furthest past 1 a slide let go from 0 goes, and how long it takes to settle.
fn let_go() -> (f64, Duration) {
    let start = Instant::now();
    let mut slide = Slide::at(0.0);
    slide.go(1.0, 0.0, start, 20.0);
    let (mut t, mut furthest) = (Duration::ZERO, 0.0_f64);
    while !slide.settled(start + t, SETTLED) {
        furthest = furthest.max(slide.value(start + t) - 1.0);
        t += Duration::from_millis(1);
    }
    (furthest, t)
}

#[test]
fn what_is_let_go_of_swings_by_the_damping_unless_motion_is_reduced() {
    assert_eq!(damping(), 1.0);
    let (critical, critical_t) = let_go();
    assert!(critical <= 0.0, "no swing at 1: {critical}");

    set_damping(0.6);
    assert_eq!(damping(), 0.6);
    let (swing, _) = let_go();
    assert!(swing > 0.05, "swings past: {swing}");

    let now = Instant::now();
    let mut aimed = Slide::at(0.0);
    aimed.aim(1.0, now, 20.0);
    let mut t = Duration::ZERO;
    while t < Duration::from_secs(1) {
        assert!(
            aimed.value(now + t) <= 1.0 + 1e-9,
            "aimed, it stays critical"
        );
        t += Duration::from_millis(1);
    }

    let mut camera = Camera::new(1.0);
    camera.drag(0.5, 1.0);
    camera.release(0.0, now, 20.0);
    camera.aim((1.0, 1.0), now, 20.0);
    let mut t = Duration::ZERO;
    while t < Duration::from_secs(1) {
        assert!(
            camera.view_zoom(now + t) <= 1.0 + 1e-9,
            "the camera stays critical"
        );
        t += Duration::from_millis(1);
    }

    let mut reveal = Reveal::at(0.0);
    reveal.hold(0.5);
    reveal.release(3.0, now, 0.4, 1.0 / 3.0, 20.0);
    let mut furthest = 0.0_f64;
    let mut t = Duration::ZERO;
    while t < Duration::from_secs(1) {
        furthest = furthest.max(reveal.value(now + t));
        t += Duration::from_millis(1);
    }
    assert!(
        furthest > 1.05,
        "a panel let go swings past open: {furthest}"
    );

    set_pace(3.0);
    assert_eq!(damping(), 1.0, "reduced motion forces critical");
    let (reduced, reduced_t) = let_go();
    assert!(reduced <= 0.0);
    assert!(reduced_t < critical_t, "and the pace still ends it sooner");
    set_pace(1.0);

    set_damping(1.0);
    assert_eq!(let_go(), (critical, critical_t), "back at 1, as it was");
}
