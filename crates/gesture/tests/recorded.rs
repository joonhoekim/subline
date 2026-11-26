use std::path::Path;

use subline_gesture::{Axis, Config, Output, Recognizer, TouchEvent, Trace, projected};

/// The traces were recorded landscape with the bottom port up: screen (x, y) = (1 - native y, native x).
fn to_screen(e: TouchEvent) -> TouchEvent {
    match e {
        TouchEvent::Down { slot, x, y } => TouchEvent::Down {
            slot,
            x: 1.0 - y,
            y: x,
        },
        TouchEvent::Motion { slot, x, y } => TouchEvent::Motion {
            slot,
            x: 1.0 - y,
            y: x,
        },
        other => other,
    }
}

fn swipe(name: &str) -> (Axis, f64, f64, bool) {
    let trace = Trace::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../traces")
            .join(name),
    )
    .unwrap();
    let config = Config::default();
    let mut r = Recognizer::new(config.clone());
    let (mut axis, mut end, mut cancelled) = (None, None, false);
    for timed in trace.events {
        for out in r.handle(timed.t_us, to_screen(timed.event)) {
            match out {
                Output::CancelApp => cancelled = true,
                Output::SwipeBegin { axis: a, .. } => axis = Some(a),
                Output::SwipeEnd { delta, velocity } => end = Some((delta, velocity)),
                _ => {}
            }
        }
    }
    let (delta, velocity) = end.expect("swipe ended");
    (
        axis.expect("swipe began"),
        delta,
        projected(delta, velocity, config.projection_decel_s),
        cancelled,
    )
}

/// What a release on the recording tablet must carry a swipe along `axis` to commit.
fn commit(axis: Axis) -> f64 {
    let config = Config::default();
    config.commit_of(if axis == Axis::Horizontal {
        config.screen_mm.0
    } else {
        config.screen_mm.1
    })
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
        assert!(
            projection * sign > commit(axis),
            "{name}: projection {projection} must commit"
        );
    }
}

#[test]
fn recorded_taps_stay_with_the_app() {
    for name in ["tap-top-left.jsonl", "tap-bottom-right.jsonl"] {
        let trace = Trace::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../traces")
                .join(name),
        )
        .unwrap();
        let mut r = Recognizer::new(Config::default());
        for timed in trace.events {
            for out in r.handle(timed.t_us, to_screen(timed.event)) {
                assert!(
                    matches!(out, Output::Forward(_) | Output::Late { .. }),
                    "{name}: {out:?}"
                );
            }
        }
    }
}

#[test]
fn recorded_peeks_spring_back() {
    for name in ["peek-left-reverse.jsonl", "peek-left-reverse-2.jsonl"] {
        let (axis, _, projection, cancelled) = swipe(name);
        assert!(cancelled, "{name}");
        assert_eq!(axis, Axis::Horizontal, "{name}");
        assert!(
            projection.abs() < commit(axis),
            "{name}: projection {projection} under {}",
            commit(axis)
        );
    }
}

/// Held this far (34-49 mm) when the commit was half the screen; past 20 mm they move on now.
#[test]
fn recorded_long_peeks_move_on() {
    for (name, want_axis) in [
        ("peek-left-hold.jsonl", Axis::Horizontal),
        ("peek-left-hold-2.jsonl", Axis::Horizontal),
        ("peek-up-hold.jsonl", Axis::Vertical),
    ] {
        let (axis, _, projection, _) = swipe(name);
        assert_eq!(axis, want_axis, "{name}");
        assert!(
            projection.abs() > commit(axis),
            "{name}: projection {projection} past {}",
            commit(axis)
        );
    }
}

#[test]
fn recorded_releases_and_flicks_commit_through_velocity() {
    for (name, sign) in [
        ("three-finger-right-release.jsonl", 1.0),
        ("three-finger-flick-left.jsonl", -1.0),
    ] {
        let (axis, _, projection, _) = swipe(name);
        assert_eq!(axis, Axis::Horizontal, "{name}");
        assert!(
            projection * sign > commit(axis),
            "{name}: projection {projection}"
        );
    }
    let (_, delta, projection, _) = swipe("three-finger-flick-left.jsonl");
    assert!(
        projection.abs() > 4.0 * delta.abs(),
        "the flick goes on by its speed: {delta} carried to {projection}"
    );
}

#[test]
fn recorded_three_finger_swipes_are_never_pinches() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../traces");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !(name.starts_with("three-finger") || name.starts_with("peek")) {
            continue;
        }
        let trace = Trace::read(&path).unwrap();
        let mut r = Recognizer::new(Config::default());
        let outs: Vec<_> = trace
            .events
            .into_iter()
            .flat_map(|t| r.handle(t.t_us, to_screen(t.event)))
            .collect();
        assert!(
            outs.iter().any(|o| matches!(o, Output::SwipeBegin { .. })),
            "{name}"
        );
        assert!(
            !outs.iter().any(|o| matches!(o, Output::PinchBegin { .. })),
            "{name}"
        );
    }
}
