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
use subline_countdown::{Boot, Ends, Refused};
use subline_i18n::tr;
use subline_ipc::CountdownCommand;

use crate::state::Subline;

#[derive(Default)]
pub struct Countdowns {
    pub model: subline_countdown::Countdowns,
    /// The loop's timer for the next end, and the end it was set for.
    armed: Option<(Boot, RegistrationToken)>,
    /// Timers that ended with neither a sound nor an alarm: their row says so for a while.
    pub ended: Vec<Ended>,
}

/// How long the row of a timer that ended quietly stays.
pub const ENDED_FOR: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy)]
pub struct Ended {
    pub id: u32,
    pub set: Duration,
    /// When its row goes.
    pub until: Boot,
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

/// "Timer 1 h 30 min", by what it was set to: the units that are not zero.
pub fn timer_name(set: Duration) -> String {
    let secs = set.as_secs_f64().ceil() as u64;
    let (hours, minutes, seconds) = (secs / 3600, secs / 60 % 60, secs % 60);
    let units = [
        (hours, tr!("timer-hours", n = hours)),
        (minutes, tr!("timer-minutes", n = minutes)),
        (seconds, tr!("timer-seconds", n = seconds)),
    ];
    let time = units
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(_, unit)| unit)
        .collect::<Vec<_>>()
        .join(" ");
    tr!("timer-name", time = time)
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
            CountdownCommand::Timer { ms, sound, notify } => {
                let ends = Ends { sound, notify };
                return match self.countdowns_timer(Duration::from_millis(ms), ends, now) {
                    Ok(id) => Ok(Some(id)),
                    Err(Refused::NoTime) => Err("a timer needs some time".into()),
                    Err(Refused::TooLong) => Err("a timer is 99:59:59 at most".into()),
                    Err(Refused::Full) => {
                        Err(format!("{} timers at most", subline_countdown::TIMERS))
                    }
                };
            }
            CountdownCommand::Ends { sound, notify } => {
                if model.choose(Ends { sound, notify }) {
                    self.countdowns_changed(now);
                }
                return Ok(None);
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

    /// A timer for `set` from `now` that does `ends` when it ends.
    pub fn countdowns_timer(
        &mut self,
        set: Duration,
        ends: Ends,
        now: Now,
    ) -> Result<u32, Refused> {
        let id = self.countdowns.model.start(set, ends, now.boot)?;
        tracing::info!(id, secs = set.as_secs_f64(), ?ends, "timer");
        self.countdowns_changed(now);
        Ok(id)
    }

    /// Saved, the next end set on the loop, idle sleep held off or let be.
    fn countdowns_changed(&mut self, now: Now) {
        self.countdowns.ended.retain(|e| e.until > now.boot);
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

    /// Each timer that ran out does what it was set to: an alarm that stays, shown while quiet,
    /// with a button to start it again, the screen on; once for those ending together, a sound
    /// and the motors. One that does neither says so in its row for a while.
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
        let alerts = self
            .countdowns
            .model
            .ending(now.boot)
            .any(|t| t.ends.notify);
        if alerts {
            // Woken while the timers still hold sleep off: with them gone the policy would see
            // the idle time before and sleep at once.
            self.power_event(subline_power::Event::Screen(true));
        }
        let due = self.countdowns.model.due(now.boot);
        for timer in &due {
            tracing::info!(id = timer.id, ends = ?timer.ends, "timer done");
            if timer.ends.notify {
                self.countdowns_alarm(timer.set, timer.ends);
            }
            if !timer.ends.notify && !timer.ends.sound {
                self.countdowns.ended.push(Ended {
                    id: timer.id,
                    set: timer.set,
                    until: Boot(now.boot.0 + ENDED_FOR),
                });
            }
        }
        if due.iter().any(|t| t.ends.sound) {
            self.cue(crate::feedback::Cue::TimeUp);
        }
        self.countdowns_changed(now);
    }

    /// The alarm of a timer that alerts as it ends; "again" starts it over, as it was.
    fn countdowns_alarm(&mut self, set: Duration, ends: Ends) {
        // The answer is a plain fn: what it was set to rides in the button's key.
        let key = format!("{} {}", set.as_millis(), ends.sound);
        self.notes_alarm_asking(
            &tr!("timer-app"),
            &tr!("timer-done", name = timer_name(set)),
            "",
            vec![(key, tr!("timer-again"))],
            |s, key| {
                let mut words = key.split(' ');
                let (Some(Ok(ms)), Some(Ok(sound))) = (
                    words.next().map(str::parse::<u64>),
                    words.next().map(str::parse::<bool>),
                ) else {
                    return;
                };
                let set = Duration::from_millis(ms);
                let ends = Ends {
                    sound,
                    notify: true,
                };
                let now = s.countdowns_now();
                if s.countdowns_timer(set, ends, now).is_err() {
                    s.cue(crate::feedback::Cue::Refused);
                    s.countdowns_alarm(set, ends);
                    s.notes_warn(
                        &tr!("timer-app"),
                        &tr!("timer-full", n = subline_countdown::TIMERS),
                        "",
                    );
                }
            },
        );
    }

    /// The clock since boot at `at`, a frame's time, as far on as tests moved it.
    pub fn countdowns_boot_at(&self, at: Instant) -> Boot {
        let now = self.countdowns_now();
        match at.checked_duration_since(now.at) {
            Some(later) => Boot(now.boot.0 + later),
            None => Boot(now.boot.0.saturating_sub(now.at - at)),
        }
    }
}
