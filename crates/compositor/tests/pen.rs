mod common;

use common::{
    Compositor, Shot,
    pen::{PenSpec, Told},
    wait_for,
};
use subline_ipc::{PenKind, PerfCommand, Request};

fn pen_with(compositor: &Compositor, kind: PenKind, at: (f64, f64), tilt: [f64; 2], eraser: bool) {
    compositor.pen_with(subline_ipc::PenInput {
        kind,
        at: [at.0, at.1],
        pressure: 0.0,
        tilt,
        eraser,
        time_us: None,
    });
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
        let window = compositor.open_pen(
            "pen.ink",
            PenSpec {
                framed,
                ..Default::default()
            },
        );
        compositor.wait_still();
        compositor.perf(PerfCommand::On);
        stroke(&compositor, 20);
        let told = wait_for("the stroke told", || {
            Some(window.told()).filter(|t| t.contains(&Told::Out(0)))
        });
        assert_eq!(
            told[..2],
            [
                Told::TabletAdded("subline pen".into()),
                Told::ToolAdded {
                    tool: 0,
                    eraser: false
                }
            ],
            "{told:?}"
        );
        let kinds: Vec<&Told> = told
            .iter()
            .filter(|t| matches!(t, Told::In(_) | Told::Down(_) | Told::Up(_) | Told::Out(_)))
            .collect();
        assert_eq!(
            kinds,
            [&Told::In(0), &Told::Down(0), &Told::Up(0), &Told::Out(0)]
        );
        assert!(
            told.contains(&Told::Pressure(0, (0.5 * 65535.0) as u32)),
            "{told:?}"
        );
        let moved: Vec<f64> = told
            .iter()
            .filter_map(|t| {
                if let Told::Motion(_, x, _) = t {
                    Some(*x)
                } else {
                    None
                }
            })
            .collect();
        assert!(
            moved.len() >= 20 && moved.windows(2).all(|w| w[0] <= w[1]),
            "{moved:?}"
        );

        let samples = wait_for("every sample shown", || {
            Some(window.samples()).filter(|s| s.iter().all(|s| s.shown.is_some()))
        });
        assert!(samples.len() >= 20);
        assert!(
            samples.iter().all(|s| s.shown.unwrap() >= s.heard),
            "a dot is shown after its sample was heard"
        );

        let status = wait_for("the samples followed", || {
            compositor
                .perf(PerfCommand::Status)
                .input
                .filter(|i| i.samples > 0)
        });
        assert!(
            status.total.p50_us >= status.shown.p50_us && status.total.max_us >= status.read.max_us,
            "{status:?}"
        );
        assert!(status.total.max_us < 1_000_000, "{status:?}");

        // Each commit that inked is followed to its vblank too, whatever made the window draw.
        let content = wait_for("the commits followed", || {
            compositor
                .perf(PerfCommand::Status)
                .content
                .filter(|c| c.shown > 0)
        });
        assert!(
            content.age.p50_us <= content.age.max_us && content.age.max_us < 1_000_000,
            "{content:?}"
        );
    }
}

/// How many pixels differ in the 48 px square about `at`.
fn changed_about(a: &Shot, b: &Shot, at: (usize, usize)) -> usize {
    let (x0, y0) = (at.0.saturating_sub(24), at.1.saturating_sub(24));
    (y0..(y0 + 48).min(a.height))
        .flat_map(|y| (x0..(x0 + 48).min(a.width)).map(move |x| (x, y)))
        .filter(|&p| a.pixel(p) != b.pixel(p))
        .count()
}

/// Over an app that takes it the pen changes nothing the shell draws, so no frame carries its
/// events out: they are flushed as they are read. The tool's cursor is hidden here: headless has
/// no cursor plane, so a shown one is drawn in the frame.
#[test]
fn a_hovering_pen_is_heard_at_once_and_draws_no_frame() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[pen]\nhide_cursor = true\n")
        .start();
    let window = compositor.open_pen("pen.hover", PenSpec::default());
    compositor.wait_still();
    compositor.pen(PenKind::In, (0.4, 0.5), 0.0);
    wait_for("in range", || {
        window.told().contains(&Told::In(0)).then_some(())
    });
    compositor.wait_still();
    // Turning perf on draws a frame, as any request that may change the screen does.
    compositor.perf(PerfCommand::On);
    let before = wait_for("that frame", || {
        Some(compositor.perf(PerfCommand::Status).frames).filter(|f| *f >= 1)
    });
    for i in 1..=30 {
        compositor.pen(PenKind::Motion, (0.4 + 0.005 * i as f64, 0.5), 0.0);
    }
    wait_for("every motion told", || {
        (window
            .told()
            .iter()
            .filter(|t| matches!(t, Told::Motion(..)))
            .count()
            >= 31)
            .then_some(())
    });
    assert_eq!(
        compositor.perf(PerfCommand::Status).frames,
        before,
        "nothing was drawn for them"
    );
}

/// Where the pen stands in for the pointer its cursor shows, and goes when the pen does.
#[test]
fn the_cursor_a_pen_showed_hides_when_it_leaves() {
    let compositor = Compositor::start("1520x952");
    let _window = compositor.open("plain.app", 0xff204060);
    compositor.wait_still();
    let none = compositor.screenshot();
    let at = (760, 476);
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    compositor.pen(PenKind::Motion, (0.5, 0.5), 0.0);
    assert!(
        changed_about(&none, &compositor.screenshot(), at) > 20,
        "the pointer follows the pen over an app without tablet-v2"
    );
    compositor.pen(PenKind::Out, (0.5, 0.5), 0.0);
    assert_eq!(
        changed_about(&none, &compositor.screenshot(), at),
        0,
        "out of range, no cursor stays"
    );

    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    compositor.pointer_by(1.0, 0.0);
    compositor.pen(PenKind::Out, (0.5, 0.5), 0.0);
    assert!(
        changed_about(&none, &compositor.screenshot(), at) > 20,
        "a mouse that moved since keeps its cursor"
    );
}

/// An input daemon that starts over takes its tablet away and makes a new one: the tool leaves
/// range and goes before the tablet does, and what comes back is told anew.
#[test]
fn a_tablet_that_goes_takes_its_tools_first_and_comes_back_new() {
    let compositor = Compositor::start("1520x952");
    let window = compositor.open_pen("pen.again", PenSpec::default());
    compositor.wait_still();
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    compositor.pen(PenKind::Down, (0.5, 0.5), 0.5);
    wait_for("down", || {
        window.told().contains(&Told::Down(0)).then_some(())
    });
    window.clear();
    compositor.send(Request::PenTablet(false));
    let told = wait_for("the tablet gone", || {
        Some(window.told()).filter(|t| t.contains(&Told::TabletRemoved("subline pen".into())))
    });
    let order: Vec<&Told> = told
        .iter()
        .filter(|t| !matches!(t, Told::Frame(_) | Told::Motion(..) | Told::Pressure(..)))
        .collect();
    assert_eq!(
        order,
        [
            &Told::Up(0),
            &Told::Out(0),
            &Told::ToolRemoved(0),
            &Told::TabletRemoved("subline pen".into())
        ],
        "{told:?}"
    );
    assert_eq!(
        told.iter()
            .rposition(|t| *t == Told::Frame(0))
            .map(|i| told[i + 1].clone()),
        Some(Told::ToolRemoved(0)),
        "the tool's last frame comes before it goes: {told:?}"
    );

    window.clear();
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    compositor.pen(PenKind::Down, (0.5, 0.5), 0.5);
    let told = wait_for("down again", || {
        Some(window.told()).filter(|t| t.iter().any(|t| matches!(t, Told::Down(_))))
    });
    let order: Vec<&Told> = told
        .iter()
        .filter(|t| {
            !matches!(
                t,
                Told::Frame(_) | Told::Motion(..) | Told::Pressure(..) | Told::Tilt(..)
            )
        })
        .collect();
    assert_eq!(
        order,
        [
            &Told::TabletAdded("subline pen".into()),
            &Told::ToolAdded {
                tool: 1,
                eraser: false
            },
            &Told::In(1),
            &Told::Down(1)
        ],
        "{told:?}"
    );

    // Out of range when it goes: nothing but the removals.
    compositor.pen(PenKind::Up, (0.5, 0.5), 0.0);
    compositor.pen(PenKind::Out, (0.5, 0.5), 0.0);
    wait_for("out", || {
        window.told().contains(&Told::Out(1)).then_some(())
    });
    window.clear();
    compositor.send(Request::PenTablet(false));
    let told = wait_for("gone again", || {
        Some(window.told()).filter(|t| t.len() >= 2)
    });
    assert_eq!(
        told,
        [
            Told::ToolRemoved(1),
            Told::TabletRemoved("subline pen".into())
        ]
    );

    // Back before the clients were told it went: the old tablet still goes, the tool stays.
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    wait_for("in", || {
        window
            .told()
            .iter()
            .any(|t| matches!(t, Told::In(_)))
            .then_some(())
    });
    window.clear();
    compositor.send(Request::PenTablet(false));
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    let told = wait_for("the old tablet gone", || {
        Some(window.told()).filter(|t| t.contains(&Told::TabletRemoved("subline pen".into())))
    });
    let order: Vec<&Told> = told
        .iter()
        .filter(|t| {
            !matches!(
                t,
                Told::Frame(_) | Told::Motion(..) | Told::Pressure(..) | Told::Tilt(..)
            )
        })
        .collect();
    assert_eq!(
        order,
        [
            &Told::Out(2),
            &Told::TabletAdded("subline pen".into()),
            &Told::In(2),
            &Told::TabletRemoved("subline pen".into())
        ],
        "{told:?}"
    );
}

/// Frames are begun late before the vblank once enough were drawn to say how long they take,
/// and a window that inks at its frame callbacks keeps hearing them.
#[test]
fn frames_are_begun_before_the_vblank_and_windows_keep_hearing() {
    let compositor = Compositor::start("1520x952");
    let window = compositor.open_pen(
        "pen.paced",
        PenSpec {
            framed: true,
            ..Default::default()
        },
    );
    compositor.wait_still();
    compositor.perf(PerfCommand::On);
    for _ in 0..3 {
        stroke(&compositor, 30);
        wait_for("every sample shown", || {
            Some(window.samples()).filter(|s| s.iter().all(|s| s.shown.is_some()))
        });
    }
    let heard = window.log.lock().unwrap().heard.clone();
    assert!(
        heard.iter().filter(|callback| **callback).count() >= 3,
        "{heard:?}"
    );
    let status = wait_for("a lead told", || {
        Some(compositor.perf(PerfCommand::Status)).filter(|s| s.lead_us.is_some())
    });
    let (lead, margin) = status.lead_us.unwrap();
    assert!(
        margin >= 500 && lead >= margin && lead <= status.refresh_us,
        "{lead} {margin}"
    );
}

/// `display.late_latch` off: frames are begun as soon as asked, as before; they still come.
#[test]
fn with_late_latching_off_frames_still_come() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[display]\nlate_latch = false\n")
        .start();
    let window = compositor.open_pen(
        "pen.early",
        PenSpec {
            framed: true,
            ..Default::default()
        },
    );
    compositor.wait_still();
    stroke(&compositor, 30);
    let samples = wait_for("every sample shown", || {
        Some(window.samples()).filter(|s| s.len() >= 30 && s.iter().all(|s| s.shown.is_some()))
    });
    assert!(samples.len() >= 30);
}

/// An app's cursor for a tool is drawn where the tool is while it is over that app, with
/// unless `pen.hide_cursor` is on: then none shows.
#[test]
fn a_tools_cursor_from_its_app_is_drawn_where_the_tool_is() {
    let red = |compositor: &Compositor, at: (usize, usize)| {
        compositor.screenshot().pixel(at) == [255, 0, 0]
    };
    let spec = PenSpec {
        cursor: Some((0xffff0000, 16)),
        ..Default::default()
    };

    let compositor = Compositor::start("1520x952");
    let window = compositor.open_pen("pen.cursor", spec);
    compositor.wait_still();
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    wait_for("the tool's cursor drawn", || {
        red(&compositor, (760, 476)).then_some(())
    });
    compositor.pen(PenKind::Motion, (0.6, 0.5), 0.0);
    wait_for("the cursor where the tool went", || {
        red(&compositor, (912, 476)).then_some(())
    });
    assert!(!red(&compositor, (760, 476)));
    compositor.pen(PenKind::Out, (0.6, 0.5), 0.0);
    wait_for("gone with the tool", || {
        (!red(&compositor, (912, 476))).then_some(())
    });
    drop(window);

    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[pen]\nhide_cursor = true\n")
        .start();
    let window = compositor.open_pen("pen.cursor", spec);
    compositor.wait_still();
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    compositor.pen(PenKind::Motion, (0.5, 0.5), 0.0);
    wait_for("in range", || {
        window
            .told()
            .iter()
            .any(|t| matches!(t, Told::Motion(..)))
            .then_some(())
    });
    compositor.send(Request::State);
    assert!(
        !red(&compositor, (760, 476)),
        "hidden over an app that takes the pen"
    );
}

/// Without a cursor from the app the arrow shows at the tool, and the pointer stays where it
/// was.
#[test]
fn a_tool_without_a_cursor_of_its_own_shows_the_arrow() {
    let compositor = Compositor::start("1520x952");
    let _window = compositor.open_pen("pen.arrow", PenSpec::default());
    compositor.wait_still();
    let none = compositor.screenshot();
    compositor.pen(PenKind::In, (0.5, 0.5), 0.0);
    wait_for("the arrow at the tool", || {
        (changed_about(&none, &compositor.screenshot(), (772, 488)) > 20).then_some(())
    });
    compositor.pen(PenKind::Out, (0.5, 0.5), 0.0);
    wait_for("gone", || {
        (changed_about(&none, &compositor.screenshot(), (772, 488)) == 0).then_some(())
    });
}

/// The other end of the pen is a tool of its own, told as an eraser; tilt reaches the app as
/// the turned screen has it.
#[test]
fn the_eraser_is_told_as_one_and_tilt_turns_with_the_screen() {
    let compositor = Compositor::new("952x1520").rotation(90).start();
    let window = compositor.open_pen("pen.tilt", PenSpec::default());
    compositor.wait_still();
    pen_with(&compositor, PenKind::In, (0.5, 0.5), [30.0, -10.0], false);
    let told = wait_for("in range", || {
        Some(window.told()).filter(|t| t.contains(&Told::In(0)))
    });
    assert!(told.contains(&Told::ToolAdded {
        tool: 0,
        eraser: false
    }));
    let tilt = told
        .iter()
        .find_map(|t| {
            if let Told::Tilt(_, x, y) = t {
                Some((*x, *y))
            } else {
                None
            }
        })
        .expect("a tilt");
    assert!(
        (tilt.0 - 10.0).abs() < 0.1 && (tilt.1 - 30.0).abs() < 0.1,
        "turned a quarter with the screen: {tilt:?}"
    );
    pen_with(&compositor, PenKind::Out, (0.5, 0.5), [0.0; 2], false);

    pen_with(&compositor, PenKind::In, (0.5, 0.5), [0.0; 2], true);
    let told = wait_for("the eraser in range", || {
        Some(window.told()).filter(|t| t.contains(&Told::In(1)))
    });
    assert!(
        told.contains(&Told::ToolAdded {
            tool: 1,
            eraser: true
        }),
        "{told:?}"
    );
}

/// `display.late_frame_callbacks` on: a window that draws at each frame callback hears of its
/// frames later in the refresh, and each thing it draws is still shown.
#[test]
fn with_frame_callbacks_sent_late_a_window_that_animates_is_still_shown() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[display]\nlate_frame_callbacks = true\n")
        .start();
    let window = compositor.open_pen(
        "pen.late",
        PenSpec {
            animates: Some(1),
            ..Default::default()
        },
    );
    let vblanks = wait_for("a hundred frames of its shown", || {
        let shown: std::collections::BTreeSet<_> =
            window.samples().iter().filter_map(|s| s.shown).collect();
        (shown.len() >= 100).then_some(shown)
    });
    assert!(vblanks.len() >= 100);
}

/// How many frames a second a window gets on screen that animates and takes a given time to
/// draw each: late drawing on, with frame callbacks sent late too, and off:
/// `cargo test -p subline --test pen rates -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: prints a table"]
fn rates_of_windows_that_take_long_to_draw() {
    println!(
        "draws in   frames shown a second (60 Hz): late drawing on / and callbacks late / off"
    );
    for slow in [2, 8, 12, 14, 16, 18, 20, 25, 34] {
        let mut shown = Vec::new();
        for (late, callbacks) in [(true, false), (true, true), (false, false)] {
            let config = format!(
                "version = 1\n[display]\nlate_latch = {late}\nlate_frame_callbacks = {callbacks}\n"
            );
            let compositor = Compositor::new("1520x952").config(&config).start();
            let window = compositor.open_pen(
                "pen.slow",
                PenSpec {
                    animates: Some(slow),
                    ..Default::default()
                },
            );
            compositor.wait_still();
            std::thread::sleep(std::time::Duration::from_millis(500));
            let from = (
                window
                    .samples()
                    .iter()
                    .filter(|s| s.shown.is_some())
                    .count(),
                std::time::Instant::now(),
            );
            std::thread::sleep(std::time::Duration::from_secs(3));
            let samples = window.samples();
            let vblanks: std::collections::BTreeSet<_> = samples
                .iter()
                .skip(from.0)
                .filter_map(|s| s.shown)
                .collect();
            shown.push(vblanks.len() as f64 / from.1.elapsed().as_secs_f64());
        }
        println!(
            "{slow:>5} ms   {:>5.1} / {:>5.1} / {:>5.1}",
            shown[0], shown[1], shown[2]
        );
    }
}
