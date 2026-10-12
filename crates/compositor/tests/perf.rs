mod common;

use std::time::Duration;

use common::{Compositor, wait_for};
use subline_ipc::{Action, PerfCommand, PerfStatus, Request, Response};

fn perf(compositor: &Compositor, command: PerfCommand) -> PerfStatus {
    match compositor.send(Request::Perf(command)) {
        Response::Perf(status) => status,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn records_frames_while_on() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    let off = perf(&compositor, PerfCommand::Status);
    assert!(!off.on);
    assert_eq!(off.frames, 0);

    perf(&compositor, PerfCommand::On);
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.action(Action::Overview);
    compositor.wait_still();
    let status = wait_for("frames", || Some(perf(&compositor, PerfCommand::Status)).filter(|s| s.frames >= 10));
    assert!(status.on);
    assert_eq!(status.kept as u64, status.frames);
    assert_eq!(status.refresh_us, 16_666);
    assert!(status.build.max_us > 0 && status.build.p50_us <= status.build.max_us);
    assert!(status.render.is_some());
    for part in ["strip", "dock", "home", "overview", "windows", "highlight"] {
        assert!(status.parts.iter().any(|p| p.name == part), "{part} in {:?}", status.parts);
    }
    assert!(status.gaps.iter().sum::<u64>() > 0, "{:?}", status.gaps);
    assert_eq!(status.bakes.len(), 3);

    let path = compositor.dir().join("perf.jsonl");
    let dumped = perf(&compositor, PerfCommand::Dump { path: path.clone() });
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), dumped.kept);
    assert!(lines.iter().all(|l| l["build_us"].is_u64() && l["parts"]["strip"].is_u64() && l["queued"].is_boolean()));
    assert!(lines.iter().any(|l| l["render_us"].is_u64()));

    let stopped = perf(&compositor, PerfCommand::Off);
    assert!(!stopped.on);
    compositor.action(Action::Overview);
    compositor.wait_still();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(perf(&compositor, PerfCommand::Status).frames, stopped.frames);

    assert_eq!(perf(&compositor, PerfCommand::Reset).frames, 0);
}

#[test]
fn overlay_draws_a_graph_in_the_corner() {
    let compositor = Compositor::start_rotated("1520x952", 0);
    compositor.wait_still();
    let at = (1520 - 12 - 120, 32 + 12 + 8);
    let before = compositor.screenshot().pixel(at);

    let status = perf(&compositor, PerfCommand::Overlay(true));
    assert!(status.overlay && status.on);
    compositor.action(Action::Overview);
    compositor.wait_still();
    let with = compositor.screenshot().pixel(at);
    assert!(with.iter().zip(before).all(|(w, b)| *w <= b) && with != before, "{before:?} → {with:?}");

    perf(&compositor, PerfCommand::Overlay(false));
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel(at), before);
}
