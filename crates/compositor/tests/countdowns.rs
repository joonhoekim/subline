//! Timers and the stopwatch worked over IPC, as the timer tab and scripts work them.

mod common;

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

    let short = timer(&c, 1_000);
    let alarm = wait_for("the alarm", || {
        c.state()
            .notification_list
            .into_iter()
            .find(|n| n.summary == "타이머 1초 끝")
    });
    assert_eq!(alarm.app, "타이머");
    let state = c.state();
    assert!(
        !state
            .ongoing
            .iter()
            .any(|o| o.kind == OngoingKind::Timer && o.id == short),
        "gone once done"
    );
    assert!(row(&c, OngoingKind::Timer, long).is_some());
    wait_for("its banner", || {
        (c.state().banner == Some(alarm.id)).then_some(())
    });

    countdown(&c, CountdownCommand::Cancel(long));
    countdown(&c, CountdownCommand::StopwatchReset);
    assert!(c.state().ongoing.is_empty());
}
