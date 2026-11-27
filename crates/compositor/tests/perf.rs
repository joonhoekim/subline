mod common;

use std::time::Duration;

use common::{Compositor, wait_for};
use subline_ipc::{Action, PerfCommand, Request, Response, View};

#[test]
fn records_frames_while_on() {
    let compositor = Compositor::start("1520x952");
    let off = compositor.perf(PerfCommand::Status);
    assert!(!off.on);
    assert_eq!(off.frames, 0);

    compositor.perf(PerfCommand::On);
    compositor.action(Action::Overview);
    compositor.wait_still();
    compositor.action(Action::Overview);
    compositor.wait_still();
    let status = wait_for("frames", || {
        Some(compositor.perf(PerfCommand::Status)).filter(|s| s.frames >= 10)
    });
    assert!(status.on);
    assert_eq!(status.kept as u64, status.frames);
    assert_eq!(status.refresh_us, 16_666);
    assert!(status.build.max_us > 0 && status.build.p50_us <= status.build.max_us);
    assert!(status.render.is_some());
    for part in [
        "top_bar",
        "dock",
        "home",
        "overview",
        "windows",
        "highlight",
    ] {
        assert!(
            status.parts.iter().any(|p| p.name == part),
            "{part} in {:?}",
            status.parts
        );
    }
    assert!(status.gaps.iter().sum::<u64>() > 0, "{:?}", status.gaps);
    assert_eq!(status.bakes.len(), 4);
    assert_eq!(
        status
            .rasters
            .iter()
            .map(|r| r.kind.as_str())
            .collect::<Vec<_>>(),
        ["labels", "shapes", "glyphs", "figures", "measures"]
    );

    let path = compositor.dir().join("perf.jsonl");
    let dumped = compositor.perf(PerfCommand::Dump { path: path.clone() });
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), dumped.kept);
    assert!(lines.iter().all(|l| l["build_us"].is_u64()
        && l["parts"]["top_bar"].is_u64()
        && l["queued"].is_boolean()
        && l["rasters"]["labels"].is_u64()));
    assert!(lines.iter().any(|l| l["render_us"].is_u64()));

    let stopped = compositor.perf(PerfCommand::Off);
    assert!(!stopped.on);
    compositor.action(Action::Overview);
    compositor.wait_still();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(compositor.perf(PerfCommand::Status).frames, stopped.frames);

    assert_eq!(compositor.perf(PerfCommand::Reset).frames, 0);
}

#[test]
fn overlay_draws_a_graph_in_the_corner() {
    let compositor = Compositor::start("1520x952");
    compositor.wait_still();
    let at = (1520 - 12 - 120, 32 + 12 + 8);
    let before = compositor.shown().pixel(at);

    let status = compositor.perf(PerfCommand::Overlay(true));
    assert!(status.overlay && status.on);
    compositor.action(Action::Overview);
    compositor.wait_still();
    let with = compositor.shown().pixel(at);
    assert!(
        with.iter().zip(before).all(|(w, b)| *w <= b) && with != before,
        "{before:?} → {with:?}"
    );

    compositor.perf(PerfCommand::Overlay(false));
    compositor.action(Action::Overview);
    compositor.wait_still();
    assert_eq!(compositor.shown().pixel(at), before);
}

/// The overlay is on the screen, so in a picture as shown; a clean one (`screenshot`, `shot`, a
/// client's copy) leaves it out.
#[test]
fn the_overlay_is_only_in_a_picture_as_shown() {
    let compositor = Compositor::start("1520x952");
    compositor.wait_still();
    let at = (1520 - 12 - 120, 32 + 12 + 8);
    compositor.perf(PerfCommand::Overlay(true));
    compositor.action(Action::Overview);
    compositor.wait_still();
    let clean = compositor.screenshot().pixel(at);
    assert_ne!(compositor.shown().pixel(at), clean, "on the screen");
    let shot = compositor
        .shot(subline_ipc::ShotTarget::Display(None))
        .unwrap();
    assert_eq!(shot.pixel(at), clean, "shot");
    let mut capturer = common::capture::Capturer::connect(&compositor.wayland);
    let copy = capturer
        .screencopy("headless", None, false, Duration::from_secs(5))
        .expect("a copy");
    assert_eq!(copy.pixel(at), clean, "screencopy");
}

#[test]
fn overview_empty_cells_are_rasterized_once() {
    let compositor = Compositor::new("1520x952")
        .config(common::TWO_STAGES)
        .start();
    compositor.wait_still();
    compositor.perf(PerfCommand::On);
    let step = |overview: bool, whole: bool| {
        compositor.action(Action::Overview);
        compositor.wait_still();
        let state = compositor.state();
        assert_eq!(
            (state.view == View::Overview, state.whole),
            (overview, whole),
            "{:?}",
            state.view
        );
        state.shape_bakes
    };
    let first = step(true, false);
    assert!(first > 0, "the empty cells are big shapes");
    let whole = step(true, true);
    assert!(whole > first, "the whole grid's cells are smaller");
    step(false, false);
    let frames = compositor.perf(PerfCommand::Status).frames;
    assert_eq!(
        step(true, false),
        whole,
        "the second entry draws the cells from the cache"
    );
    assert_eq!(step(true, true), whole);
    assert!(compositor.perf(PerfCommand::Status).frames > frames);
}

#[test]
fn a_frame_that_rasterizes_is_counted() {
    let compositor = Compositor::new("1520x952")
        .config(common::TWO_STAGES)
        .start();
    compositor.wait_still();
    compositor.perf(PerfCommand::On);
    let bakes = compositor.state().shape_bakes;
    compositor.action(Action::Overview);
    compositor.wait_still();
    let big = compositor.state().shape_bakes - bakes;
    assert!(big > 0, "the empty cells are big shapes");
    let status = compositor.perf(PerfCommand::Status);
    let shapes = status.rasters.iter().find(|r| r.kind == "shapes").unwrap();
    assert!(
        shapes.total >= big && shapes.frames > 0 && shapes.max > 0,
        "{shapes:?}, {big} big"
    );
    assert!(
        shapes.frames < status.kept as u64,
        "only the frames that drew a shape first: {shapes:?} of {}",
        status.kept
    );

    let path = compositor.dir().join("perf.jsonl");
    compositor.perf(PerfCommand::Dump { path: path.clone() });
    let made: u64 = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|l| {
            serde_json::from_str::<serde_json::Value>(l).unwrap()["rasters"]["shapes"]
                .as_u64()
                .unwrap()
        })
        .sum();
    assert_eq!(made, shapes.total);
}

fn mem(compositor: &Compositor) -> subline_ipc::MemStatus {
    match compositor.send(Request::Mem) {
        Response::Mem(status) => status,
        other => panic!("unexpected {other:?}"),
    }
}

fn pictures(status: &subline_ipc::MemStatus, kind: &str) -> (u64, u64) {
    status
        .pictures
        .iter()
        .filter(|r| r.name == kind)
        .fold((0, 0), |(n, b), r| (n + r.count, b + r.bytes))
}

#[test]
fn mem_tells_the_process_and_the_shells_pictures() {
    let compositor = Compositor::start("1520x952");
    compositor.wait_still();
    let first = mem(&compositor);
    let p = &first.process;
    assert!(
        p.rss_kb > 0 && p.anon_kb > 0 && p.heap_kb > 0 && p.peak_kb >= p.rss_kb,
        "{p:?}"
    );
    assert!(
        first
            .caches
            .iter()
            .any(|c| c.name == "labels" && c.count > 0 && c.bytes > 0),
        "{:?}",
        first.caches
    );
    let (homes, bytes) = pictures(&first, "home");

    // The overview bakes home's bands besides the whole of it.
    compositor.action(Action::Overview);
    compositor.wait_still();
    let overview = wait_for("home's bands baked", || {
        Some(mem(&compositor)).filter(|s| pictures(s, "home").0 > homes)
    });
    assert!(pictures(&overview, "home").1 > bytes);
}
