//! What a lock screen shows, apart from how: the clock and date, the battery and Wi-Fi, today's
//! hours and what is left of today, which apps have notifications (never what they say; the
//! title only when asked for), what plays, whose it is and the unlock panel. Every style draws
//! this. What today's events and the song are called is left out when `lock.titles` is off.

use subline_i18n::tr;

use crate::status::Glyph;

/// An event today, as the shell knows it.
#[derive(Debug, Clone, Default)]
pub struct Event {
    /// Minutes from midnight.
    pub start: u32,
    pub end: u32,
    pub all_day: bool,
    pub title: String,
    pub color: [u8; 4],
}

/// An app's notifications, as the shell knows them.
#[derive(Debug, Clone, Default)]
pub struct AppNotes {
    pub app: String,
    /// Its desktop entry, for its icon from the icon theme.
    pub desktop: Option<String>,
    pub count: usize,
    /// How many came while locked.
    pub new: usize,
    /// Seconds since the last came.
    pub ago: u64,
    /// When the last came, seconds since the epoch, where the date and time are told instead.
    pub came: Option<i64>,
    /// The last one's title; only gathered for a style that shows it, when asked to.
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Playing {
    pub title: String,
    pub artist: String,
    /// Seconds.
    pub position: u64,
    pub length: Option<u64>,
    pub playing: bool,
}

/// What the shell knows that a lock screen shows.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub hour: u32,
    pub minute: u32,
    /// 0 Sunday.
    pub weekday: u32,
    pub day: u32,
    pub month: u32,
    /// Percent, and whether it charges.
    pub battery: Option<(f64, bool)>,
    pub wifi: Option<Glyph>,
    pub events: Vec<Event>,
    pub notes: Vec<AppNotes>,
    pub media: Option<Playing>,
    /// The person's name, as the account gives it.
    pub user: String,
}

impl Facts {
    /// Without what the events and the song are called: when the events are, and that something
    /// plays, stay.
    pub fn untitled(mut self) -> Self {
        for event in &mut self.events {
            event.title.clear();
        }
        if let Some(media) = &mut self.media {
            media.title.clear();
            media.artist.clear();
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hour {
    Free,
    Busy,
    Now,
}

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    /// Lowercase, for the dot styles.
    pub name: String,
    /// As the app gives it.
    pub title: String,
    pub desktop: Option<String>,
    pub read: usize,
    pub new: usize,
    /// "2분", "지금".
    pub ago: String,
    pub summary: Option<String>,
}

/// An event left today.
#[derive(Debug, Clone, PartialEq)]
pub struct Agenda {
    /// "10:30".
    pub time: String,
    pub title: String,
    pub color: [u8; 4],
}

impl Agenda {
    /// "10:30 디자인 리뷰", or its time alone where it has no title to show.
    pub fn line(&self) -> String {
        if self.title.is_empty() {
            self.time.clone()
        } else {
            format!("{} {}", self.time, self.title)
        }
    }
}

/// The unlock panel's state as a style draws it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Panel {
    /// 0 the lock screen, 1 the panel up.
    pub reveal: f64,
    pub typed: usize,
    /// Sideways, as a share of a dot: the shake of a wrong password.
    pub shake: f64,
    /// Under the password: why it waits, or that it is checking.
    pub note: Option<String>,
    /// The top of the on-screen keyboard when it is up with the panel (logical y).
    pub keys_top: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// "09:41".
    pub clock: String,
    /// "WED 14 OCT": the dot font has Latin capitals only.
    pub date: String,
    /// "10월 14일 수요일".
    pub date_words: String,
    /// "수요일", "수", "10월 14일".
    pub weekday: String,
    pub weekday_short: String,
    pub month_day: String,
    pub battery: Option<u8>,
    pub charging: bool,
    pub wifi: Option<Glyph>,
    pub hours: [Hour; 24],
    /// When the next event today starts, "10:30".
    pub next: Option<String>,
    /// What is left of today, soonest first.
    pub agenda: Vec<Agenda>,
    pub apps: Vec<App>,
    pub notes: usize,
    pub media: Option<Playing>,
    pub user: String,
    pub panel: Panel,
}

impl Model {
    /// The battery at or under 15 %, not charging.
    pub fn battery_low(&self) -> bool {
        self.battery.is_some_and(|b| b <= 15 && !self.charging)
    }

    /// "Discord 2 · 파일 1".
    pub fn apps_line(&self) -> String {
        self.apps
            .iter()
            .map(|a| format!("{} {}", a.title, a.read + a.new))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// The first letter of the person's name.
    pub fn initial(&self) -> String {
        self.user
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default()
    }
}

const WEEKDAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
const MONTHS: [&str; 12] = [
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];

/// "FRI 23 OCT": the date the dot font can show; `weekday` from Sunday, `month` from 1.
pub fn short_date(weekday: u32, day: u32, month: u32) -> String {
    format!(
        "{} {} {}",
        WEEKDAYS[(weekday % 7) as usize],
        day,
        MONTHS[month.clamp(1, 12) as usize - 1]
    )
}

fn hm(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => tr!("lock-now"),
        60..3600 => tr!("lock-minutes", m = seconds / 60),
        _ => tr!("lock-hours", h = seconds / 3600),
    }
}

pub fn model(facts: &Facts, panel: Panel) -> Model {
    let now = facts.hour * 60 + facts.minute;
    let mut hours = [Hour::Free; 24];
    for e in facts.events.iter().filter(|e| !e.all_day) {
        let last = if e.end > e.start {
            (e.end - 1) / 60
        } else {
            e.start / 60
        };
        for h in e.start / 60..=last.min(23) {
            hours[h as usize] = Hour::Busy;
        }
    }
    hours[facts.hour.min(23) as usize] = Hour::Now;
    let next = facts
        .events
        .iter()
        .filter(|e| !e.all_day && e.start >= now)
        .map(|e| e.start)
        .min()
        .map(hm);
    let mut left: Vec<&Event> = facts
        .events
        .iter()
        .filter(|e| !e.all_day && e.end.max(e.start + 1) > now)
        .collect();
    left.sort_by_key(|e| e.start);
    let agenda = left
        .into_iter()
        .map(|e| Agenda {
            time: hm(e.start),
            title: e.title.clone(),
            color: e.color,
        })
        .collect();
    let apps: Vec<App> = facts
        .notes
        .iter()
        .map(|n| App {
            name: n.app.to_lowercase(),
            title: n.app.clone(),
            desktop: n.desktop.clone(),
            read: n.count - n.new.min(n.count),
            new: n.new.min(n.count),
            ago: n
                .came
                .map_or_else(|| ago(n.ago), subline_desktop::time::stamp_at),
            summary: n.summary.clone(),
        })
        .collect();
    let (weekday, month) = (facts.weekday % 7, facts.month.clamp(1, 12));
    Model {
        clock: hm(now),
        date: short_date(weekday, facts.day, month),
        date_words: subline_desktop::time::date_words(weekday, month, facts.day),
        weekday: subline_desktop::time::weekday_name(weekday),
        weekday_short: subline_desktop::time::weekday_short(weekday),
        month_day: subline_desktop::time::month_day(month, facts.day),
        battery: facts
            .battery
            .map(|(p, _)| p.round().clamp(0.0, 100.0) as u8),
        charging: facts.battery.is_some_and(|(_, c)| c),
        wifi: facts.wifi,
        hours,
        next,
        agenda,
        notes: apps.iter().map(|a| a.read + a.new).sum(),
        apps,
        media: facts.media.clone(),
        user: facts.user.clone(),
        panel,
    }
}

/// What waits, or checks, under the password.
pub fn panel_note(checking: bool, waiting: Option<u64>) -> Option<String> {
    match (waiting, checking) {
        (Some(s), _) => Some(tr!("lock-wait", seconds = s)),
        (None, true) => Some(tr!("lock-checking")),
        _ => None,
    }
}

/// "2:14".
pub fn minutes_seconds(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn event(start: u32, end: u32, all_day: bool, title: &str) -> Event {
        Event {
            start,
            end,
            all_day,
            title: title.into(),
            color: [46, 194, 126, 255],
        }
    }

    fn notes(app: &str, count: usize, new: usize) -> AppNotes {
        AppNotes {
            app: app.into(),
            count,
            new,
            ago: 120,
            ..AppNotes::default()
        }
    }

    /// The study's morning: 09:41 on a Wednesday, 80 %, three events left, Discord and Files.
    pub fn facts() -> Facts {
        Facts {
            hour: 9,
            minute: 41,
            weekday: 3,
            day: 14,
            month: 10,
            battery: Some((80.0, false)),
            wifi: None,
            events: vec![
                event(630, 660, false, "디자인 리뷰"),
                event(720, 780, false, "New York call"),
                event(1110, 1140, false, "저녁 약속"),
            ],
            notes: vec![notes("Discord", 2, 2), notes("Files", 1, 0)],
            media: Some(Playing {
                title: "Song Title".into(),
                artist: "Artist".into(),
                position: 134,
                length: Some(220),
                playing: true,
            }),
            user: "Joonhoe Kim".into(),
        }
    }

    #[test]
    fn today_lights_busy_hours_and_the_hour_now() {
        let facts = Facts {
            battery: Some((80.4, false)),
            events: vec![
                event(10 * 60 + 30, 11 * 60, false, "a"),
                event(12 * 60, 13 * 60 + 30, false, "b"),
                event(0, 24 * 60, true, "c"),
                event(8 * 60, 9 * 60, false, "d"),
            ],
            ..facts()
        };
        let m = model(&facts, Panel::default());
        assert_eq!((m.clock.as_str(), m.date.as_str()), ("09:41", "WED 14 OCT"));
        assert_eq!(m.battery, Some(80));
        let busy: Vec<usize> = (0..24).filter(|&h| m.hours[h] == Hour::Busy).collect();
        assert_eq!(
            busy,
            [8, 10, 12, 13],
            "an event ending on the hour leaves that hour free; all-day ones light none"
        );
        assert_eq!(m.hours[9], Hour::Now);
        assert_eq!(m.next.as_deref(), Some("10:30"));
        assert_eq!(
            m.agenda
                .iter()
                .map(|a| a.title.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"],
            "what is over and all day are not left"
        );
        assert_eq!(
            (
                m.apps[0].name.as_str(),
                m.apps[0].title.as_str(),
                m.apps[0].read,
                m.apps[0].new
            ),
            ("discord", "Discord", 0, 2)
        );
        assert_eq!((m.apps[1].read, m.apps[1].new), (1, 0));
        assert_eq!(m.notes, 3);
        assert_eq!(m.apps_line(), "Discord 2 · Files 1");
        assert_eq!(m.initial(), "J");
        let late = model(
            &Facts {
                hour: 23,
                minute: 5,
                ..facts
            },
            Panel::default(),
        );
        assert_eq!(late.next, None, "nothing more today");
    }

    #[test]
    fn the_date_in_words() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            let m = model(&facts(), Panel::default());
            assert_eq!(
                (
                    m.date_words.as_str(),
                    m.weekday.as_str(),
                    m.weekday_short.as_str(),
                    m.month_day.as_str()
                ),
                ("10월 14일 수요일", "수요일", "수", "10월 14일")
            );
            assert_eq!(m.apps[0].ago, "2분");
        });
    }
}
