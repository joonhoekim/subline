//! What is under way, as the notifications panel's strip, the timer tab and the top bar's chip
//! show it: the rows, how their times read, and when what they read next changes.

use std::time::{Duration, Instant};

use subline_countdown::{Boot, Stopwatch, Timer};
use subline_i18n::tr;
use subline_ipc::OngoingKind;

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
    pub left: Duration,
    pub paused: bool,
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

/// The rows in the order they are pinned: the recording, the timers (least left first), the
/// stopwatch, the notifications telling their progress.
pub fn rows(
    recording: Option<Duration>,
    timers: &[&Timer],
    stopwatch: Option<Stopwatch>,
    now: Boot,
    progress: Vec<ProgressRow>,
) -> Vec<OngoingRow> {
    let recording = recording.map(|gone| OngoingRow::Recording { gone });
    let timers = timers.iter().map(|t| {
        OngoingRow::Timer(TimerRow {
            id: t.id,
            set: t.set,
            left: t.left(now),
            paused: t.paused(),
        })
    });
    let stopwatch = stopwatch.map(|s| OngoingRow::Stopwatch {
        gone: s.gone(now),
        paused: s.paused(),
    });
    recording
        .into_iter()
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
            OngoingRow::Timer(t) => t.paused,
            OngoingRow::Stopwatch { paused, .. } => *paused,
            OngoingRow::Recording { .. } | OngoingRow::Progress(_) => false,
        }
    }

    /// Its time or how far it is, as a row reads it: `tenths` of a second on the stopwatch.
    pub fn reading(&self, tenths: bool) -> String {
        match self {
            OngoingRow::Recording { gone } => clock(*gone),
            OngoingRow::Timer(t) => clock(up(t.left)),
            OngoingRow::Stopwatch { gone, .. } if tenths => tenths_clock(*gone),
            OngoingRow::Stopwatch { gone, .. } => clock(*gone),
            OngoingRow::Progress(p) => format!("{}%", p.percent),
        }
    }

    /// How long until what it reads changes (`tenths` on the stopwatch); never while it stands.
    pub fn changes_in(&self, tenths: bool) -> Option<Duration> {
        let second = Duration::from_secs(1);
        match *self {
            OngoingRow::Recording { gone } => Some(second - gone_into(gone, second)),
            OngoingRow::Timer(TimerRow {
                left,
                paused: false,
                ..
            }) => Some(match gone_into(left, second) {
                d if d.is_zero() => second,
                d => d,
            }),
            OngoingRow::Stopwatch {
                gone,
                paused: false,
            } => {
                let unit = if tenths {
                    Duration::from_millis(100)
                } else {
                    second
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
            OngoingRow::Timer(t) => up(t.left).as_secs(),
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
    rows: impl IntoIterator<Item = (&'a OngoingRow, bool)>,
    at: Instant,
) -> Option<Instant> {
    rows.into_iter()
        .filter_map(|(row, tenths)| row.changes_in(tenths))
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
            recording,
            &model.timers(boot),
            model.stopwatch(),
            boot,
            self.notes_progress(),
        )
    }

    /// While a time shows on a screen that is on and not locked (the strip of a panel out, the
    /// timer tab, its stopwatch in tenths), the frame after it next reads differently is asked
    /// for.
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
        let shown = rows
            .iter()
            .filter(|_| strip)
            .map(|r| (r, tab && matches!(r, OngoingRow::Stopwatch { .. })));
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
        OngoingRow::Timer(TimerRow {
            id: 1,
            set: Duration::from_secs(300),
            left: Duration::from_millis(left_ms),
            paused,
        })
    }

    #[test]
    fn times_read_short() {
        assert_eq!(clock(Duration::from_secs(83)), "1:23");
        assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(tenths_clock(Duration::from_millis(754_560)), "12:34.5");
        assert_eq!(tenths_clock(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(
            timer(4_200, false).reading(false),
            "0:05",
            "a timer rounds up"
        );
    }

    #[test]
    fn a_row_changes_when_its_second_turns() {
        assert_eq!(
            timer(4_200, false).changes_in(false),
            Some(Duration::from_millis(200))
        );
        assert_eq!(
            timer(4_000, false).changes_in(false),
            Some(Duration::from_secs(1))
        );
        assert_eq!(timer(4_200, true).changes_in(false), None, "paused");
        let watch = OngoingRow::Stopwatch {
            gone: Duration::from_millis(1_230),
            paused: false,
        };
        assert_eq!(watch.changes_in(false), Some(Duration::from_millis(770)));
        assert_eq!(watch.changes_in(true), Some(Duration::from_millis(70)));
        let recording = OngoingRow::Recording {
            gone: Duration::from_millis(2_250),
        };
        assert_eq!(
            recording.changes_in(false),
            Some(Duration::from_millis(750))
        );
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
