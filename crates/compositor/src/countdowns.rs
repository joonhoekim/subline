//! The timers and the stopwatch (`subline-countdown`) on this machine: the clock since boot,
//! a loop timer for the next end, what an end does (an alarm, a sound, the motors, the screen
//! on), idle sleep held off while one runs, and `$XDG_STATE_HOME/subline/countdowns.json`.

use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

use smithay::reexports::calloop::{
    RegistrationToken,
    timer::{TimeoutAction, Timer},
};
use subline_countdown::Boot;
use subline_i18n::tr;
use subline_ipc::{CountdownCommand, Ongoing, OngoingKind};

use crate::state::Subline;

#[derive(Default)]
pub struct Countdowns {
    pub model: subline_countdown::Countdowns,
    /// The loop's timer for the next end, and the end it was set for.
    armed: Option<(Boot, RegistrationToken)>,
}

/// Now on the clock since boot, which goes on while the machine sleeps.
pub fn boot_now() -> Boot {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Safety: clock_gettime only writes the timespec it is given.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) };
    Boot(Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32))
}

fn path() -> PathBuf {
    subline_config::file::state_dir().join("countdowns.json")
}

/// "Timer 5 min", by what it was set to.
pub fn timer_name(set: Duration) -> String {
    let secs = set.as_secs();
    let (minutes, seconds) = (secs / 60, secs % 60);
    match (minutes, seconds) {
        (_, 0) => tr!("timer-minutes", minutes = minutes),
        (0, _) => tr!("timer-seconds", seconds = seconds),
        _ => tr!(
            "timer-minutes-seconds",
            minutes = minutes,
            seconds = seconds
        ),
    }
}

impl Subline {
    /// What was saved, read back; those that ran out in between ring now.
    pub fn countdowns_start(&mut self) {
        let text = match subline_config::file::read_or_empty(&path()) {
            Ok(text) if text.is_empty() => return,
            Ok(text) => text,
            Err(err) => {
                tracing::warn!(%err, "countdowns not read");
                return;
            }
        };
        match subline_countdown::Countdowns::load(&text, boot_now(), SystemTime::now()) {
            Ok(model) => self.countdowns.model = model,
            Err(err) => tracing::warn!(%err, "countdowns not read"),
        }
        self.countdowns_due();
    }

    pub fn countdown_command(&mut self, command: CountdownCommand) -> Result<Option<u32>, String> {
        let now = boot_now();
        let model = &mut self.countdowns.model;
        let (done, why) = match command {
            CountdownCommand::Timer { ms } => {
                return match self.countdowns_timer(Duration::from_millis(ms)) {
                    Some(id) => Ok(Some(id)),
                    None if ms == 0 => Err("a timer needs some time".into()),
                    None => Err(format!("{} timers at most", subline_countdown::TIMERS)),
                };
            }
            CountdownCommand::Pause(id) => (model.pause(id, now), format!("no running timer {id}")),
            CountdownCommand::Resume(id) => {
                (model.resume(id, now), format!("no paused timer {id}"))
            }
            CountdownCommand::Cancel(id) => (model.cancel(id), format!("no timer {id}")),
            CountdownCommand::StopwatchStart => (
                model.stopwatch_start(now),
                "the stopwatch runs already".into(),
            ),
            CountdownCommand::StopwatchPause => (
                model.stopwatch_pause(now),
                "the stopwatch does not run".into(),
            ),
            CountdownCommand::StopwatchReset => (model.stopwatch_reset(), "no stopwatch".into()),
        };
        if !done {
            return Err(why);
        }
        self.countdowns_changed();
        Ok(None)
    }

    /// A timer for `set` from now; none while there are as many as there may be.
    pub fn countdowns_timer(&mut self, set: Duration) -> Option<u32> {
        let id = self.countdowns.model.start(set, boot_now())?;
        tracing::info!(id, secs = set.as_secs_f64(), "timer");
        self.countdowns_changed();
        Some(id)
    }

    /// Saved, the next end set on the loop, idle sleep held off or let be.
    fn countdowns_changed(&mut self) {
        let text = self.countdowns.model.save(boot_now(), SystemTime::now());
        if let Err(err) = subline_config::file::write_atomic(&path(), &text) {
            tracing::warn!(%err, "countdowns not saved");
        }
        self.countdowns_arm();
        self.power_event(subline_power::Event::Tick);
        self.request_redraw();
    }

    /// The loop's clock stops while the machine sleeps, so after waking the end is set again
    /// from the clock since boot, and those past ring now.
    pub fn countdowns_woke(&mut self) {
        if let Some((_, token)) = self.countdowns.armed.take() {
            self.loop_handle.remove(token);
        }
        self.countdowns_due();
    }

    fn countdowns_arm(&mut self) {
        let next = self.countdowns.model.next_deadline();
        if self.countdowns.armed.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        if let Some((_, token)) = self.countdowns.armed.take() {
            self.loop_handle.remove(token);
        }
        let Some(next) = next else {
            return;
        };
        let at = Instant::now() + next.since(boot_now());
        match self
            .loop_handle
            .insert_source(Timer::from_deadline(at), |_, _, state| {
                state.countdowns.armed = None;
                state.countdowns_due();
                TimeoutAction::Drop
            }) {
            Ok(token) => self.countdowns.armed = Some((next, token)),
            Err(err) => tracing::warn!(%err, "timer not set"),
        }
    }

    /// Each timer that ran out rings: an alarm that stays, shown while quiet, with a button to
    /// start it again; a sound, the motors, the screen on.
    fn countdowns_due(&mut self) {
        let due = self.countdowns.model.due(boot_now());
        for timer in &due {
            tracing::info!(id = timer.id, "timer done");
            self.notes_alarm_asking(
                &tr!("timer-app"),
                &tr!("timer-done", name = timer_name(timer.set)),
                "",
                vec![(timer.set.as_millis().to_string(), tr!("timer-again"))],
                |s, key| {
                    if let Ok(ms) = key.parse() {
                        s.countdowns_timer(Duration::from_millis(ms));
                    }
                },
            );
            self.cue(crate::feedback::Cue::TimeUp);
            if !self.power.screen_on() {
                self.power_event(subline_power::Event::Screen(true));
            }
        }
        self.countdowns_changed();
    }

    /// The timers, least left first, and the stopwatch, as the state lists them.
    pub fn countdowns_ongoing(&self) -> Vec<Ongoing> {
        let now = boot_now();
        let model = &self.countdowns.model;
        let timers = model.timers(now).into_iter().map(|t| Ongoing {
            kind: OngoingKind::Timer,
            id: t.id,
            text: timer_name(t.set),
            value: t.left(now).as_secs_f64().ceil() as u64,
            paused: t.paused(),
        });
        let stopwatch = model.stopwatch().map(|s| Ongoing {
            kind: OngoingKind::Stopwatch,
            id: 0,
            text: tr!("stopwatch"),
            value: s.gone(now).as_secs(),
            paused: s.paused(),
        });
        timers.chain(stopwatch).collect()
    }
}
