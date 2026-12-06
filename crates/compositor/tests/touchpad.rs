mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, wait_for};
use subline_ipc::{PadGesture, Request, View};

fn pad(compositor: &Compositor, gesture: PadGesture, time_us: u64) {
    compositor.send(Request::Touchpad {
        gesture,
        time_us: Some(time_us),
    });
}

/// A touchpad swipe of `fingers` going (dx, dy) in all, in ten steps over `ms`.
fn swipe(compositor: &Compositor, fingers: u32, (dx, dy): (f64, f64), ms: u64) {
    let step = ms * 100;
    pad(compositor, PadGesture::SwipeBegin { fingers }, 0);
    for i in 1..=10 {
        pad(
            compositor,
            PadGesture::SwipeUpdate {
                dx: dx / 10.0,
                dy: dy / 10.0,
            },
            i * step,
        );
    }
    pad(
        compositor,
        PadGesture::SwipeEnd { cancelled: false },
        10 * step,
    );
}

/// A pinch of `fingers` from scale 1 to `to`, in ten steps over 200 ms.
fn pinch(compositor: &Compositor, fingers: u32, to: f64) {
    pad(compositor, PadGesture::PinchBegin { fingers }, 0);
    for i in 1..=10u64 {
        let scale = 1.0 + (to - 1.0) * i as f64 / 10.0;
        pad(
            compositor,
            PadGesture::PinchUpdate {
                dx: 0.0,
                dy: 0.0,
                scale,
                rotation: 0.0,
            },
            i * 20_000,
        );
    }
    pad(
        compositor,
        PadGesture::PinchEnd { cancelled: false },
        200_000,
    );
}

/// Three fingers on the touchpad are three fingers on the screen: the content follows them to
/// the next cell, and a slow short swipe only peeks.
#[test]
fn three_fingers_on_the_touchpad_move_between_cells() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", 0xffcc3333);
    compositor.send(Request::cell(1, 0));
    let _b = compositor.open("test.b", 0xff3333cc);
    compositor.wait_still();

    swipe(&compositor, 3, (300.0, 0.0), 200);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "right: the cell to the left"
    );
    compositor.wait_still();
    swipe(&compositor, 4, (-300.0, 10.0), 200);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.b"),
        "four fingers sideways do what three do"
    );
    compositor.wait_still();
    swipe(&compositor, 3, (-60.0, 0.0), 600);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.b"),
        "a slow short swipe springs back"
    );
    assert!(compositor.state().animating);
    compositor.wait_still();

    pad(&compositor, PadGesture::SwipeBegin { fingers: 3 }, 0);
    pad(
        &compositor,
        PadGesture::SwipeUpdate { dx: 300.0, dy: 0.0 },
        50_000,
    );
    pad(
        &compositor,
        PadGesture::SwipeEnd { cancelled: true },
        100_000,
    );
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.b"),
        "a cancelled swipe goes back"
    );
}

/// Four fingers gathering open the overview and spreading close it, as on the screen.
#[test]
fn four_fingers_pinching_on_the_touchpad_zoom_the_overview() {
    let compositor = Compositor::start("1520x952");
    let _a = compositor.open("test.a", 0xffcc3333);
    compositor.wait_still();
    pinch(&compositor, 4, 0.5);
    wait_for("the overview", || {
        (compositor.state().view == View::Overview).then_some(())
    });
    compositor.wait_still();
    pinch(&compositor, 4, 2.0);
    wait_for("back to work", || {
        (compositor.state().view == View::Cell).then_some(())
    });
}

/// Two-finger pinches and holds are the app's, over pointer-gestures; three-finger swipes never
/// reach it.
#[test]
fn two_finger_pinches_and_holds_go_to_the_app() {
    let compositor = Compositor::start("1520x952");
    let a = compositor.open("test.a", 0xffcc3333);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    pinch(&compositor, 2, 1.5);
    wait_for("the pinch", || {
        (a.pointer.pinches.load(Ordering::Relaxed) == 1
            && a.pointer.pinch_scale.load(Ordering::Relaxed) == 1500)
            .then_some(())
    });
    pad(&compositor, PadGesture::HoldBegin { fingers: 3 }, 0);
    pad(
        &compositor,
        PadGesture::HoldEnd { cancelled: true },
        100_000,
    );
    wait_for("the hold", || {
        (a.pointer.holds.load(Ordering::Relaxed) == 1).then_some(())
    });
    swipe(&compositor, 3, (0.0, -20.0), 200);
    a.caught_up();
    assert_eq!(a.pointer.swipes.load(Ordering::Relaxed), 0, "the shell's");
    assert_eq!(
        compositor.state().view,
        View::Cell,
        "and the shell did not zoom"
    );
}

/// The Type Cover's touchpad [mm].
const PAD: [f64; 2] = [96.2, 52.4];
/// 400 px/s, so that the scroll going on is soon far more than the fingers' own.
const ON: &str = "version = 1\n[touchpad]\nedge_continue = true\nedge_continue_wait_ms = 100\nedge_continue_lines_s = 20\n";

fn fingers(compositor: &Compositor, at: &[[f64; 2]]) {
    compositor.send(Request::PadContacts {
        size: PAD,
        at: at.to_vec(),
    });
}

/// Two fingers, the second 6 mm behind, going ten steps along the pad's height to `to` mm from
/// its top and resting there, libinput scrolling `dy` a step.
fn scroll_to(compositor: &Compositor, to: f64, step: f64, dy: f64) {
    for i in 0..=10 {
        let y = to - step * f64::from(10 - i);
        fingers(compositor, &[[40.0, y], [55.0, y - 3.0 * step]]);
        if i > 0 {
            compositor.send(Request::PadScroll { dx: 0.0, dy });
        }
    }
}

fn lift(compositor: &Compositor) {
    fingers(compositor, &[]);
    compositor.send(Request::PadScroll { dx: 0.0, dy: 0.0 });
}

fn trials(compositor: &Compositor) -> Vec<subline_ipc::PadTrial> {
    match compositor.send(Request::PadLog(subline_ipc::PadLogCommand::Status)) {
        subline_ipc::Response::PadLog(status) => status.trials,
        other => panic!("{other:?}"),
    }
}

/// A two-finger scroll that rests at the touchpad's edge goes on in the app under the pointer
/// as the finger scroll it was, the way libinput scrolled, until the fingers lift.
#[test]
fn a_scroll_resting_at_the_touchpads_edge_goes_on() {
    let compositor = Compositor::new("1520x952").config(ON).start();
    let a = compositor.open("test.a", 0xffcc3333);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    let scrolled = || a.pointer.scrolled.load(Ordering::Relaxed);
    let stops = || a.pointer.scroll_stops.load(Ordering::Relaxed);

    scroll_to(&compositor, 51.0, 2.0, 3.0);
    wait_for("the scroll going on", || {
        (scrolled() > 30_000 + 300_000).then_some(())
    });
    assert_eq!(stops(), 0, "the fingers are still down");
    lift(&compositor);
    let rested = scrolled();
    wait_for("the stop", || (stops() == 1).then_some(()));
    a.caught_up();
    assert!(
        (scrolled() - rested).abs() < 50,
        "nothing after the fingers lift but a step on its way: {} then {}",
        rested,
        scrolled()
    );
    assert_eq!(
        a.pointer.finger_scrolls.load(Ordering::Relaxed) as usize,
        a.pointer.scroll_frames.lock().unwrap().len(),
        "every frame a finger's, the stop's too"
    );

    let rested = scrolled();
    scroll_to(&compositor, 1.0, -2.0, 3.0);
    wait_for("up at the top edge, natural scrolling off", || {
        (scrolled() > rested + 30_000 + 300_000).then_some(())
    });
    lift(&compositor);
    wait_for("the stop", || (stops() == 2).then_some(()));
    let rested = scrolled();

    scroll_to(&compositor, 51.0, 2.0, -3.0);
    wait_for("down at the bottom edge, natural scrolling on", || {
        (scrolled() < rested - 30_000 - 300_000).then_some(())
    });
    compositor.send(Request::PointerButton {
        pressed: true,
        secondary: false,
    });
    compositor.send(Request::PointerButton {
        pressed: false,
        secondary: false,
    });
    let pressed = scrolled();
    a.caught_up();
    assert_eq!(scrolled(), pressed, "a press ends it");
}

/// What GTK throws the content on by at a stop (gtkeventcontrollerscroll.c): the scrolls of the
/// 150 ms before the newest event, the stop among them, over the time from the first to the last.
fn gtk_throw(frames: &[(u32, f64, bool)]) -> f64 {
    let mut history: Vec<(u32, f64)> = Vec::new();
    for &(time, dy, stop) in frames {
        if stop || dy != 0.0 {
            history.retain(|h| h.0 + 150 >= time);
            history.push((time, if stop { 0.0 } else { dy }));
        }
    }
    let (first, last) = (history[0].0, history[history.len() - 1].0);
    if last == first {
        0.0
    } else {
        history.iter().map(|h| h.1).sum::<f64>() * 1000.0 / f64::from(last - first)
    }
}

/// What Chromium throws it on by (wayland_event_source.cc, ComputeFlingVelocity): nothing when
/// the frame before the stop is more than 200 ms old, else the slope of a line through the last
/// three scroll frames, each put at the time since the frame before it.
fn chromium_throw(frames: &[(u32, f64, bool)]) -> f64 {
    let stop = frames.len() - 1;
    let dt = |i: usize| f64::from(frames[i].0 - frames[i - 1].0) / 1000.0;
    if dt(stop) > 0.2 {
        return 0.0;
    }
    let (mut t, mut x, mut sums) = (dt(stop), 0.0, [0.0; 4]);
    for i in (stop - 3..stop).rev() {
        t += dt(i);
        x += frames[i].1;
        sums = [sums[0] + t * t, sums[1] + t, sums[2] + t * x, sums[3] + x];
    }
    let det = 3.0 * sums[0] - sums[1] * sums[1];
    if det == 0.0 {
        0.0
    } else {
        (3.0 * sums[2] - sums[1] * sums[3]) / det
    }
}

/// What Firefox does (SimpleVelocityTracker.cpp, apz.velocity_relevance_time_ms): the mean speed
/// of the scrolls of the 100 ms before the stop, each over the time since the one before.
fn firefox_throw(frames: &[(u32, f64, bool)]) -> f64 {
    let stop = frames[frames.len() - 1].0;
    let recent: Vec<f64> = (1..frames.len() - 1)
        .filter(|&i| frames[i].0 + 100 > stop && frames[i].0 > frames[i - 1].0 + 5)
        .map(|i| frames[i].1 * 1000.0 / f64::from(frames[i].0 - frames[i - 1].0))
        .collect();
    if recent.is_empty() {
        0.0
    } else {
        recent.iter().sum::<f64>() / recent.len() as f64
    }
}

/// Apps throw the content on by how fast it scrolled before the stop. After a scroll that went
/// on by itself none does, by the rule of each: the stop comes late, behind three scrolls too
/// small to see that add up to nothing.
#[test]
fn the_stop_after_a_scroll_that_went_on_throws_nothing() {
    let compositor = Compositor::new("1520x952").config(ON).start();
    let a = compositor.open("test.a", 0xffcc3333);
    compositor.wait_still();
    compositor.pointer_by(760.0, 476.0);
    compositor.send(Request::PadLog(subline_ipc::PadLogCommand::On));
    let stops = || a.pointer.scroll_stops.load(Ordering::Relaxed);
    let frames = || a.pointer.scroll_frames.lock().unwrap().clone();

    // The rules as written here: fingers lifted straight from a scroll of 750 px/s throw it on
    // in every app, and one small scroll 160 ms later with the stop behind it still does in
    // Chromium.
    let scroll: Vec<(u32, f64, bool)> = (0..12).map(|i| (1000 + 8 * i, 6.0, false)).collect();
    let thrown = [&scroll[..], &[(1098, 0.0, true)]].concat();
    assert!(
        (gtk_throw(&thrown) - 750.0).abs() < 100.0
            && (chromium_throw(&thrown) - 750.0).abs() < 1.0
            && (firefox_throw(&thrown) - 750.0).abs() < 1.0
    );
    let rested = [&scroll[..], &[(1248, 1.0 / 64.0, false), (1248, 0.0, true)]].concat();
    assert_eq!(gtk_throw(&rested), 0.0);
    assert!(
        (chromium_throw(&rested) - 750.0).abs() < 1.0,
        "{}",
        chromium_throw(&rested)
    );

    scroll_to(&compositor, 51.0, 2.0, 3.0);
    wait_for("the scroll going on at its speed", || {
        (a.pointer.scrolled.load(Ordering::Relaxed) > 30_000 + 400_000).then_some(())
    });
    lift(&compositor);
    wait_for("the stop", || (stops() == 1).then_some(()));
    let all = frames();
    let went = &all[..];
    let n = went.len();
    assert!(
        went[n - 1].2 && went[n - 1].1 == 0.0,
        "the stop in a frame of its own"
    );
    let settle: Vec<f64> = went[n - 4..n - 1].iter().map(|f| f.1).collect();
    assert_eq!(
        settle,
        [1.0 / 64.0, -1.0 / 32.0, 1.0 / 64.0],
        "three scrolls too small to see"
    );
    assert!(
        went[n - 5].1 > 1.0,
        "behind the scroll that went on: {:?}",
        &went[n - 6..]
    );
    assert!(
        went[n - 4].0 - went[n - 5].0 >= 169,
        "170 ms after it: {:?}",
        &went[n - 6..]
    );
    assert!(
        went[n - 1].0 - went[n - 2].0 >= 219,
        "and the stop 220 ms after them"
    );
    assert_eq!(gtk_throw(went), 0.0);
    assert_eq!(chromium_throw(went), 0.0);
    assert!(firefox_throw(went).abs() < 1.0);
    // Chromium's line through the three, were the stop to come with them.
    let with = [&went[..n - 1], &[(went[n - 2].0 + 1, 0.0, true)]].concat();
    assert!(
        chromium_throw(&with).abs() < 5.0,
        "{}",
        chromium_throw(&with)
    );

    let told = trials(&compositor);
    assert_eq!(told.len(), 1);
    let t = &told[0];
    assert_eq!(
        (t.speed, t.end.as_deref(), t.late_px),
        (400.0, Some("lifted"), 0.0),
        "{t:?}"
    );
    assert!(
        (t.to_edge_mm - 1.4).abs() < 0.01 && t.stop_after_ms >= Some(400),
        "{t:?}"
    );

    // Fingers scrolling again before the stop: one scroll to the app, which hears no stop between.
    let before = a.pointer.scrolled.load(Ordering::Relaxed);
    scroll_to(&compositor, 51.0, 2.0, 3.0);
    wait_for("the scroll going on", || {
        (a.pointer.scrolled.load(Ordering::Relaxed) > before + 30_000 + 20_000).then_some(())
    });
    lift(&compositor);
    for _ in 0..3 {
        compositor.send(Request::PadScroll { dx: 0.0, dy: 6.0 });
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    a.caught_up();
    assert_eq!(stops(), 1, "the stop kept back is not sent");
    lift(&compositor);
    wait_for("the stop of the fingers' own scroll", || {
        (stops() == 2).then_some(())
    });

    let path = compositor.dir().join("pad.jsonl");
    compositor.send(Request::PadLog(subline_ipc::PadLogCommand::Dump {
        path: path.clone(),
    }));
    let record = std::fs::read_to_string(&path).unwrap();
    let kinds = |kind: &str| {
        record
            .lines()
            .filter(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["ev"] == kind)
            .count()
    };
    assert_eq!(
        (
            kinds("on"),
            kinds("end"),
            kinds("stop-held"),
            kinds("stop-dropped"),
            kinds("stop-sent")
        ),
        (1, 2, 2, 1, 2),
        "{record}"
    );
    assert!(kinds("frame") >= 25 && kinds("rest") >= 2 && kinds("axis") > 100);
}
