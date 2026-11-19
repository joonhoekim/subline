mod common;

use common::{
    Compositor,
    pen::{PenSpec, Told},
    wait_for,
};
use subline_ipc::{PenKind, PerfCommand, PerfStatus, Request, Response};

fn perf(compositor: &Compositor, command: PerfCommand) -> PerfStatus {
    match compositor.send(Request::Perf(command)) {
        Response::Perf(status) => status,
        other => panic!("unexpected {other:?}"),
    }
}

/// A short stroke across the middle of the display: in, down, `n` motions, up, out.
fn stroke(compositor: &Compositor, n: usize) {
    compositor.pen(PenKind::In, (0.3, 0.5), 0.0);
    compositor.pen(PenKind::Down, (0.3, 0.5), 0.4);
    for i in 1..=n {
        compositor.pen(PenKind::Motion, (0.3 + 0.3 * i as f64 / n as f64, 0.5), 0.5);
    }
    compositor.pen(PenKind::Up, (0.6, 0.5), 0.0);
    compositor.pen(PenKind::Out, (0.6, 0.5), 0.0);
}

#[test]
fn a_pen_inks_in_a_window_that_takes_it_and_is_followed_to_the_screen() {
    for framed in [false, true] {
        let compositor = Compositor::start("1520x952");
        let window = compositor.open_pen("pen.ink", PenSpec { framed, ..Default::default() });
        compositor.wait_still();
        perf(&compositor, PerfCommand::On);
        stroke(&compositor, 20);
        let told = wait_for("the stroke told", || Some(window.told()).filter(|t| t.contains(&Told::Out(0))));
        assert_eq!(told[..2], [Told::TabletAdded("subline pen".into()), Told::ToolAdded { tool: 0, eraser: false }], "{told:?}");
        let kinds: Vec<&Told> = told.iter().filter(|t| matches!(t, Told::In(_) | Told::Down(_) | Told::Up(_) | Told::Out(_))).collect();
        assert_eq!(kinds, [&Told::In(0), &Told::Down(0), &Told::Up(0), &Told::Out(0)]);
        assert!(told.contains(&Told::Pressure(0, (0.5 * 65535.0) as u32)), "{told:?}");
        let moved: Vec<f64> = told.iter().filter_map(|t| if let Told::Motion(_, x, _) = t { Some(*x) } else { None }).collect();
        assert!(moved.len() >= 20 && moved.windows(2).all(|w| w[0] <= w[1]), "{moved:?}");

        let samples = wait_for("every sample shown", || Some(window.samples()).filter(|s| s.iter().all(|s| s.shown.is_some())));
        assert!(samples.len() >= 20);
        assert!(samples.iter().all(|s| s.shown.unwrap() >= s.heard), "a dot is shown after its sample was heard");

        let status = wait_for("the samples followed", || perf(&compositor, PerfCommand::Status).input.filter(|i| i.samples > 0));
        assert!(status.total.p50_us >= status.shown.p50_us && status.total.max_us >= status.read.max_us, "{status:?}");
        assert!(status.total.max_us < 1_000_000, "{status:?}");
    }
}
