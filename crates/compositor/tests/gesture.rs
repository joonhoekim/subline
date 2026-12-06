mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::Request;

/// a in the middle cell, b alone in the one right of it, at hand.
fn two_cells(compositor: &Compositor) -> (TestWindow, TestWindow) {
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xffcc3333);
    wait_for("window a", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    compositor.send(Request::cell(1, 0));
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff3333cc);
    wait_for("window b", || {
        (compositor.focused_app()? == "test.b").then_some(())
    });
    for w in [&a, &b] {
        wait_for("first buffer", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
    }
    compositor.wait_still();
    (a, b)
}

#[test]
fn peeks_spring_back_without_moving() {
    let compositor = Compositor::new("1520x952").rotation(90).start();
    let _windows = two_cells(&compositor);
    compositor.action(subline_ipc::Action::FocusLeft);
    compositor.wait_still();

    for trace in ["peek-left-reverse.jsonl", "peek-left-reverse-2.jsonl"] {
        compositor.replay(trace);
        assert_eq!(
            compositor.focused_app().as_deref(),
            Some("test.a"),
            "{trace}"
        );
        assert!(
            compositor.state().animating,
            "{trace}: springs back from where the fingers let go"
        );
        compositor.wait_still();
    }
}

#[test]
fn the_app_under_a_swipe_gets_cancel_and_nothing_after() {
    let compositor = Compositor::new("1520x952").rotation(90).start();
    let (_a, b) = two_cells(&compositor);

    compositor.replay("three-finger-left.jsonl");
    let log = &b.touch;
    wait_for("cancel", || {
        (log.cancels.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(log.downs.load(Ordering::Relaxed), 3);
    assert_eq!(
        log.ups.load(Ordering::Relaxed),
        0,
        "lifts after the takeover belong to the shell"
    );
    let motions = log.motions.load(Ordering::Relaxed);
    assert!(
        motions <= 1,
        "the app saw {motions} motions; at most the zero-length one that carries the cancel"
    );

    compositor.send(Request::cell(1, 0));
    compositor.wait_still();
    compositor.replay("tap-top-left.jsonl");
    wait_for("tap", || {
        (log.ups.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert_eq!(log.cancels.load(Ordering::Relaxed), 1);
    assert!(log.motions.load(Ordering::Relaxed) >= motions);
}

#[test]
fn a_flick_inside_the_decision_window_reaches_the_app_sample_by_sample() {
    let compositor = Compositor::new("1520x952").start();
    let w = TestWindow::open(&compositor.wayland, "test.flick", 0xff3333cc);
    wait_for("the window", || {
        (compositor.focused_app()? == "test.flick").then_some(())
    });
    wait_for("first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    compositor.wait_still();
    let mut events = vec![(1_000_000, 0, "down", (0.5, 0.6))];
    events.extend((1..=6).map(|i| {
        (
            1_000_000 + i * 8_000,
            0,
            "motion",
            (0.5, 0.6 - i as f64 * 0.01),
        )
    }));
    events.push((1_056_000, 0, "up", (0.0, 0.0)));
    compositor.replay_events(&events);
    wait_for("the lift", || {
        (w.touch.ups.load(Ordering::Relaxed) == 1).then_some(())
    });
    let times = w.touch.motion_times.lock().unwrap().clone();
    assert_eq!(
        times,
        [1008, 1016, 1024, 1032, 1040, 1048],
        "each held sample at its own time, not one jump at the lift"
    );
}
