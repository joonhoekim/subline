//! Timers and one stopwatch, on the clock since boot. The caller says what is asked and when;
//! nothing here reads a clock or waits. The saved form alone is on the wall clock, so a restart
//! or a login later carries on where it was.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// How many timers there may be at once.
pub const TIMERS: usize = 8;

/// The longest a timer may be set to: 99:59:59.
pub const LONGEST: Duration = Duration::from_secs(99 * 3600 + 59 * 60 + 59);

/// What a timer does when it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ends {
    /// A sound and the motors.
    pub sound: bool,
    /// An alarm that stays, the screen turned on.
    pub notify: bool,
}

impl Default for Ends {
    fn default() -> Self {
        Self {
            sound: true,
            notify: true,
        }
    }
}

/// Why no timer was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Full,
    NoTime,
    /// Longer than `LONGEST`.
    TooLong,
}

/// A time on the clock since boot (`CLOCK_BOOTTIME`): it goes on while the machine sleeps and
/// stands still when the wall clock is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Boot(pub Duration);

impl Boot {
    /// How long after `earlier` this is; none before it.
    pub fn since(self, earlier: Boot) -> Duration {
        self.0.saturating_sub(earlier.0)
    }

    fn after(self, d: Duration) -> Boot {
        Boot(self.0 + d)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    Running { ends: Boot },
    Paused { left: Duration },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timer {
    pub id: u32,
    /// What it was set to.
    pub set: Duration,
    pub run: Run,
    pub ends: Ends,
}

impl Timer {
    pub fn left(&self, now: Boot) -> Duration {
        match self.run {
            Run::Running { ends } => ends.since(now),
            Run::Paused { left } => left,
        }
    }

    pub fn paused(&self) -> bool {
        match self.run {
            Run::Running { .. } => false,
            Run::Paused { .. } => true,
        }
    }

    fn ran_out(&self, now: Boot) -> bool {
        self.run_ends().is_some_and(|ends| ends <= now)
    }

    fn run_ends(&self) -> Option<Boot> {
        match self.run {
            Run::Running { ends } => Some(ends),
            Run::Paused { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopwatch {
    /// `banked`: what it had counted before it last started.
    Running {
        started: Boot,
        banked: Duration,
    },
    Paused {
        gone: Duration,
    },
}

impl Stopwatch {
    pub fn gone(&self, now: Boot) -> Duration {
        match *self {
            Self::Running { started, banked } => banked + now.since(started),
            Self::Paused { gone } => gone,
        }
    }

    pub fn paused(&self) -> bool {
        match self {
            Self::Running { .. } => false,
            Self::Paused { .. } => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Countdowns {
    timers: Vec<Timer>,
    stopwatch: Option<Stopwatch>,
    next: u32,
    /// What the timer tab offers for the next timer: the last chosen there.
    ends: Ends,
}

impl Default for Countdowns {
    fn default() -> Self {
        Self {
            timers: Vec::new(),
            stopwatch: None,
            next: 1,
            ends: Ends::default(),
        }
    }
}

impl Countdowns {
    /// A timer for `set` from `now` that does `ends` when it ends.
    pub fn start(&mut self, set: Duration, ends: Ends, now: Boot) -> Result<u32, Refused> {
        if set.is_zero() {
            return Err(Refused::NoTime);
        }
        if set > LONGEST {
            return Err(Refused::TooLong);
        }
        if self.full() {
            return Err(Refused::Full);
        }
        let id = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        self.timers.push(Timer {
            id,
            set,
            run: Run::Running {
                ends: now.after(set),
            },
            ends,
        });
        Ok(id)
    }

    /// Whether timer `id` was running.
    pub fn pause(&mut self, id: u32, now: Boot) -> bool {
        match self.timers.iter_mut().find(|t| t.id == id) {
            Some(t) if !t.paused() => {
                t.run = Run::Paused { left: t.left(now) };
                true
            }
            _ => false,
        }
    }

    /// Whether timer `id` was paused.
    pub fn resume(&mut self, id: u32, now: Boot) -> bool {
        match self.timers.iter_mut().find(|t| t.id == id) {
            Some(t) if t.paused() => {
                t.run = Run::Running {
                    ends: now.after(t.left(now)),
                };
                true
            }
            _ => false,
        }
    }

    /// Whether there was a timer `id`.
    pub fn cancel(&mut self, id: u32) -> bool {
        let before = self.timers.len();
        self.timers.retain(|t| t.id != id);
        self.timers.len() != before
    }

    pub fn timer(&self, id: u32) -> Option<&Timer> {
        self.timers.iter().find(|t| t.id == id)
    }

    /// The timers, the least left first; of two with as much, the one started first.
    pub fn timers(&self, now: Boot) -> Vec<&Timer> {
        let mut timers: Vec<&Timer> = self.timers.iter().collect();
        timers.sort_by_key(|t| (t.left(now), t.id));
        timers
    }

    pub fn full(&self) -> bool {
        self.timers.len() >= TIMERS
    }

    /// A timer counts down.
    pub fn running(&self) -> bool {
        self.timers.iter().any(|t| !t.paused())
    }

    /// The timers that ran out by `now`, left where they are.
    pub fn ending(&self, now: Boot) -> impl Iterator<Item = &Timer> {
        self.timers.iter().filter(move |t| t.ran_out(now))
    }

    /// The timers that ran out by `now`, the first to end first, taken away.
    pub fn due(&mut self, now: Boot) -> Vec<Timer> {
        let (mut due, left): (Vec<Timer>, Vec<Timer>) = std::mem::take(&mut self.timers)
            .into_iter()
            .partition(|t| t.ran_out(now));
        self.timers = left;
        due.sort_by_key(|t| (t.run_ends(), t.id));
        due
    }

    /// When the next running timer ends.
    pub fn next_deadline(&self) -> Option<Boot> {
        self.timers.iter().filter_map(Timer::run_ends).min()
    }

    pub fn stopwatch(&self) -> Option<Stopwatch> {
        self.stopwatch
    }

    /// From nothing, or on from where it was paused; whether it was not running.
    pub fn stopwatch_start(&mut self, now: Boot) -> bool {
        let banked = match self.stopwatch {
            Some(Stopwatch::Running { .. }) => return false,
            Some(Stopwatch::Paused { gone }) => gone,
            None => Duration::ZERO,
        };
        self.stopwatch = Some(Stopwatch::Running {
            started: now,
            banked,
        });
        true
    }

    /// Whether it was running.
    pub fn stopwatch_pause(&mut self, now: Boot) -> bool {
        match self.stopwatch {
            Some(s @ Stopwatch::Running { .. }) => {
                self.stopwatch = Some(Stopwatch::Paused { gone: s.gone(now) });
                true
            }
            Some(Stopwatch::Paused { .. }) | None => false,
        }
    }

    /// Back to nothing; whether there was a stopwatch.
    pub fn stopwatch_reset(&mut self) -> bool {
        self.stopwatch.take().is_some()
    }

    /// What the timer tab offers for the next timer.
    pub fn ends(&self) -> Ends {
        self.ends
    }

    /// Whether it was not offered already.
    pub fn choose(&mut self, ends: Ends) -> bool {
        std::mem::replace(&mut self.ends, ends) != ends
    }

    /// As it stands at `now`, which is `wall` on the wall clock.
    pub fn save(&self, now: Boot, wall: SystemTime) -> String {
        let wall = unix_ms(wall);
        let wall_of = |b: Boot| {
            if b >= now {
                wall.saturating_add(ms(b.since(now)))
            } else {
                wall.saturating_sub(ms(now.since(b)))
            }
        };
        let saved = Saved {
            timers: self
                .timers
                .iter()
                .map(|t| SavedTimer {
                    id: t.id,
                    set_ms: ms(t.set),
                    run: match t.run {
                        Run::Running { ends } => SavedRun::Running {
                            ends_ms: wall_of(ends),
                        },
                        Run::Paused { left } => SavedRun::Paused { left_ms: ms(left) },
                    },
                    ends: t.ends,
                })
                .collect(),
            stopwatch: self.stopwatch.map(|s| match s {
                Stopwatch::Running { started, banked } => SavedStopwatch::Running {
                    started_ms: wall_of(started),
                    banked_ms: ms(banked),
                },
                Stopwatch::Paused { gone } => SavedStopwatch::Paused { gone_ms: ms(gone) },
            }),
            next: self.next,
            ends: self.ends,
        };
        serde_json::to_string(&saved).expect("plain numbers serialize")
    }

    /// What `save` wrote, read at `now`, which is `wall` on the wall clock. A timer that ran
    /// out in between is due at once.
    pub fn load(text: &str, now: Boot, wall: SystemTime) -> Result<Self, serde_json::Error> {
        let saved: Saved = serde_json::from_str(text)?;
        let wall = unix_ms(wall);
        let mut timers: Vec<Timer> = Vec::new();
        for t in saved.timers {
            if timers.len() >= TIMERS || timers.iter().any(|o| o.id == t.id) {
                continue;
            }
            timers.push(Timer {
                id: t.id,
                set: from_ms(t.set_ms),
                run: match t.run {
                    SavedRun::Running { ends_ms } => Run::Running {
                        ends: now.after(from_ms(ends_ms.saturating_sub(wall))),
                    },
                    SavedRun::Paused { left_ms } => Run::Paused {
                        left: from_ms(left_ms),
                    },
                },
                ends: t.ends,
            });
        }
        let stopwatch = saved.stopwatch.map(|s| match s {
            SavedStopwatch::Running {
                started_ms,
                banked_ms,
            } => Stopwatch::Running {
                started: now,
                banked: from_ms(banked_ms.saturating_add(wall.saturating_sub(started_ms))),
            },
            SavedStopwatch::Paused { gone_ms } => Stopwatch::Paused {
                gone: from_ms(gone_ms),
            },
        });
        let next = timers
            .iter()
            .map(|t| t.id.wrapping_add(1))
            .chain([saved.next])
            .max()
            .unwrap_or(1)
            .max(1);
        Ok(Self {
            timers,
            stopwatch,
            next,
            ends: saved.ends,
        })
    }
}

fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn from_ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn unix_ms(wall: SystemTime) -> u64 {
    wall.duration_since(UNIX_EPOCH).map_or(0, ms)
}

/// Times on the wall clock are milliseconds since the epoch.
#[derive(Serialize, Deserialize)]
struct Saved {
    timers: Vec<SavedTimer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stopwatch: Option<SavedStopwatch>,
    next: u32,
    ends: Ends,
}

#[derive(Serialize, Deserialize)]
struct SavedTimer {
    id: u32,
    set_ms: u64,
    run: SavedRun,
    ends: Ends,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum SavedRun {
    Running { ends_ms: u64 },
    Paused { left_ms: u64 },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum SavedStopwatch {
    Running { started_ms: u64, banked_ms: u64 },
    Paused { gone_ms: u64 },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    fn at(secs: u64) -> Boot {
        Boot(s(secs))
    }

    #[test]
    fn a_timer_counts_down_pauses_and_goes_on() {
        let mut c = Countdowns::default();
        let id = c.start(s(60), Ends::default(), at(100)).unwrap();
        assert_eq!(c.timer(id).unwrap().left(at(130)), s(30));
        assert!(c.running());
        assert!(c.pause(id, at(130)));
        assert!(!c.pause(id, at(131)), "paused already");
        assert!(!c.running());
        assert_eq!(c.next_deadline(), None);
        assert_eq!(c.timer(id).unwrap().left(at(500)), s(30), "it stands still");
        assert!(c.resume(id, at(500)));
        assert_eq!(c.next_deadline(), Some(at(530)));
        assert!(c.due(at(529)).is_empty());
        assert_eq!(c.ending(at(530)).map(|t| t.id).collect::<Vec<_>>(), [id]);
        let due = c.due(at(530));
        assert_eq!(
            due.iter().map(|t| (t.id, t.set)).collect::<Vec<_>>(),
            [(id, s(60))]
        );
        assert!(c.timer(id).is_none(), "taken away");
        assert!(!c.running());
    }

    #[test]
    fn timers_are_listed_the_least_left_first_and_there_are_eight_at_most() {
        let mut c = Countdowns::default();
        let long = c.start(s(600), Ends::default(), at(0)).unwrap();
        let short = c.start(s(60), Ends::default(), at(0)).unwrap();
        let later = c.start(s(60), Ends::default(), at(10)).unwrap();
        let ids = |c: &Countdowns, now| c.timers(now).iter().map(|t| t.id).collect::<Vec<_>>();
        assert_eq!(ids(&c, at(0)), [short, later, long]);
        assert!(c.cancel(short));
        assert!(!c.cancel(short));
        assert_eq!(ids(&c, at(0)), [later, long]);
        assert_eq!(
            c.start(Duration::ZERO, Ends::default(), at(0)),
            Err(Refused::NoTime)
        );
        assert_eq!(
            c.start(LONGEST + s(1), Ends::default(), at(0)),
            Err(Refused::TooLong)
        );
        assert!(
            c.start(LONGEST, Ends::default(), at(0))
                .is_ok_and(|id| c.cancel(id))
        );
        while !c.full() {
            c.start(s(5), Ends::default(), at(0)).unwrap();
        }
        assert_eq!(c.timers(at(0)).len(), TIMERS);
        assert_eq!(c.start(s(5), Ends::default(), at(0)), Err(Refused::Full));
        let due = c.due(at(5));
        assert_eq!(due.len(), TIMERS - 2);
        assert_eq!(c.next_deadline(), Some(at(70)));
    }

    #[test]
    fn those_due_together_come_in_the_order_they_ended() {
        let mut c = Countdowns::default();
        let later = c.start(s(30), Ends::default(), at(0)).unwrap();
        let first = c.start(s(20), Ends::default(), at(0)).unwrap();
        let due = c.due(at(40));
        assert_eq!(due.iter().map(|t| t.id).collect::<Vec<_>>(), [first, later]);
    }

    #[test]
    fn the_stopwatch_starts_pauses_goes_on_and_resets() {
        let mut c = Countdowns::default();
        assert!(!c.stopwatch_pause(at(0)));
        assert!(c.stopwatch_start(at(10)));
        assert!(!c.stopwatch_start(at(11)), "running already");
        assert_eq!(c.stopwatch().unwrap().gone(at(15)), s(5));
        assert!(c.stopwatch_pause(at(15)));
        assert_eq!(c.stopwatch().unwrap().gone(at(100)), s(5));
        assert!(c.stopwatch_start(at(100)));
        assert_eq!(c.stopwatch().unwrap().gone(at(103)), s(8));
        assert!(!c.running(), "a stopwatch is no timer");
        assert!(c.stopwatch_reset());
        assert_eq!(c.stopwatch(), None);
        assert!(!c.stopwatch_reset());
    }

    #[test]
    fn saved_on_the_wall_clock_they_carry_on_after_a_reboot() {
        let wall = UNIX_EPOCH + s(1_800_000_000);
        let mut c = Countdowns::default();
        let short = c.start(s(60), Ends::default(), at(1000)).unwrap();
        let long = c.start(s(600), Ends::default(), at(1000)).unwrap();
        let quiet = Ends {
            sound: false,
            notify: true,
        };
        let held = c.start(s(300), quiet, at(1000)).unwrap();
        assert!(c.choose(Ends {
            sound: true,
            notify: false,
        }));
        c.pause(held, at(1100));
        c.stopwatch_start(at(1000));
        let text = c.save(at(1100), wall);

        // Two minutes later, on a machine that booted since.
        let back = Countdowns::load(&text, at(20), wall + s(120)).unwrap();
        assert_eq!(back.timer(long).unwrap().left(at(20)), s(380));
        assert_eq!(back.timer(held).unwrap().left(at(20)), s(200));
        assert_eq!(back.stopwatch().unwrap().gone(at(20)), s(220));
        assert_eq!(back.timer(held).unwrap().ends, quiet);
        assert_eq!(back.ends(), c.ends(), "the choice offered");
        let mut back = back;
        let due = back.due(at(20));
        assert_eq!(
            due.iter().map(|t| t.id).collect::<Vec<_>>(),
            [short],
            "the one that ran out while away is due at once"
        );
        let next = back.start(s(1), Ends::default(), at(20)).unwrap();
        assert!(next > held, "ids are not given again");
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let wall = UNIX_EPOCH + s(1_800_000_000);
        assert!(Countdowns::load("{", at(0), wall).is_err());
        let empty = Countdowns::default().save(at(0), wall);
        assert_eq!(
            Countdowns::load(&empty, at(0), wall).unwrap(),
            Countdowns::default()
        );
    }
}
