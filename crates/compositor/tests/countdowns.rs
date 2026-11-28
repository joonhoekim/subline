//! Timers and the stopwatch worked over IPC, as the timer tab and scripts work them. Time is
//! moved on through the power policy's test clock, not waited for.

mod common;

use std::{fs, path::PathBuf};

use common::{Compositor, wait_for};
use subline_ipc::{CountdownCommand, Ongoing, OngoingKind, Request, Response};

fn countdown(c: &Compositor, command: CountdownCommand) -> Response {
    c.send(Request::Countdown(command))
}

fn timer(c: &Compositor, ms: u64) -> u32 {
    match countdown(c, CountdownCommand::Timer { ms }) {
        Response::Timer(id) => id,
        other => panic!("unexpected {other:?}"),
    }
}

fn row(c: &Compositor, kind: OngoingKind, id: u32) -> Option<Ongoing> {
    c.state()
        .ongoing
        .into_iter()
        .find(|o| o.kind == kind && o.id == id)
}

fn alarm(c: &Compositor, summary: &str) -> subline_ipc::Notification {
    wait_for(summary, || {
        c.state()
            .notification_list
            .into_iter()
            .find(|n| n.summary == summary)
    })
}

fn suspends(c: &Compositor) -> u32 {
    c.state().power.suspends
}

/// Idle sleep after a minute, nothing locking in between.
const SLEEPY: &str = "version = 1\n[power]\nsuspend_idle_min_ac = 1\nsuspend_idle_min_battery = 1\n[lock]\nenabled = false\n";

#[test]
fn timers_and_the_stopwatch_are_ongoing_and_a_timer_rings_when_it_ends() {
    let c = Compositor::start("952x1520");
    let long = timer(&c, 3_600_000);
    let hour = row(&c, OngoingKind::Timer, long).expect("listed");
    assert_eq!(hour.text, "타이머 60분");
    assert!(hour.value > 3_500 && !hour.paused);
    assert_eq!(
        countdown(&c, CountdownCommand::Pause(long)),
        Response::Handled
    );
    assert!(row(&c, OngoingKind::Timer, long).unwrap().paused);
    countdown(&c, CountdownCommand::StopwatchStart);
    assert!(row(&c, OngoingKind::Stopwatch, 0).is_some());

    let short = timer(&c, 30_000);
    assert_eq!(
        row(&c, OngoingKind::Timer, short).unwrap().text,
        "타이머 30초"
    );
    c.advance(31.0);
    let alarm = alarm(&c, "타이머 30초 끝");
    assert_eq!(alarm.app, "타이머");
    assert!(
        row(&c, OngoingKind::Timer, short).is_none(),
        "gone once done"
    );
    assert!(
        row(&c, OngoingKind::Timer, long).is_some(),
        "paused, it waits"
    );
    wait_for("its banner", || {
        (c.state().banner == Some(alarm.id)).then_some(())
    });

    countdown(&c, CountdownCommand::Cancel(long));
    countdown(&c, CountdownCommand::StopwatchReset);
    assert!(c.state().ongoing.is_empty());
}

/// A running timer holds idle sleep off, and its end does not let the idle time before it put
/// the machine to sleep as it rings; nor does pausing the last one after a long idle.
#[test]
fn a_timer_holds_idle_sleep_off_and_ringing_or_pausing_does_not_sleep_at_once() {
    let c = Compositor::new("952x1520").config(SLEEPY).start();
    timer(&c, 600_000);
    c.advance(601.0);
    alarm(&c, "타이머 10분 끝");
    assert_eq!(suspends(&c), 0, "not as it rings");
    c.advance(61.0);
    wait_for("idle sleep, once nothing holds it", || {
        (suspends(&c) == 1).then_some(())
    });

    let c = Compositor::new("952x1520").config(SLEEPY).start();
    let id = timer(&c, 600_000);
    c.advance(120.0);
    assert_eq!(suspends(&c), 0, "held off");
    countdown(&c, CountdownCommand::Pause(id));
    assert_eq!(suspends(&c), 0, "the pause is someone there");
    c.advance(61.0);
    wait_for("idle sleep after", || (suspends(&c) == 1).then_some(()));
}

fn state_home(name: &str, text: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("subline-countdowns-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::write(dir.join("subline/countdowns.json"), text).unwrap();
    dir
}

/// What was saved carries on: one that ran out while nothing ran rings at once; a broken file
/// is set aside rather than written over.
#[test]
fn saved_timers_carry_on_at_start_and_a_broken_file_is_set_aside() {
    let saved = r#"{"timers":[{"id":4,"set_ms":60000,"run":{"running":{"ends_ms":1000}}},{"id":5,"set_ms":120000,"run":{"paused":{"left_ms":90000}}}],"next":6,"last_set_ms":120000}"#;
    let home = state_home("saved", saved);
    let c = Compositor::new("952x1520")
        .envs(&[("XDG_STATE_HOME", &home)])
        .start();
    alarm(&c, "타이머 1분 끝");
    let kept = row(&c, OngoingKind::Timer, 5).expect("the paused one");
    assert_eq!((kept.value, kept.paused), (90, true));
    let next = timer(&c, 1_000);
    assert_eq!(next, 6, "ids go on from the file");
    drop(c);
    let _ = fs::remove_dir_all(&home);

    let home = state_home("broken", "{");
    let c = Compositor::new("952x1520")
        .envs(&[("XDG_STATE_HOME", &home)])
        .start();
    wait_for("set aside", || {
        home.join("subline/countdowns.json.bad")
            .is_file()
            .then_some(())
    });
    assert_eq!(
        fs::read_to_string(home.join("subline/countdowns.json.bad")).unwrap(),
        "{"
    );
    assert!(c.state().ongoing.is_empty());
    drop(c);
    let _ = fs::remove_dir_all(&home);
}
