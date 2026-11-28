//! The time in another zone, beside the device's: for world clocks.

use chrono::{DateTime, NaiveDateTime, Offset};

use crate::Tz;

/// What a world clock shows of a zone at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneClock {
    /// The zone name's last part, `_` as spaces: "New York".
    pub city: String,
    /// The wall clock there.
    pub time: NaiveDateTime,
    /// Its day less the device's: -1 yesterday, 1 tomorrow.
    pub days: i64,
    /// How far ahead of the device's clock it is, in minutes.
    pub ahead_min: i32,
}

/// The clock of the IANA zone `name` at `epoch` (seconds) beside `here`'s; none for a name
/// not known.
pub fn zone_clock(name: &str, epoch: i64, here: Tz) -> Option<ZoneClock> {
    let zone: chrono_tz::Tz = name.trim().parse().ok()?;
    let utc = DateTime::from_timestamp(epoch, 0)?;
    let there = utc.with_timezone(&zone);
    let local = utc.with_timezone(&here);
    let offset = |o: chrono::FixedOffset| o.local_minus_utc();
    let ahead = offset(there.offset().fix()) - offset(local.offset().fix());
    Some(ZoneClock {
        city: name
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or(name)
            .replace('_', " "),
        time: there.naive_local(),
        days: (there.date_naive() - local.date_naive()).num_days(),
        ahead_min: ahead / 60,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-10-13 09:41 UTC, the compositor tests' clock.
    const AT: i64 = 1_791_884_460;

    #[test]
    fn a_zone_reads_beside_the_device_s() {
        let seoul = zone_clock("Asia/Seoul", AT, Tz::UTC).unwrap();
        assert_eq!(seoul.city, "Seoul");
        assert_eq!(seoul.time.format("%H:%M").to_string(), "18:41");
        assert_eq!((seoul.days, seoul.ahead_min), (0, 540));
        let york = zone_clock("America/New_York", AT, Tz::Asia__Seoul).unwrap();
        assert_eq!(york.city, "New York");
        assert_eq!(york.time.format("%H:%M").to_string(), "05:41");
        assert_eq!((york.days, york.ahead_min), (0, -13 * 60));
        let auckland = zone_clock("Pacific/Auckland", AT, Tz::Pacific__Honolulu).unwrap();
        assert_eq!(
            (auckland.days, auckland.ahead_min),
            (1, 23 * 60),
            "tomorrow there"
        );
        let honolulu = zone_clock("Pacific/Honolulu", AT, Tz::Pacific__Auckland).unwrap();
        assert_eq!(honolulu.days, -1, "yesterday there");
        let kolkata = zone_clock("Asia/Kolkata", AT, Tz::America__Los_Angeles).unwrap();
        assert_eq!(kolkata.ahead_min, 12 * 60 + 30);
        assert_eq!(kolkata.days, 0);
        assert_eq!(zone_clock("Mars/Olympus", AT, Tz::UTC), None);
        assert_eq!(zone_clock("Europe/Lon", AT, Tz::UTC), None);
    }
}
