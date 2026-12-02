//! What is under way, pinned above the notification center's tabs: a strip of rows for the
//! recording, the timers, the stopwatch and the notifications telling their progress.

mod common;

use common::{Bus, Compositor, wait_for};
use subline_ipc::{Action, CountdownCommand, OngoingKind, Request, Response};

fn paused(c: &Compositor, id: u32) -> bool {
    c.state()
        .ongoing
        .iter()
        .find(|o| o.kind == OngoingKind::Timer && o.id == id)
        .is_some_and(|o| o.paused)
}

fn names(c: &Compositor) -> Vec<String> {
    c.state()
        .panel_ongoing
        .into_iter()
        .map(|h| h.name)
        .filter(|n| n.matches(':').count() < 2 && n != "stopwatch:end")
        .collect()
}

#[test]
fn the_strip_shows_a_timer_and_a_progress_note_and_its_buttons_work() {
    let bus = Bus::start();
    let c = Compositor::on_bus(&bus);
    let id = c.timer(300_000);
    let note = bus.notify_hinted(
        "Files",
        0,
        "a.iso",
        "2 of 4 MB",
        "[]",
        "{'value': <int32 50>}",
    );
    wait_for("under way", || (c.state().ongoing.len() == 2).then_some(()));
    c.action(Action::Notifications);
    c.wait_still();
    let rows = names(&c);
    assert!(
        rows.contains(&format!("timer:{id}")) && rows.contains(&format!("progress:{note}")),
        "{rows:?}"
    );
    let timer_row = c.strip_rect(&format!("timer:{id}"));
    let tabs = c.state().panel_tabs;
    assert!(
        tabs.iter()
            .all(|t| t.rect[1] >= timer_row[1] + timer_row[3]),
        "the tabs under the strip"
    );

    c.tap_rect(c.strip_rect(&format!("timer:{id}:pause")));
    wait_for("paused", || paused(&c, id).then_some(()));
    c.tap_rect(c.strip_rect(&format!("timer:{id}:resume")));
    wait_for("running again", || (!paused(&c, id)).then_some(()));
    c.tap_rect(c.strip_rect(&format!("timer:{id}:end")));
    wait_for("cancelled", || {
        (!c.state()
            .ongoing
            .iter()
            .any(|o| o.kind == OngoingKind::Timer))
        .then_some(())
    });
    c.wait_still();
    assert_eq!(names(&c), [format!("progress:{note}")]);

    // The arrows go through the strip first; Delete lets the note go as a swipe would.
    c.keys(&[DOWN]);
    c.keys(&[DELETE]);
    wait_for("dismissed", || c.state().ongoing.is_empty().then_some(()));
    assert!(c.state().notifications, "the panel stays");
}

const DOWN: u32 = 108;
const DELETE: u32 = 111;

/// Past four rows the fourth says how many more, and opens the strip in place.
#[test]
fn past_four_rows_the_strip_opens_in_place() {
    let c = Compositor::start("952x1520");
    for s in 1..=6 {
        c.timer(s * 60_000);
    }
    c.action(Action::Notifications);
    c.wait_still();
    let rows = |c: &Compositor| {
        names(c)
            .into_iter()
            .filter(|n| n.starts_with("timer:") || n == "more")
            .count()
    };
    assert_eq!(rows(&c), 4, "three timers and more");
    let before = c.state().panel_tabs[0].rect[1];
    c.tap_rect(c.strip_rect("more"));
    wait_for("all six", || (rows(&c) == 6).then_some(()));
    c.wait_still();
    assert!(
        c.state().panel_tabs[0].rect[1] > before,
        "the tabs went down"
    );
    c.action(Action::Notifications);
    c.wait_still();
    c.action(Action::Notifications);
    c.wait_still();
    assert_eq!(rows(&c), 4, "folded again once the panel went in");
}

/// The timer tab sets hours, minutes and seconds each, a + carrying and a − borrowing, the
/// arrows choosing which and going to the next tab past the ends; chips add, clear goes back to zero, and start starts it and goes back
/// to zero. While it is in sight the strip leaves the timers to it.
#[test]
fn the_timer_tab_starts_a_timer_and_the_strip_leaves_it_the_timers() {
    let c = Compositor::start("952x1520");
    let id = c.timer(600_000);
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_rect(c.strip_rect(&format!("timer:{id}")));
    wait_for("the timer tab", || {
        (c.state().panel_tab == "timer").then_some(())
    });
    c.wait_still();
    assert!(
        !names(&c).iter().any(|n| n.starts_with("timer:")),
        "the strip leaves the timers to the tab"
    );
    c.timer_rect("set:0");
    c.timer_rect("start:dim");

    let tap = |name: &str| c.tap_rect(c.timer_rect(name));
    tap("add:5");
    c.timer_rect("set:300");
    tap("add:5");
    c.timer_rect("set:600");
    tap("clear");
    c.timer_rect("set:0");
    tap("minus:s");
    c.timer_rect("set:0");
    tap("add:1");
    tap("minus:s");
    c.timer_rect("set:59");
    tap("plus:s");
    c.timer_rect("set:60");
    tap("plus:h");
    c.timer_rect("set:3660");
    tap("minus:h");

    c.timer_rect("chosen:m");
    c.key(RIGHT);
    c.timer_rect("chosen:s");
    c.key(UP);
    c.timer_rect("set:61");
    c.key(LEFT);
    c.key(LEFT);
    c.timer_rect("chosen:h");
    c.key(LEFT);
    wait_for("past the hours, the tab before", || {
        (c.state().panel_tab == "calendar").then_some(())
    });
    c.key(RIGHT);
    wait_for("back", || (c.state().panel_tab == "timer").then_some(()));
    c.wait_still();
    c.timer_rect("chosen:h");
    c.key(RIGHT);
    c.key(UP);
    c.timer_rect("set:121");
    tap("start");
    c.timer_rect("set:0");
    let ongoing = || {
        c.state()
            .ongoing
            .into_iter()
            .filter(|o| o.kind == OngoingKind::Timer)
            .map(|o| o.text)
            .collect::<Vec<_>>()
    };
    wait_for("started", || (ongoing().len() == 2).then_some(()));
    assert_eq!(ongoing()[0], "타이머 2분 1초", "least left first");
    let new = c.state().ongoing[0].id;
    c.tap_rect(c.timer_rect(&format!("timer:{new}:pause")));
    wait_for("paused", || paused(&c, new).then_some(()));
    c.keys(&[ENTER]);
    c.wait_still();
    assert_eq!(ongoing().len(), 2, "no time set, Enter starts none");
    tap("add:1");
    c.keys(&[ENTER]);
    wait_for("Enter starts another", || {
        (ongoing().len() == 3).then_some(())
    });

    tap("stopwatch:resume");
    wait_for("the stopwatch", || {
        c.state()
            .ongoing
            .iter()
            .any(|o| o.kind == OngoingKind::Stopwatch && !o.paused)
            .then_some(())
    });

    c.tap_tab("notifications");
    wait_for("back on the notifications", || {
        (c.state().panel_tab == "notifications").then_some(())
    });
    c.wait_still();
    assert!(
        names(&c).contains(&format!("timer:{id}")),
        "back in the strip"
    );
}

/// A + held steps again and again, as a key held repeats, until the finger lifts.
#[test]
fn a_plus_held_repeats() {
    let c = Compositor::new("952x1520")
        .config("version = 1\n[keyboard]\nrepeat_delay_ms = 300\nrepeat_rate = 20\n")
        .start();
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("timer");
    wait_for("the timer tab", || {
        (c.state().panel_tab == "timer").then_some(())
    });
    c.wait_still();
    let [x, y, w, h] = c.timer_rect("plus:s");
    let at = c.at_px(((x + w / 2) as f64, (y + h / 2) as f64));
    c.replay_events(&[(0, 0, "down", at)]);
    let set = || {
        c.state()
            .panel_timer
            .into_iter()
            .find_map(|t| t.name.strip_prefix("set:")?.parse::<u64>().ok())
            .unwrap_or(0)
    };
    wait_for("stepping while held", || (set() >= 3).then_some(()));
    c.replay_events(&[(0, 0, "up", at)]);
    c.wait_still();
    let held = set();
    c.wait_still();
    assert_eq!(set(), held, "no more once lifted");
}

/// What the tab offers at the end goes with the timer it starts and stays for the next; a
/// timer that does neither says it ended in its row a while, with no alarm.
#[test]
fn a_timer_does_at_its_end_what_the_tab_offered() {
    let c = Compositor::start("952x1520");
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("timer");
    wait_for("the timer tab", || {
        (c.state().panel_tab == "timer").then_some(())
    });
    c.wait_still();
    c.tap_rect(c.timer_rect("sound:on"));
    c.tap_rect(c.timer_rect("notify:on"));
    c.timer_rect("sound");
    c.timer_rect("notify");
    c.tap_rect(c.timer_rect("add:1"));
    c.tap_rect(c.timer_rect("start"));
    let row = || {
        c.state()
            .ongoing
            .into_iter()
            .find(|o| o.kind == OngoingKind::Timer)
    };
    let id = wait_for("started", row).id;
    c.timer_rect("notify");
    c.advance(61.0);
    wait_for("ended, said in its row", || {
        row().filter(|o| o.id == id && o.value == 0)
    });
    c.timer_rect(&format!("timer:{id}"));
    assert!(
        !c.state()
            .notification_list
            .iter()
            .any(|n| n.summary.starts_with("타이머")),
        "no alarm"
    );
    c.advance(3.0);
    wait_for("gone a while after", || row().is_none().then_some(()));
}

const ENTER: u32 = 28;
const UP: u32 = 103;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;

fn chip(c: &Compositor) -> Option<subline_ipc::ButtonRect> {
    c.state().top_bar_ongoing
}

/// The top bar's chip reads the first thing under way but the recording, keeps its width as
/// the time goes and as more come, and opens the notification center on the tab it keeps.
#[test]
fn the_chip_keeps_its_width_and_opens_the_panel() {
    let c = Compositor::start("952x1520");
    assert!(chip(&c).is_none());
    c.timer(300_000);
    // The timer runs on the real clock too: under load a second or two may have gone.
    let first = wait_for("the chip", || {
        chip(&c).filter(|t| t.name == "5:00" || t.name.starts_with("4:5"))
    });
    c.advance(61.0);
    let later = wait_for("a minute on", || {
        chip(&c).filter(|t| t.name.starts_with("3:5"))
    });
    assert_eq!(later.rect, first.rect, "the same place and width");
    c.send(Request::Countdown(CountdownCommand::StopwatchStart));
    let two = wait_for("one more", || chip(&c).filter(|t| t.name.ends_with("+1")));
    assert_eq!(two.rect, first.rect);
    c.timer(7_200_000);
    let both = wait_for("two more", || chip(&c).filter(|t| t.name.ends_with("+2")));
    assert_eq!(both.rect, first.rect);

    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("calendar");
    wait_for("calendar", || {
        (c.state().panel_tab == "calendar").then_some(())
    });
    c.action(Action::Notifications);
    c.wait_still();
    assert!(!c.state().notifications);
    c.tap_rect(first.rect);
    wait_for("opened", || c.state().notifications.then_some(()));
    assert_eq!(c.state().panel_tab, "calendar", "on the tab it keeps");
    c.action(Action::Notifications);
    c.wait_still();

    let [x, y] = c.outputs().pointer;
    let [cx, cy, w, h] = first.rect;
    c.pointer_by((cx + w / 2) as f64 - x, (cy + h / 2) as f64 - y);
    c.click();
    wait_for("opened by a click", || {
        c.state().notifications.then_some(())
    });

    c.configure("version = 1\n[top_bar]\nongoing = false\n");
    wait_for("turned off", || chip(&c).is_none().then_some(()));
}

/// A row that goes from under a finger (its timer ends) is let be: the row now in its place is
/// not tapped, and nothing breaks.
#[test]
fn a_row_gone_from_under_the_finger_is_let_be() {
    let c = Compositor::start("952x1520");
    let short = c.timer(30_000);
    let long = c.timer(600_000);
    c.action(Action::Notifications);
    c.wait_still();
    let [x, y, w, h] = c.strip_rect(&format!("timer:{short}"));
    let at = c.at_px(((x + w / 3) as f64, (y + h / 2) as f64));
    c.replay_events(&[(0, 0, "down", at)]);
    c.advance(31.0);
    wait_for("the short one ended", || {
        (!c.state().ongoing.iter().any(|o| o.id == short)).then_some(())
    });
    c.replay_events(&[(100_000, 0, "motion", at), (120_000, 0, "up", at)]);
    c.wait_still();
    let state = c.state();
    assert_eq!(
        state.panel_tab, "notifications",
        "the long one was not tapped"
    );
    assert!(state.ongoing.iter().any(|o| o.id == long && !o.paused));
}

/// A finger that goes sideways off a button is no tap.
#[test]
fn a_sideways_drag_is_no_tap() {
    let c = Compositor::start("952x1520");
    let id = c.timer(600_000);
    c.action(Action::Notifications);
    c.wait_still();
    let [x, y, w, h] = c.strip_rect(&format!("timer:{id}:pause"));
    let (cx, cy) = ((x + w / 2) as f64, (y + h / 2) as f64);
    c.replay_finger(&common::drag(
        c.at_px((cx, cy)),
        c.at_px((cx - 200.0, cy)),
        200,
    ));
    c.wait_still();
    assert!(!paused(&c, id), "not paused");

    c.tap_tab("timer");
    wait_for("the timer tab", || {
        (c.state().panel_tab == "timer").then_some(())
    });
    c.wait_still();
    let [x, y, w, h] = c.timer_rect("add:1");
    let (cx, cy) = ((x + w / 2) as f64, (y + h / 2) as f64);
    c.replay_finger(&common::drag(
        c.at_px((cx, cy)),
        c.at_px((cx + 150.0, cy)),
        200,
    ));
    c.wait_still();
    c.timer_rect("set:0");
}

/// Arrows keep to what they chose while the strip changes above it.
#[test]
fn the_arrows_keep_what_they_chose() {
    let c = Compositor::start("952x1520");
    let first = c.timer(60_000);
    let second = c.timer(120_000);
    let third = c.timer(180_000);
    c.action(Action::Notifications);
    c.wait_still();
    c.key(DOWN);
    c.key(DOWN);
    c.send(Request::Countdown(CountdownCommand::Cancel(first)));
    c.wait_still();
    c.key(DELETE);
    let left = || {
        c.state()
            .ongoing
            .into_iter()
            .map(|o| o.id)
            .collect::<Vec<_>>()
    };
    wait_for("the second ended", || (left() == [third]).then_some(()));
    assert!(!left().contains(&second));
}

/// Taller than the screen lets it be, the timer tab scrolls to its stopwatch.
#[test]
fn a_full_timer_tab_scrolls() {
    let c = Compositor::start("1024x640");
    for s in 1..=8 {
        c.timer(s * 60_000);
    }
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("timer");
    wait_for("the timer tab", || {
        (c.state().panel_tab == "timer").then_some(())
    });
    c.wait_still();
    let [_, y, _, h] = c.timer_rect("stopwatch:resume");
    assert!(y + h > 640, "below the screen at first: {y}");
    let [sx, sy, sw, _] = c.timer_rect("set:0");
    let x = (sx + sw / 2) as f64;
    c.replay_finger(&common::drag(
        c.at_px((x, 560.0)),
        c.at_px((x, (sy + 20) as f64)),
        400,
    ));
    c.wait_still();
    let r = c.timer_rect("stopwatch:resume");
    assert!(r[1] + r[3] <= 640, "scrolled into sight: {r:?}");
    c.tap_rect(r);
    wait_for("the stopwatch", || {
        c.state()
            .ongoing
            .iter()
            .any(|o| o.kind == OngoingKind::Stopwatch)
            .then_some(())
    });
}
