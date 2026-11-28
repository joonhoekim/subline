//! What is under way, as the notifications panel's strip, the timer tab and the top bar's chip
//! show it: the rows, how their times read, and when what they read next changes.

use std::time::{Duration, Instant};

use subline_countdown::{Boot, Stopwatch, Timer};

use crate::countdowns::Ended;
use subline_i18n::tr;
use subline_ipc::OngoingKind;

/// How finely a stopwatch reads: the timer tab shows its tenths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fine {
    Seconds,
    Tenths,
}

/// One thing under way.
#[derive(Debug, Clone, PartialEq)]
pub enum OngoingRow {
    Recording { gone: Duration },
    Timer(TimerRow),
    Stopwatch { gone: Duration, paused: bool },
    Progress(ProgressRow),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimerRow {
    pub id: u32,
    pub set: Duration,
    pub run: TimerRun,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimerRun {
    Running {
        left: Duration,
    },
    Paused {
        left: Duration,
    },
    /// It ended with neither a sound nor an alarm; the row goes after `stays`.
    Ended {
        stays: Duration,
    },
}

impl TimerRow {
    pub fn left(&self) -> Duration {
        match self.run {
            TimerRun::Running { left } | TimerRun::Paused { left } => left,
            TimerRun::Ended { .. } => Duration::ZERO,
        }
    }
}

/// A notification telling how far something is.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressRow {
    pub id: u32,
    /// The app, to find its icon by.
    pub app: Option<String>,
    pub summary: String,
    /// The body's first line.
    pub line: String,
    pub percent: u8,
    /// Its first button: the key, the label.
    pub action: Option<(String, String)>,
}

/// What is under way to make rows of.
pub struct Underway<'a> {
    pub recording: Option<Duration>,
    pub timers: &'a [&'a Timer],
    /// Those that ended quietly, their rows still in sight.
    pub ended: &'a [Ended],
    pub stopwatch: Option<Stopwatch>,
    pub progress: Vec<ProgressRow>,
}

/// The rows in the order they are pinned: the recording, the timers ended quietly, those
/// running (least left first), the stopwatch, the notifications telling their progress.
pub fn rows(underway: Underway, now: Boot) -> Vec<OngoingRow> {
    let Underway {
        recording,
        timers,
        ended,
        stopwatch,
        progress,
    } = underway;
    let recording = recording.map(|gone| OngoingRow::Recording { gone });
    let ended = ended.iter().filter(|e| e.until > now).map(|e| {
        OngoingRow::Timer(TimerRow {
            id: e.id,
            set: e.set,
            run: TimerRun::Ended {
                stays: e.until.since(now),
            },
        })
    });
    let timers = timers.iter().map(|t| {
        let left = t.left(now);
        OngoingRow::Timer(TimerRow {
            id: t.id,
            set: t.set,
            run: if t.paused() {
                TimerRun::Paused { left }
            } else {
                TimerRun::Running { left }
            },
        })
    });
    let stopwatch = stopwatch.map(|s| OngoingRow::Stopwatch {
        gone: s.gone(now),
        paused: s.paused(),
    });
    recording
        .into_iter()
        .chain(ended)
        .chain(timers)
        .chain(stopwatch)
        .chain(progress.into_iter().map(OngoingRow::Progress))
        .collect()
}

impl OngoingRow {
    pub fn kind(&self) -> OngoingKind {
        match self {
            OngoingRow::Recording { .. } => OngoingKind::Recording,
            OngoingRow::Timer(_) => OngoingKind::Timer,
            OngoingRow::Stopwatch { .. } => OngoingKind::Stopwatch,
            OngoingRow::Progress(_) => OngoingKind::Progress,
        }
    }

    /// The timer's or the notification's; 0 for the recording and the stopwatch.
    pub fn id(&self) -> u32 {
        match self {
            OngoingRow::Timer(t) => t.id,
            OngoingRow::Progress(p) => p.id,
            OngoingRow::Recording { .. } | OngoingRow::Stopwatch { .. } => 0,
        }
    }

    /// A timer or the stopwatch: what the timer tab shows too.
    pub fn counts(&self) -> bool {
        match self {
            OngoingRow::Timer(_) | OngoingRow::Stopwatch { .. } => true,
            OngoingRow::Recording { .. } | OngoingRow::Progress(_) => false,
        }
    }

    /// What it says it is.
    pub fn name(&self) -> String {
        match self {
            OngoingRow::Recording { .. } => tr!("screencast-app"),
            OngoingRow::Timer(t) => crate::countdowns::timer_name(t.set),
            OngoingRow::Stopwatch { .. } => tr!("stopwatch"),
            OngoingRow::Progress(p) => p.summary.clone(),
        }
    }

    pub fn paused(&self) -> bool {
        match self {
            OngoingRow::Timer(t) => match t.run {
                TimerRun::Paused { .. } => true,
                TimerRun::Running { .. } | TimerRun::Ended { .. } => false,
            },
            OngoingRow::Stopwatch { paused, .. } => *paused,
            OngoingRow::Recording { .. } | OngoingRow::Progress(_) => false,
        }
    }

    /// Its time or how far it is, as a row reads it, the stopwatch as `fine` as asked.
    pub fn reading(&self, fine: Fine) -> String {
        match self {
            OngoingRow::Recording { gone } => clock(*gone),
            OngoingRow::Timer(TimerRow {
                run: TimerRun::Ended { .. },
                ..
            }) => tr!("timer-ended"),
            OngoingRow::Timer(t) => clock(up(t.left())),
            OngoingRow::Stopwatch { gone, .. } if fine == Fine::Tenths => tenths_clock(*gone),
            OngoingRow::Stopwatch { gone, .. } => clock(*gone),
            OngoingRow::Progress(p) => format!("{}%", p.percent),
        }
    }

    /// How long until what it reads changes (`tenths` on the stopwatch); never while it stands.
    pub fn changes_in(&self, fine: Fine) -> Option<Duration> {
        let second = Duration::from_secs(1);
        match *self {
            OngoingRow::Recording { gone } => Some(second - gone_into(gone, second)),
            OngoingRow::Timer(TimerRow {
                run: TimerRun::Running { left },
                ..
            }) => Some(match gone_into(left, second) {
                d if d.is_zero() => second,
                d => d,
            }),
            OngoingRow::Timer(TimerRow {
                run: TimerRun::Ended { stays },
                ..
            }) => Some(stays),
            OngoingRow::Stopwatch {
                gone,
                paused: false,
            } => {
                let unit = match fine {
                    Fine::Tenths => Duration::from_millis(100),
                    Fine::Seconds => second,
                };
                Some(unit - gone_into(gone, unit))
            }
            OngoingRow::Timer(_) | OngoingRow::Stopwatch { .. } | OngoingRow::Progress(_) => None,
        }
    }

    /// As the state lists it.
    pub fn state(&self) -> subline_ipc::Ongoing {
        let value = match self {
            OngoingRow::Recording { gone } | OngoingRow::Stopwatch { gone, .. } => gone.as_secs(),
            OngoingRow::Timer(t) => up(t.left()).as_secs(),
            OngoingRow::Progress(p) => u64::from(p.percent),
        };
        subline_ipc::Ongoing {
            kind: self.kind(),
            id: self.id(),
            text: self.name(),
            value,
            paused: self.paused(),
        }
    }

    /// What the top bar's chip reads: short, past an hour in minutes.
    pub fn short(&self) -> String {
        let time = |d: Duration| {
            if d >= Duration::from_secs(3600) {
                tr!(
                    "ongoing-minutes",
                    minutes = (d.as_secs() / 60).min(CHIP_MINUTES)
                )
            } else {
                clock(d)
            }
        };
        match self {
            OngoingRow::Recording { gone } | OngoingRow::Stopwatch { gone, .. } => time(*gone),
            OngoingRow::Timer(TimerRow {
                run: TimerRun::Ended { .. },
                ..
            }) => tr!("timer-ended"),
            OngoingRow::Timer(t) => time(up(t.left())),
            OngoingRow::Progress(p) => format!("{}%", p.percent),
        }
    }
}

/// The most minutes the chip reads, and so what its width is kept for.
const CHIP_MINUTES: u64 = 999;

/// What the chip may read at its widest: its width is kept for that as the time goes.
pub fn chip_widest() -> [String; 3] {
    [
        "00:00".into(),
        "100%".into(),
        tr!("ongoing-minutes", minutes = CHIP_MINUTES),
    ]
}

/// What the top bar's chip shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Chip {
    pub mark: ChipMark,
    pub text: String,
    /// How many more are under way, the recording left out.
    pub more: usize,
}

/// The chip's small picture.
#[derive(Debug, Clone, PartialEq)]
pub enum ChipMark {
    Timer,
    Stopwatch,
    /// The app telling its progress.
    App(Option<String>),
}

/// The first row the chip shows: the recording is left out, the top bar marks it already.
fn chip_row(rows: &[OngoingRow]) -> Option<&OngoingRow> {
    rows.iter()
        .find(|r| !matches!(r, OngoingRow::Recording { .. }))
}

/// The chip for `rows`.
pub fn chip(rows: &[OngoingRow]) -> Option<Chip> {
    let first = chip_row(rows)?;
    let mark = match first {
        OngoingRow::Timer(_) | OngoingRow::Recording { .. } => ChipMark::Timer,
        OngoingRow::Stopwatch { .. } => ChipMark::Stopwatch,
        OngoingRow::Progress(p) => ChipMark::App(p.app.clone()),
    };
    let all = rows
        .iter()
        .filter(|r| !matches!(r, OngoingRow::Recording { .. }))
        .count();
    Some(Chip {
        mark,
        text: first.short(),
        more: all - 1,
    })
}

/// Up to the next whole second: a timer at 4.2 s left reads 0:05.
fn up(d: Duration) -> Duration {
    Duration::from_secs(d.as_secs_f64().ceil() as u64)
}

fn gone_into(d: Duration, unit: Duration) -> Duration {
    Duration::from_nanos((d.as_nanos() % unit.as_nanos()) as u64)
}

/// `1:23`, past an hour `1:02:03`.
pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// `12:34.5`, past an hour `1:02:03`.
pub fn tenths_clock(d: Duration) -> String {
    if d >= Duration::from_secs(3600) {
        return clock(d);
    }
    format!("{}.{}", clock(d), d.subsec_millis() / 100)
}

/// When the rows read differently next, past `at`, and redraws then: the earliest change among
/// `rows`.
pub fn next_change<'a>(
    rows: impl IntoIterator<Item = (&'a OngoingRow, Fine)>,
    at: Instant,
) -> Option<Instant> {
    rows.into_iter()
        .filter_map(|(row, fine)| row.changes_in(fine))
        .min()
        .map(|d| at + d)
}

/// The next wake asked for, so a frame does not ask for another before it.
#[derive(Debug, Default)]
pub struct Wake(pub Option<Instant>);

impl Wake {
    /// Whether `next` should be asked for: none is set, or the one set is past or later.
    pub fn due(&mut self, next: Instant, now: Instant) -> bool {
        if self.0.is_some_and(|at| at > now && at <= next) {
            return false;
        }
        self.0 = Some(next);
        true
    }
}

impl crate::state::Subline {
    /// What is under way as it stands at `at`, a frame's time.
    pub fn ongoing_rows(&self, at: Instant) -> Vec<OngoingRow> {
        let recording = self
            .screencast
            .since()
            .map(|since| since.map_or(Duration::ZERO, |s| at.saturating_duration_since(s)));
        let boot = self.countdowns_boot_at(at);
        let model = &self.countdowns.model;
        rows(
            Underway {
                recording,
                timers: &model.timers(boot),
                ended: &self.countdowns.ended,
                stopwatch: model.stopwatch(),
                progress: self.notes_progress(),
            },
            boot,
        )
    }

    /// While a time shows on a screen that is on and not locked (the strip of a panel out, the
    /// timer tab, its stopwatch in tenths, the top bar's chip), the frame after it next reads
    /// differently is asked for.
    pub fn ongoing_tick(&mut self, now: Instant) {
        if self.power.display_off || self.lock.locked() {
            return;
        }
        let rows = self.ongoing_rows(now);
        let tabs = self.panel_tabs(crate::panel::PanelKind::Notifications);
        let strip = self
            .panels()
            .any(|p| p.shown(crate::panel::PanelKind::Notifications));
        let tab = self
            .panels()
            .any(|p| p.sees_page(&tabs, crate::panel::PageId::Timer, now));
        let chip = chip_row(&rows).filter(|_| self.top_bar_ongoing_shown());
        let shown = rows
            .iter()
            .filter(|_| strip)
            .map(|r| {
                let fine = if tab && matches!(r, OngoingRow::Stopwatch { .. }) {
                    Fine::Tenths
                } else {
                    Fine::Seconds
                };
                (r, fine)
            })
            .chain(chip.map(|r| (r, Fine::Seconds)));
        if let Some(next) = next_change(shown, now)
            && self.ongoing_wake.due(next, now)
        {
            self.wake_at(next + Duration::from_millis(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timer(left_ms: u64, paused: bool) -> OngoingRow {
        let left = Duration::from_millis(left_ms);
        OngoingRow::Timer(TimerRow {
            id: 1,
            set: Duration::from_secs(300),
            run: if paused {
                TimerRun::Paused { left }
            } else {
                TimerRun::Running { left }
            },
        })
    }

    #[test]
    fn times_read_short() {
        assert_eq!(clock(Duration::from_secs(83)), "1:23");
        assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(tenths_clock(Duration::from_millis(754_560)), "12:34.5");
        assert_eq!(tenths_clock(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(
            timer(4_200, false).reading(Fine::Seconds),
            "0:05",
            "a timer rounds up"
        );
        assert!(
            timer(3_900_000, false).short().starts_with("65"),
            "past an hour, minutes"
        );
        assert_eq!(timer(191_000, false).short(), "3:11");
    }

    #[test]
    fn a_row_changes_when_its_second_turns() {
        assert_eq!(
            timer(4_200, false).changes_in(Fine::Seconds),
            Some(Duration::from_millis(200))
        );
        assert_eq!(
            timer(4_000, false).changes_in(Fine::Seconds),
            Some(Duration::from_secs(1))
        );
        assert_eq!(timer(4_200, true).changes_in(Fine::Seconds), None, "paused");
        let watch = OngoingRow::Stopwatch {
            gone: Duration::from_millis(1_230),
            paused: false,
        };
        assert_eq!(
            watch.changes_in(Fine::Seconds),
            Some(Duration::from_millis(770))
        );
        assert_eq!(
            watch.changes_in(Fine::Tenths),
            Some(Duration::from_millis(70))
        );
        let recording = OngoingRow::Recording {
            gone: Duration::from_millis(2_250),
        };
        assert_eq!(
            recording.changes_in(Fine::Seconds),
            Some(Duration::from_millis(750))
        );
    }

    #[test]
    fn the_chip_leaves_the_recording_out() {
        let rows = [
            OngoingRow::Recording {
                gone: Duration::ZERO,
            },
            timer(1_000, false),
            OngoingRow::Stopwatch {
                gone: Duration::ZERO,
                paused: true,
            },
        ];
        let chip = chip(&rows).unwrap();
        assert_eq!(
            (chip.mark, chip.text.as_str(), chip.more),
            (ChipMark::Timer, "0:01", 1)
        );
        assert!(super::chip(&rows[..1]).is_none());
    }

    #[test]
    fn a_wake_is_asked_for_once() {
        let now = Instant::now();
        let mut wake = Wake::default();
        let next = now + Duration::from_millis(300);
        assert!(wake.due(next, now));
        assert!(
            !wake.due(next + Duration::from_millis(10), now),
            "one set before it"
        );
        assert!(wake.due(now + Duration::from_millis(100), now), "sooner");
        assert!(wake.due(next, next), "once past");
    }
}
