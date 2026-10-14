//! What a lock screen shows, apart from how: the clock, the battery, today's hours, which apps
//! have notifications (never what they say) and the unlock panel. Every style draws this.

use subline_i18n::tr;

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
    /// Today's events: minutes from midnight they start and end, all day or not.
    pub events: Vec<(u32, u32, bool)>,
    /// Each app's notifications: its name, how many, how many came while locked.
    pub notes: Vec<(String, usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hour {
    Free,
    Busy,
    Now,
}

#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub name: String,
    pub read: usize,
    pub new: usize,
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// "09:41".
    pub clock: String,
    /// "WED 14 OCT": the dot font has Latin capitals only.
    pub date: String,
    pub battery: Option<u8>,
    pub charging: bool,
    pub hours: [Hour; 24],
    /// When the next event today starts, "10:30".
    pub next: Option<String>,
    pub apps: Vec<App>,
    pub notes: usize,
    pub panel: Panel,
}

const WEEKDAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];

pub fn model(facts: &Facts, panel: Panel) -> Model {
    let now = facts.hour * 60 + facts.minute;
    let mut hours = [Hour::Free; 24];
    for &(start, end, all_day) in &facts.events {
        if all_day {
            continue;
        }
        let last = if end > start { (end - 1) / 60 } else { start / 60 };
        for h in start / 60..=last.min(23) {
            hours[h as usize] = Hour::Busy;
        }
    }
    hours[facts.hour.min(23) as usize] = Hour::Now;
    let next = facts.events.iter().filter(|(start, _, all_day)| !all_day && *start >= now).map(|(start, ..)| *start).min().map(|m| format!("{:02}:{:02}", m / 60, m % 60));
    let apps: Vec<App> = facts.notes.iter().map(|(name, count, new)| App { name: name.to_lowercase(), read: count - new.min(count), new: *new.min(count) }).collect();
    Model {
        clock: format!("{:02}:{:02}", facts.hour, facts.minute),
        date: format!("{} {} {}", WEEKDAYS[facts.weekday as usize % 7], facts.day, MONTHS[(facts.month.max(1) as usize - 1) % 12]),
        battery: facts.battery.map(|(p, _)| p.round().clamp(0.0, 100.0) as u8),
        charging: facts.battery.is_some_and(|(_, c)| c),
        hours,
        next,
        notes: apps.iter().map(|a| a.read + a.new).sum(),
        apps,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_lights_busy_hours_and_the_hour_now() {
        let facts = Facts {
            hour: 9,
            minute: 41,
            weekday: 3,
            day: 14,
            month: 10,
            battery: Some((80.4, false)),
            events: vec![(10 * 60 + 30, 11 * 60, false), (12 * 60, 13 * 60 + 30, false), (0, 24 * 60, true), (8 * 60, 9 * 60, false)],
            notes: vec![("Discord".into(), 2, 2), ("Files".into(), 1, 0)],
        };
        let m = model(&facts, Panel::default());
        assert_eq!((m.clock.as_str(), m.date.as_str()), ("09:41", "WED 14 OCT"));
        assert_eq!(m.battery, Some(80));
        let busy: Vec<usize> = (0..24).filter(|&h| m.hours[h] == Hour::Busy).collect();
        assert_eq!(busy, [8, 10, 12, 13], "an event ending on the hour leaves that hour free; all-day ones light none");
        assert_eq!(m.hours[9], Hour::Now);
        assert_eq!(m.next.as_deref(), Some("10:30"));
        assert_eq!(m.apps, [App { name: "discord".into(), read: 0, new: 2 }, App { name: "files".into(), read: 1, new: 0 }]);
        assert_eq!(m.notes, 3);
        let late = model(&Facts { hour: 23, minute: 5, ..facts }, Panel::default());
        assert_eq!(late.next, None, "nothing more today");
    }
}
