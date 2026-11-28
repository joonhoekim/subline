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

/// One reading of the clocks for a step: since boot (on through sleep), the wall clock for the
/// file, the loop's.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub boot: Boot,
    pub wall: SystemTime,
    pub at: Instant,
}

/// Now on the clock since boot, which goes on while the machine sleeps.
fn boot_now() -> Boot {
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

/// "Timer 5 min", by what it was set to; under a minute, in seconds.
pub fn timer_name(set: Duration) -> String {
    let secs = set.as_secs_f64().ceil() as u64;
    let (minutes, seconds) = (secs / 60, secs % 60);
    match (minutes, seconds) {
        (0, _) => tr!("timer-seconds", seconds = seconds),
        (_, 0) => tr!("timer-minutes", minutes = minutes),
        _ => tr!(
            "timer-minutes-seconds",
            minutes = minutes,
            seconds = seconds
        ),
    }
}

impl Subline {
    /// The clocks now, as far on as tests moved the power policy's.
    pub fn countdowns_now(&self) -> Now {
        let ahead = self.power.ahead();
        Now {
            boot: Boot(boot_now().0 + ahead),
            wall: SystemTime::now() + ahead,
            at: Instant::now(),
        }
    }

    /// What was saved, read back; those that ran out in between ring now. A file that cannot
    /// be read is set aside, not written over.
    pub fn countdowns_start(&mut self) {
        let path = path();
        let text = match subline_config::file::read_or_empty(&path) {
            Ok(text) if text.is_empty() => return,
            Ok(text) => text,
            Err(err) => {
                tracing::warn!(%err, "countdowns not read");
                return;
            }
        };
        let now = self.countdowns_now();
        match subline_countdown::Countdowns::load(&text, now.boot, now.wall) {
            Ok(model) => self.countdowns.model = model,
            Err(err) => {
                let bad = path.with_extension("json.bad");
                tracing::warn!(%err, bad = %bad.display(), "countdowns not read, set aside");
                if let Err(err) = std::fs::rename(&path, &bad) {
                    tracing::warn!(%err, "countdowns not set aside");
                }
                return;
            }
        }
        self.countdowns_arm(now);
        self.countdowns_due(now);
        self.power_event(subline_power::Event::Tick);
    }

    /// From outside, as by a hand: it counts as the person being there, so a pause of the last
    /// running timer after a long idle does not put the machine to sleep at once.
    pub fn countdown_command(&mut self, command: CountdownCommand) -> Result<Option<u32>, String> {
        self.power_input();
        let now = self.countdowns_now();
        let model = &mut self.countdowns.model;
        let (done, why) = match command {
            CountdownCommand::Timer { ms } => {
                return match self.countdowns_timer(Duration::from_millis(ms), now) {
                    Some(id) => Ok(Some(id)),
                    None if ms == 0 => Err("a timer needs some time".into()),
                    None => Err(format!("{} timers at most", subline_countdown::TIMERS)),
                };
            }
            CountdownCommand::Pause(id) => {
                (model.pause(id, now.boot), format!("no running timer {id}"))
            }
            CountdownCommand::Resume(id) => {
                (model.resume(id, now.boot), format!("no paused timer {id}"))
            }
            CountdownCommand::Cancel(id) => (model.cancel(id), format!("no timer {id}")),
            CountdownCommand::StopwatchStart => (
                model.stopwatch_start(now.boot),
                "the stopwatch runs already".into(),
            ),
            CountdownCommand::StopwatchPause => (
                model.stopwatch_pause(now.boot),
                "the stopwatch does not run".into(),
            ),
            CountdownCommand::StopwatchReset => (model.stopwatch_reset(), "no stopwatch".into()),
        };
        if !done {
            return Err(why);
        }
        self.countdowns_changed(now);
        Ok(None)
    }

    /// A timer for `set` from `now`; none while there are as many as there may be.
    pub fn countdowns_timer(&mut self, set: Duration, now: Now) -> Option<u32> {
        let id = self.countdowns.model.start(set, now.boot)?;
        tracing::info!(id, secs = set.as_secs_f64(), "timer");
        self.countdowns_changed(now);
        Some(id)
    }

    /// Saved, the next end set on the loop, idle sleep held off or let be.
    fn countdowns_changed(&mut self, now: Now) {
        let text = self.countdowns.model.save(now.boot, now.wall);
        if let Err(err) = subline_config::file::write_atomic(&path(), &text) {
            tracing::warn!(%err, "countdowns not saved");
        }
        self.countdowns_arm(now);
        self.power_event(subline_power::Event::Tick);
        self.request_redraw();
    }

    /// The loop's clock stops while the machine sleeps (and tests move the policy's on), so
    /// the end is set again from the clock since boot, and those past ring now.
    pub fn countdowns_again(&mut self) {
        if let Some((_, token)) = self.countdowns.armed.take() {
            self.loop_handle.remove(token);
        }
        let now = self.countdowns_now();
        self.countdowns_arm(now);
        self.countdowns_due(now);
    }

    fn countdowns_arm(&mut self, now: Now) {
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
        let at = now.at + next.since(now.boot);
        match self
            .loop_handle
            .insert_source(Timer::from_deadline(at), |_, _, state| {
                state.countdowns.armed = None;
                let now = state.countdowns_now();
                state.countdowns_due(now);
                TimeoutAction::Drop
            }) {
            Ok(token) => self.countdowns.armed = Some((next, token)),
            Err(err) => tracing::warn!(%err, "timer not set"),
        }
    }

    /// Each timer that ran out rings: an alarm that stays, shown while quiet, with a button to
    /// start it again. Once for those ending together: a sound, the motors, the screen on.
    fn countdowns_due(&mut self, now: Now) {
        if self
            .countdowns
            .model
            .next_deadline()
            .is_none_or(|next| next > now.boot)
        {
            self.countdowns_arm(now);
            return;
        }
        // Woken while the timers still hold sleep off: with them gone the policy would see
        // the idle time before and sleep at once.
        self.power_event(subline_power::Event::Screen(true));
        for timer in self.countdowns.model.due(now.boot) {
            tracing::info!(id = timer.id, "timer done");
            self.countdowns_alarm(timer.set);
        }
        self.cue(crate::feedback::Cue::TimeUp);
        self.countdowns_changed(now);
    }

    fn countdowns_alarm(&mut self, set: Duration) {
        self.notes_alarm_asking(
            &tr!("timer-app"),
            &tr!("timer-done", name = timer_name(set)),
            "",
            vec![(set.as_millis().to_string(), tr!("timer-again"))],
            |s, key| {
                let Ok(ms) = key.parse() else {
                    return;
                };
                let set = Duration::from_millis(ms);
                let now = s.countdowns_now();
                if s.countdowns_timer(set, now).is_none() {
                    s.cue(crate::feedback::Cue::Refused);
                    s.countdowns_alarm(set);
                    s.notes_warn(
                        &tr!("timer-app"),
                        &tr!("timer-full", n = subline_countdown::TIMERS),
                        "",
                    );
                }
            },
        );
    }

    /// The timers, least left first, and the stopwatch, as the state lists them.
    pub fn countdowns_ongoing(&self) -> Vec<Ongoing> {
        let now = self.countdowns_now().boot;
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
