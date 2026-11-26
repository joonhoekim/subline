//! VEVENTs read from iCalendar text, and their occurrences in a stretch of local time.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone};
use icalendar::parser::{Component, Property, read_calendar, unfold};
use rrule::{RRule, RRuleSet, Tz, Unvalidated};

/// A moment as the file gives it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum When {
    /// All day.
    Date(NaiveDate),
    /// No zone: the same wall time wherever the device is.
    Floating(NaiveDateTime),
    Utc(NaiveDateTime),
    Zoned(NaiveDateTime, chrono_tz::Tz),
}

/// A TZID as an IANA zone. Some writers put a path before the name
/// (`/freeassociation.sourceforge.net/Europe/Berlin`), so the name's tails are tried too.
pub fn zone(tzid: &str) -> Option<chrono_tz::Tz> {
    let tzid = tzid.trim().trim_matches('"');
    let mut rest = tzid;
    loop {
        if let Ok(tz) = rest.parse::<chrono_tz::Tz>() {
            return Some(tz);
        }
        rest = rest.split_once('/')?.1;
    }
}

impl When {
    /// `value` is 20261014, 20261014T090000 or 20261014T090000Z. A TZID that names no known
    /// zone is taken as floating.
    pub fn parse(value: &str, tzid: Option<&str>) -> Option<Self> {
        let value = value.trim();
        if value.len() == 8 {
            return NaiveDate::parse_from_str(value, "%Y%m%d")
                .ok()
                .map(When::Date);
        }
        let (naive, utc) = match value.strip_suffix('Z') {
            Some(v) => (v, true),
            None => (value, false),
        };
        let at = NaiveDateTime::parse_from_str(naive, "%Y%m%dT%H%M%S").ok()?;
        if utc {
            return Some(When::Utc(at));
        }
        Some(match tzid.and_then(zone) {
            Some(tz) => When::Zoned(at, tz),
            None => When::Floating(at),
        })
    }

    fn is_date(&self) -> bool {
        matches!(self, When::Date(_))
    }

    /// For the rrule crate: dates and floating times on the device's clock, in `zone`.
    fn instant(&self, zone: Tz) -> Option<DateTime<Tz>> {
        match *self {
            When::Date(d) => zone
                .from_local_datetime(&d.and_hms_opt(0, 0, 0)?)
                .earliest(),
            When::Floating(at) => zone.from_local_datetime(&at).earliest(),
            When::Utc(at) => Some(Tz::UTC.from_utc_datetime(&at)),
            When::Zoned(at, tz) => Tz::Tz(tz).from_local_datetime(&at).earliest(),
        }
    }
}

/// One VEVENT: an event, or (with `recurrence_id`) one changed occurrence of another.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub uid: String,
    pub recurrence_id: Option<When>,
    pub title: String,
    pub start: When,
    end: Option<When>,
    duration: Option<Duration>,
    rrules: Vec<String>,
    rdates: Vec<When>,
    exdates: Vec<When>,
    pub cancelled: bool,
}

/// Where it is on the device's clock; an all-day one runs from midnight to the midnight after
/// its last day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Span {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
}

/// ISO 8601 durations as iCalendar has them: P1W, P1D, PT1H30M, -PT15M.
pub fn duration(text: &str) -> Option<Duration> {
    let text = text.trim();
    let (sign, text) = match text.strip_prefix('-') {
        Some(t) => (-1, t),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    let mut rest = text.strip_prefix('P')?;
    let mut total = Duration::zero();
    let mut in_time = false;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('T') {
            in_time = true;
            rest = r;
            continue;
        }
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let n: i64 = rest[..digits].parse().ok()?;
        let unit = rest[digits..].chars().next()?;
        total += match (unit, in_time) {
            ('W', false) => Duration::weeks(n),
            ('D', false) => Duration::days(n),
            ('H', true) => Duration::hours(n),
            ('M', true) => Duration::minutes(n),
            ('S', true) => Duration::seconds(n),
            _ => return None,
        };
        rest = &rest[digits + 1..];
    }
    Some(total * sign)
}

fn param<'a>(prop: &'a Property, key: &str) -> Option<&'a str> {
    prop.params
        .iter()
        .find(|p| p.key.as_str().eq_ignore_ascii_case(key))
        .and_then(|p| p.val.as_ref())
        .map(|v| v.as_str())
}

/// RDATE and EXDATE hold lists; a PERIOD counts from its start.
fn whens(prop: &Property) -> impl Iterator<Item = When> {
    let tzid = param(prop, "TZID").map(str::to_owned);
    let value = prop.val.as_str().to_owned();
    value
        .split(',')
        .filter_map(|v| When::parse(v.split('/').next().unwrap_or(v), tzid.as_deref()))
        .collect::<Vec<_>>()
        .into_iter()
}

fn event(c: &Component) -> Option<Event> {
    let prop = |name: &str| {
        c.properties
            .iter()
            .find(|p| p.name.as_str().eq_ignore_ascii_case(name))
    };
    let all = |name: &'static str| {
        c.properties
            .iter()
            .filter(move |p| p.name.as_str().eq_ignore_ascii_case(name))
    };
    let when = |p: &Property| When::parse(p.val.as_str(), param(p, "TZID"));
    let start = when(prop("DTSTART")?)?;
    Some(Event {
        uid: prop("UID")
            .map(|p| p.val.as_str().to_owned())
            .unwrap_or_default(),
        recurrence_id: prop("RECURRENCE-ID").and_then(when),
        title: prop("SUMMARY")
            .map(|p| p.val.clone().unescape_text().as_str().trim().to_owned())
            .unwrap_or_default(),
        start,
        end: prop("DTEND").and_then(when),
        duration: prop("DURATION").and_then(|p| duration(p.val.as_str())),
        rrules: all("RRULE").map(|p| p.val.as_str().to_owned()).collect(),
        rdates: all("RDATE").flat_map(whens).collect(),
        exdates: all("EXDATE").flat_map(whens).collect(),
        cancelled: prop("STATUS")
            .is_some_and(|p| p.val.as_str().trim().eq_ignore_ascii_case("CANCELLED")),
    })
}

fn events_of(components: &[Component], out: &mut Vec<Event>) {
    for c in components {
        if c.name.as_str().eq_ignore_ascii_case("VEVENT") {
            out.extend(event(c));
        } else {
            events_of(&c.components, out);
        }
    }
}

/// The VEVENTs of a file; those without a start are left out.
pub fn parse(text: &str) -> Result<Vec<Event>, String> {
    let text = unfold(text);
    let calendar = read_calendar(&text)?;
    let mut events = Vec::new();
    events_of(&calendar.components, &mut events);
    Ok(events)
}

impl Event {
    /// Days for an all-day event, else how long [s]: from DTEND, else DURATION, else a day or
    /// nothing.
    fn length(&self, zone: Tz) -> Duration {
        if let (When::Date(start), Some(When::Date(end))) = (self.start, self.end) {
            return Duration::days((end - start).num_days().max(1));
        }
        if let Some(end) = self.end
            && let (Some(a), Some(b)) = (self.start.instant(zone), end.instant(zone))
        {
            return (b - a).max(Duration::zero());
        }
        match self.duration {
            Some(d) => d.max(Duration::zero()),
            None if self.start.is_date() => Duration::days(1),
            None => Duration::zero(),
        }
    }

    fn span(&self, start: DateTime<Tz>, length: Duration, zone: Tz) -> Option<Span> {
        if self.start.is_date() {
            let day = start.naive_local().date();
            let days = length.num_days().max(1);
            return Some(Span {
                start: day.and_hms_opt(0, 0, 0)?,
                end: (day + Duration::days(days)).and_hms_opt(0, 0, 0)?,
                all_day: true,
            });
        }
        let local = |at: DateTime<Tz>| match self.start {
            When::Floating(_) => at.naive_local(),
            _ => at.with_timezone(&zone).naive_local(),
        };
        Some(Span {
            start: local(start),
            end: local(start + length),
            all_day: false,
        })
    }

    /// Its starts from `after` until `before`; `skip` are those changed or cancelled elsewhere.
    fn starts(
        &self,
        after: DateTime<Tz>,
        before: DateTime<Tz>,
        skip: &[When],
        zone: Tz,
    ) -> Vec<DateTime<Tz>> {
        let Some(dtstart) = self.start.instant(zone) else {
            return Vec::new();
        };
        if self.rrules.is_empty() && self.rdates.is_empty() {
            let skipped = skip.iter().any(|s| s.instant(zone) == Some(dtstart));
            return if skipped || dtstart < after || dtstart >= before {
                Vec::new()
            } else {
                vec![dtstart]
            };
        }
        let mut set = RRuleSet::new(dtstart);
        for text in &self.rrules {
            let Ok(mut rule) = text.parse::<RRule<Unvalidated>>() else {
                tracing::debug!(rule = %text, uid = %self.uid, "a recurrence rule not understood");
                continue;
            };
            // UNTIL is to be UTC when the start has a zone; some writers leave it floating.
            if let Some(until) = rule.get_until().copied()
                && matches!(dtstart.timezone(), Tz::Tz(_))
                && until.timezone() != Tz::UTC
            {
                rule = rule.until(until.with_timezone(&Tz::UTC));
            }
            match rule.validate(dtstart) {
                Ok(rule) => set = set.rrule(rule),
                Err(err) => tracing::debug!(%err, uid = %self.uid, "a recurrence rule not used"),
            }
        }
        for at in self.rdates.iter().filter_map(|w| w.instant(zone)) {
            set = set.rdate(at);
        }
        for at in self
            .exdates
            .iter()
            .chain(skip)
            .filter_map(|w| w.instant(zone))
        {
            set = set.exdate(at);
        }
        let mut starts = set.after(after).before(before).all(2000).dates;
        starts.retain(|s| *s < before);
        starts
    }
}

/// Where each event of `events` (index, span) falls in `from..to` on the device's clock, whose
/// zone is `zone` (`Tz::LOCAL` but in tests). A changed occurrence (RECURRENCE-ID) stands for
/// the one it replaces; cancelled events and occurrences are left out.
pub fn occurrences(
    events: &[Event],
    from: NaiveDateTime,
    to: NaiveDateTime,
    zone: Tz,
) -> Vec<(usize, Span)> {
    let (Some(from_at), Some(to_at)) = (
        zone.from_local_datetime(&from).earliest(),
        zone.from_local_datetime(&to).earliest(),
    ) else {
        return Vec::new();
    };
    let mut changed: HashMap<&str, Vec<When>> = HashMap::new();
    for e in events {
        if let Some(id) = e.recurrence_id {
            changed.entry(e.uid.as_str()).or_default().push(id);
        }
    }
    let mut out = Vec::new();
    for (i, e) in events.iter().enumerate() {
        if e.cancelled {
            continue;
        }
        let length = e.length(zone);
        // An all-day event's day is the device's, so a day more is looked at either side.
        let slack = if e.start.is_date() {
            Duration::days(1)
        } else {
            Duration::zero()
        };
        let skip: &[When] = if e.recurrence_id.is_none() {
            changed.get(e.uid.as_str()).map_or(&[], |v| v.as_slice())
        } else {
            &[]
        };
        let after = from_at - length - slack;
        for start in e.starts(after, to_at + slack, skip, zone) {
            let Some(span) = e.span(start, length, zone) else {
                continue;
            };
            let inside = span.start < to
                && (span.end > from || (span.end == span.start && span.start >= from));
            if inside {
                out.push((i, span));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
    }

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn cal(events: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//EN\r\n{events}END:VCALENDAR\r\n")
    }

    const UTC: Tz = Tz::UTC;

    #[test]
    fn times_as_files_write_them() {
        assert_eq!(
            When::parse("20261014", None),
            Some(When::Date(day("2026-10-14")))
        );
        assert_eq!(
            When::parse("20261014T090000Z", None),
            Some(When::Utc(at("2026-10-14 09:00")))
        );
        assert_eq!(
            When::parse("20261014T090000", None),
            Some(When::Floating(at("2026-10-14 09:00")))
        );
        assert_eq!(
            When::parse("20261014T090000", Some("Asia/Seoul")),
            Some(When::Zoned(at("2026-10-14 09:00"), chrono_tz::Asia::Seoul))
        );
        assert_eq!(
            zone("/freeassociation.sourceforge.net/Tzfile/Europe/Berlin"),
            Some(chrono_tz::Europe::Berlin)
        );
        assert_eq!(
            When::parse("20261014T090000", Some("W. Europe Standard Time")),
            Some(When::Floating(at("2026-10-14 09:00"))),
            "an unknown zone floats"
        );
        assert_eq!(When::parse("2026-10-14", None), None);
        assert_eq!(duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(duration("P1W"), Some(Duration::days(7)));
        assert_eq!(duration("P1DT2H"), Some(Duration::hours(26)));
        assert_eq!(duration("-PT15M"), Some(Duration::minutes(-15)));
        assert_eq!(duration("1H"), None);
    }

    #[test]
    fn a_weekly_event_skips_its_exdate_and_takes_its_change() {
        let text = cal(concat!(
            "BEGIN:VEVENT\r\nUID:standup\r\nSUMMARY:Stand\\, up\r\nDTSTART;TZID=Asia/Seoul:20261001T090000\r\n",
            "DTEND;TZID=Asia/Seoul:20261001T093000\r\nRRULE:FREQ=WEEKLY;UNTIL=20261104T000000Z\r\n",
            "EXDATE;TZID=Asia/Seoul:20261015T090000\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:standup\r\nRECURRENCE-ID;TZID=Asia/Seoul:20261022T090000\r\nSUMMARY:Stand up, later\r\n",
            "DTSTART;TZID=Asia/Seoul:20261022T110000\r\nDTEND;TZID=Asia/Seoul:20261022T113000\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:standup\r\nRECURRENCE-ID;TZID=Asia/Seoul:20261029T090000\r\nSTATUS:CANCELLED\r\n",
            "DTSTART;TZID=Asia/Seoul:20261029T090000\r\nEND:VEVENT\r\n",
        ));
        let events = parse(&text).unwrap();
        assert_eq!(events[0].title, "Stand, up");
        let got: Vec<_> = occurrences(&events, at("2026-09-01 00:00"), at("2026-12-01 00:00"), UTC)
            .into_iter()
            .map(|(i, s)| (i, s.start))
            .collect();
        // 09:00 in Seoul is midnight UTC.
        assert_eq!(
            got,
            [
                (0, at("2026-10-01 00:00")),
                (0, at("2026-10-08 00:00")),
                (1, at("2026-10-22 02:00"))
            ]
        );
        let one = occurrences(&events, at("2026-10-08 00:00"), at("2026-10-09 00:00"), UTC);
        assert_eq!(one[0].1.end, at("2026-10-08 00:30"));
    }

    #[test]
    fn all_day_and_floating_events_keep_their_days() {
        let text = cal(concat!(
            "BEGIN:VEVENT\r\nUID:trip\r\nSUMMARY:Trip\r\nDTSTART;VALUE=DATE:20261013\r\nDTEND;VALUE=DATE:20261016\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:bday\r\nSUMMARY:Birthday\r\nDTSTART;VALUE=DATE:20001020\r\nRRULE:FREQ=YEARLY\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:lunch\r\nSUMMARY:Lunch\r\nDTSTART:20261014T120000\r\nDURATION:PT1H\r\nEND:VEVENT\r\n",
            "BEGIN:VEVENT\r\nUID:gone\r\nSUMMARY:Gone\r\nSTATUS:CANCELLED\r\nDTSTART:20261014T080000Z\r\nEND:VEVENT\r\n",
        ));
        let events = parse(&text).unwrap();
        let got = occurrences(&events, at("2026-10-14 00:00"), at("2026-10-15 00:00"), UTC);
        assert_eq!(got.len(), 2);
        assert_eq!(
            got[0],
            (
                0,
                Span {
                    start: at("2026-10-13 00:00"),
                    end: at("2026-10-16 00:00"),
                    all_day: true
                }
            ),
            "three days, one of them today"
        );
        assert_eq!(
            got[1],
            (
                2,
                Span {
                    start: at("2026-10-14 12:00"),
                    end: at("2026-10-14 13:00"),
                    all_day: false
                }
            )
        );
        let bday = occurrences(&events, at("2026-10-01 00:00"), at("2026-11-01 00:00"), UTC);
        assert!(
            bday.iter()
                .any(|(i, s)| *i == 1 && s.start == at("2026-10-20 00:00") && s.all_day),
            "the 26th birthday"
        );
        assert!(
            occurrences(&events, at("2026-10-16 00:00"), at("2026-10-17 00:00"), UTC).is_empty(),
            "the trip's DTEND is the day after"
        );
    }

    #[test]
    fn a_broken_file_is_an_error_and_a_startless_event_is_left_out() {
        assert!(parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n").is_err());
        let text = cal("BEGIN:VEVENT\r\nUID:x\r\nSUMMARY:No start\r\nEND:VEVENT\r\n");
        assert_eq!(parse(&text).unwrap(), []);
    }
}
