use std::path::Path;

use subline_gesture::{Axis, Config, Output, Recognizer, TouchEvent, Trace, projected};

/// The traces were recorded landscape with the bottom port up: screen (x, y) = (1 - native y, native x).
fn to_screen(e: TouchEvent) -> TouchEvent {
    match e {
        TouchEvent::Down { slot, x, y } => TouchEvent::Down { slot, x: 1.0 - y, y: x },
        TouchEvent::Motion { slot, x, y } => TouchEvent::Motion { slot, x: 1.0 - y, y: x },
        other => other,
    }
}

fn swipe(name: &str) -> (Axis, f64, f64, bool) {
    let trace = Trace::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../traces").join(name)).unwrap();
    let config = Config::default();
    let mut r = Recognizer::new(config.clone());
    let (mut axis, mut end, mut cancelled) = (None, None, false);
    for timed in trace.events {
        for out in r.handle(timed.t_us, to_screen(timed.event)) {
            match out {
                Output::CancelApp => cancelled = true,
                Output::SwipeBegin { axis: a } => axis = Some(a),
                Output::SwipeEnd { delta, velocity } => end = Some((delta, velocity)),
                _ => {}
            }
        }
    }
    let (delta, velocity) = end.expect("swipe ended");
    (axis.expect("swipe began"), delta, projected(delta, velocity, config.projection_decel_s), cancelled)
}

#[test]
fn recorded_swipes_are_recognized_and_commit() {
    for (name, want_axis, sign) in [
        ("three-finger-left.jsonl", Axis::Horizontal, -1.0),
        ("three-finger-right.jsonl", Axis::Horizontal, 1.0),
        ("three-finger-up.jsonl", Axis::Vertical, -1.0),
        ("three-finger-down.jsonl", Axis::Vertical, 1.0),
    ] {
        let (axis, delta, projection, cancelled) = swipe(name);
        assert!(cancelled, "{name}: the app must get wl_touch.cancel");
        assert_eq!(axis, want_axis, "{name}");
        assert!(delta * sign > 0.2, "{name}: delta {delta}");
        assert!(projection * sign > Config::default().commit_fraction, "{name}: projection {projection} must commit");
    }
}

#[test]
fn recorded_taps_stay_with_the_app() {
    for name in ["tap-top-left.jsonl", "tap-bottom-right.jsonl"] {
        let trace = Trace::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../traces").join(name)).unwrap();
        let mut r = Recognizer::new(Config::default());
        for timed in trace.events {
            for out in r.handle(timed.t_us, to_screen(timed.event)) {
                assert!(matches!(out, Output::Forward(_)), "{name}: {out:?}");
            }
        }
    }
}

#[test]
fn recorded_peeks_spring_back() {
    for name in ["peek-left-hold.jsonl", "peek-left-reverse.jsonl"] {
        let (axis, _, projection, cancelled) = swipe(name);
        assert!(cancelled, "{name}");
        assert_eq!(axis, Axis::Horizontal, "{name}");
        assert!(projection.abs() < Config::default().commit_fraction, "{name}: projection {projection}");
    }
}
