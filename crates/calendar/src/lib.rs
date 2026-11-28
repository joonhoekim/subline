//! Calendars read from a vdir (one directory per calendar, one iCalendar file per event, as
//! vdirsyncer and khal keep them), their events laid out on the device's clock, and the month
//! grid they are shown on. Nothing here writes.

pub mod ics;
pub mod zones;

use std::{
    collections::BTreeMap,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
pub use rrule::Tz;

/// The weeks a month is shown in, whatever the month: its height stays.
pub const WEEKS: usize = 6;

/// The day the month grid of `year`-`month` starts on: the Sunday on or before the first.
pub fn grid_start(year: i32, month: u32) -> NaiveDate {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default();
    first - Duration::days(first.weekday().num_days_from_sunday() as i64)
}

/// `months` on from `year`-`month`.
pub fn add_months(year: i32, month: u32, months: i32) -> (i32, u32) {
    let n = year * 12 + month as i32 - 1 + months;
    (n.div_euclid(12), n.rem_euclid(12) as u32 + 1)
}

/// The colours calendars without one of their own take, in turn.
const PALETTE: [[u8; 3]; 8] = [
    [53, 132, 228],
    [46, 194, 126],
    [245, 194, 17],
    [255, 120, 0],
    [224, 27, 36],
    [145, 65, 172],
    [152, 106, 68],
    [33, 144, 164],
];

/// `#rrggbb` or `#rrggbbaa`.
pub fn color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 && hex.len() != 8 {
        return None;
    }
    let at = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    pub name: String,
    pub color: [u8; 3],
}

/// An event where it falls on the device's clock. All day, it runs from midnight to the
/// midnight after its last day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    /// Of the calendars, in the order they are listed.
    pub calendar: usize,
    pub title: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
}

impl Occurrence {
    /// Some of it is on `day`; one without length is on the day it starts.
    pub fn on(&self, day: NaiveDate) -> bool {
        let (from, to) = (
            day.and_time(NaiveTime::MIN),
            (day + Duration::days(1)).and_time(NaiveTime::MIN),
        );
        self.start < to && (self.end > from || (self.end == self.start && self.start >= from))
    }
}

/// What a file is now: a change of any of these is a change of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
    inode: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            modified: meta.modified().ok(),
            len: meta.len(),
            inode: meta.ino(),
        })
    }
}

#[derive(Debug)]
struct File {
    stamp: Stamp,
    events: Vec<ics::Event>,
}

#[derive(Debug)]
struct Dir {
    path: PathBuf,
    calendar: Calendar,
    files: BTreeMap<PathBuf, File>,
}

/// The calendars under some roots, each file read once and again only when it changes.
#[derive(Debug, Default)]
pub struct Vdir {
    roots: Vec<PathBuf>,
    dirs: Vec<Dir>,
}

fn sorted(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
        })
        .collect();
    paths.sort();
    paths
}

fn first_line(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

impl Vdir {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            dirs: Vec::new(),
        }
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub fn calendars(&self) -> Vec<Calendar> {
        self.dirs.iter().map(|d| d.calendar.clone()).collect()
    }

    /// Looks at every file and reads those new or changed since. Whether anything changed.
    pub fn scan(&mut self) -> bool {
        let mut old: Vec<Dir> = std::mem::take(&mut self.dirs);
        let mut changed = false;
        let paths: Vec<PathBuf> = self
            .roots
            .iter()
            .flat_map(|r| sorted(r))
            .filter(|p| p.is_dir())
            .collect();
        for (i, path) in paths.into_iter().enumerate() {
            let fallback = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            let calendar = Calendar {
                name: first_line(&path.join("displayname")).unwrap_or(fallback),
                color: first_line(&path.join("color"))
                    .and_then(|c| color(&c))
                    .unwrap_or(PALETTE[i % PALETTE.len()]),
            };
            let (mut kept, was) = match old.iter().position(|d| d.path == path) {
                Some(i) => {
                    let d = old.swap_remove(i);
                    (d.files, Some(d.calendar))
                }
                None => (BTreeMap::new(), None),
            };
            changed |= was.as_ref() != Some(&calendar);
            let mut files = BTreeMap::new();
            for file in sorted(&path)
                .into_iter()
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ics")))
            {
                let Some(stamp) = Stamp::of(&file) else {
                    continue;
                };
                match kept.remove(&file) {
                    Some(f) if f.stamp == stamp => {
                        files.insert(file, f);
                    }
                    _ => {
                        changed = true;
                        let events = match std::fs::read_to_string(&file)
                            .map_err(|e| e.to_string())
                            .and_then(|t| ics::parse(&t))
                        {
                            Ok(events) => events,
                            Err(err) => {
                                tracing::debug!(file = %file.display(), %err, "an event file not read");
                                Vec::new()
                            }
                        };
                        files.insert(file, File { stamp, events });
                    }
                }
            }
            changed |= !kept.is_empty();
            self.dirs.push(Dir {
                path,
                calendar,
                files,
            });
        }
        changed |= !old.is_empty();
        changed
    }

    /// Every occurrence that is on some day of `from..to`, on the device's clock in `zone`;
    /// sorted by start, all-day first.
    pub fn occurrences(&self, from: NaiveDate, to: NaiveDate, zone: Tz) -> Vec<Occurrence> {
        let (from, to) = (from.and_time(NaiveTime::MIN), to.and_time(NaiveTime::MIN));
        let mut out = Vec::new();
        for (c, dir) in self.dirs.iter().enumerate() {
            for file in dir.files.values() {
                for (i, span) in ics::occurrences(&file.events, from, to, zone) {
                    out.push(Occurrence {
                        calendar: c,
                        title: file.events[i].title.clone(),
                        start: span.start,
                        end: span.end,
                        all_day: span.all_day,
                    });
                }
            }
        }
        out.sort_by(|a, b| (a.start, !a.all_day, &a.title).cmp(&(b.start, !b.all_day, &b.title)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn months_are_shown_from_their_first_sunday() {
        assert_eq!(
            grid_start(2026, 10),
            day(2026, 9, 27),
            "October 2026 starts on a Thursday"
        );
        assert_eq!(
            grid_start(2026, 11),
            day(2026, 11, 1),
            "and November on a Sunday"
        );
        assert_eq!(add_months(2026, 12, 1), (2027, 1));
        assert_eq!(add_months(2026, 1, -1), (2025, 12));
        assert_eq!(add_months(2026, 10, -22), (2024, 12));
        assert_eq!(color("#62a0ea"), Some([0x62, 0xa0, 0xea]));
        assert_eq!(color("#62A0EAFF\n"), Some([0x62, 0xa0, 0xea]));
        assert_eq!(color("blue"), None);
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn event(uid: &str, summary: &str, start: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{summary}\r\nDTSTART:{start}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    #[test]
    fn a_vdir_is_read_once_and_again_where_it_changed() {
        let root = std::env::temp_dir().join(format!("subline-vdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        write(
            &root.join("work/a.ics"),
            &event("a", "Review", "20261014T100000Z"),
        );
        write(&root.join("work/displayname"), "Work\n");
        write(&root.join("work/color"), "#ff0000\n");
        write(
            &root.join("home/b.ics"),
            &event("b", "Dinner", "20261014T190000Z"),
        );
        write(
            &root.join("home/broken.ics"),
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n",
        );
        write(&root.join("home/notes.txt"), "not an event");
        let mut vdir = Vdir::new(vec![root.clone(), root.join("missing")]);
        assert!(vdir.scan());
        assert_eq!(
            vdir.calendars(),
            [
                Calendar {
                    name: "home".into(),
                    color: PALETTE[0]
                },
                Calendar {
                    name: "Work".into(),
                    color: [255, 0, 0]
                }
            ]
        );
        let today = |v: &Vdir| {
            v.occurrences(day(2026, 10, 14), day(2026, 10, 15), Tz::UTC)
                .into_iter()
                .map(|o| (o.calendar, o.title))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            today(&vdir),
            [(1, "Review".to_owned()), (0, "Dinner".to_owned())]
        );
        assert!(!vdir.scan(), "nothing changed");

        write(
            &root.join("home/b.ics"),
            &event("b", "Late dinner", "20261014T200000Z"),
        );
        std::fs::remove_file(root.join("work/a.ics")).unwrap();
        assert!(vdir.scan());
        assert_eq!(today(&vdir), [(0, "Late dinner".to_owned())]);
        std::fs::remove_dir_all(root.join("work")).unwrap();
        assert!(vdir.scan(), "a calendar gone");
        assert_eq!(vdir.calendars().len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
        assert!(vdir.scan());
        assert!(vdir.calendars().is_empty());
    }

    #[test]
    fn an_occurrence_is_on_the_days_it_touches() {
        let at = |d: u32, h: u32| day(2026, 10, d).and_hms_opt(h, 0, 0).unwrap();
        let o = |start, end, all_day| Occurrence {
            calendar: 0,
            title: String::new(),
            start,
            end,
            all_day,
        };
        let night = o(at(14, 22), at(15, 2), false);
        assert!(
            night.on(day(2026, 10, 14))
                && night.on(day(2026, 10, 15))
                && !night.on(day(2026, 10, 16))
        );
        let trip = o(at(13, 0), at(16, 0), true);
        assert!(
            trip.on(day(2026, 10, 15)) && !trip.on(day(2026, 10, 16)),
            "the end is the midnight after"
        );
        let reminder = o(at(14, 0), at(14, 0), false);
        assert!(reminder.on(day(2026, 10, 14)) && !reminder.on(day(2026, 10, 13)));
    }
}
