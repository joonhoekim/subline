use subline_i18n::tr;

/// SUBLINE_CLOCK, seconds since the epoch, stops the clock there: the clock and date drawn then
/// never turn over, so pictures taken a minute apart can be compared.
fn frozen() -> Option<libc::time_t> {
    static AT: std::sync::OnceLock<Option<libc::time_t>> = std::sync::OnceLock::new();
    *AT.get_or_init(|| std::env::var("SUBLINE_CLOCK").ok()?.parse().ok())
}

/// Seconds since the epoch on the device's clock.
pub fn epoch() -> i64 {
    // Safety: time with a null pointer only returns the time.
    frozen().unwrap_or_else(|| unsafe { libc::time(std::ptr::null_mut()) }) as i64
}

fn local_at(t: i64) -> libc::tm {
    // Safety: localtime_r only writes the tm we pass it.
    unsafe {
        let t = t as libc::time_t;
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&t, &mut tm);
        tm
    }
}

fn local_now() -> libc::tm {
    local_at(epoch())
}

pub fn clock() -> String {
    let tm = local_now();
    format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
}

/// The device's clock read once: month 1..12, weekday 0 Sunday .. 6 Saturday.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

pub fn now() -> Now {
    let tm = local_now();
    Now {
        year: tm.tm_year + 1900,
        month: tm.tm_mon as u32 + 1,
        day: tm.tm_mday as u32,
        weekday: tm.tm_wday as u32,
        hour: tm.tm_hour as u32,
        minute: tm.tm_min as u32,
        second: tm.tm_sec.clamp(0, 59) as u32,
    }
}

/// Today on the device's clock: year, month 1..12, day.
pub fn today() -> (i32, u32, u32) {
    let tm = local_now();
    (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32)
}

/// Seconds until the next midnight on the device's clock.
pub fn to_midnight() -> u64 {
    let tm = local_now();
    (86_400 - (tm.tm_hour * 3600 + tm.tm_min * 60 + tm.tm_sec).clamp(0, 86_399)) as u64
}

/// 0 Sunday .. 6 Saturday, of a day in the Gregorian calendar.
pub(crate) fn weekday_of(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    (y + y.div_euclid(4) - y.div_euclid(100)
        + y.div_euclid(400)
        + T[(month as usize - 1) % 12]
        + day as i32)
        .rem_euclid(7) as u32
}

pub fn date() -> String {
    let tm = local_now();
    date_words(tm.tm_wday as u32, tm.tm_mon as u32 + 1, tm.tm_mday as u32)
}

/// As the home's date: "10월 15일 목요일", "Thursday, October 15".
pub fn date_of(year: i32, month: u32, day: u32) -> String {
    date_words(weekday_of(year, month, day), month, day)
}

/// "2026년 10월", "October 2026".
pub fn month_title(year: i32, month: u32) -> String {
    tr!(
        "month-year",
        year = year.to_string(),
        month = month_name(month)
    )
}

/// "일" .. "토", "Sun" .. "Sat"; 0 is Sunday.
pub fn weekday_short(weekday: u32) -> String {
    match weekday % 7 {
        0 => tr!("weekday-short-0"),
        1 => tr!("weekday-short-1"),
        2 => tr!("weekday-short-2"),
        3 => tr!("weekday-short-3"),
        4 => tr!("weekday-short-4"),
        5 => tr!("weekday-short-5"),
        _ => tr!("weekday-short-6"),
    }
}

fn month_name(month: u32) -> String {
    match month {
        1 => tr!("month-1"),
        2 => tr!("month-2"),
        3 => tr!("month-3"),
        4 => tr!("month-4"),
        5 => tr!("month-5"),
        6 => tr!("month-6"),
        7 => tr!("month-7"),
        8 => tr!("month-8"),
        9 => tr!("month-9"),
        10 => tr!("month-10"),
        11 => tr!("month-11"),
        _ => tr!("month-12"),
    }
}

/// "수요일", "Wednesday"; 0 is Sunday.
pub fn weekday_name(weekday: u32) -> String {
    match weekday % 7 {
        0 => tr!("weekday-0"),
        1 => tr!("weekday-1"),
        2 => tr!("weekday-2"),
        3 => tr!("weekday-3"),
        4 => tr!("weekday-4"),
        5 => tr!("weekday-5"),
        _ => tr!("weekday-6"),
    }
}

/// "10월 14일", "October 14".
pub fn month_day(month: u32, day: u32) -> String {
    tr!("month-day", month = month_name(month), day = day)
}

/// "10월 14일 수요일", "Wednesday, October 14".
pub fn date_words(weekday: u32, month: u32, day: u32) -> String {
    tr!(
        "date",
        weekday = weekday_name(weekday),
        month = month_name(month),
        day = day
    )
}

/// When `epoch` was on the device's clock: `15:21` today, `12월 13일 15:21` on another day.
pub fn when_at(epoch: i64) -> String {
    let (tm, now) = (local_at(epoch), local_now());
    let clock = format!("{:02}:{:02}", tm.tm_hour, tm.tm_min);
    if (tm.tm_year, tm.tm_yday) == (now.tm_year, now.tm_yday) {
        clock
    } else {
        format!(
            "{} {clock}",
            month_day(tm.tm_mon as u32 + 1, tm.tm_mday as u32)
        )
    }
}

/// `2026-10-13 09-05-00`, for file names.
pub fn stamp() -> String {
    let tm = local_now();
    format!(
        "{}-{:02}-{:02} {:02}-{:02}-{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// `261018-140327`: when `epoch` was on the device's clock, as a notification tells when it came.
pub fn stamp_at(epoch: i64) -> String {
    let tm = local_at(epoch);
    format!(
        "{:02}{:02}{:02}-{:02}{:02}{:02}",
        tm.tm_year % 100,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

pub fn duration_words(seconds: i64) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => tr!("minutes", m = m),
        (h, 0) => tr!("hours", h = h),
        (h, m) => tr!("hours-minutes", h = h, m = m),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_in_words() {
        assert_eq!(weekday_of(2026, 10, 14), 3, "a Wednesday");
        assert_eq!(weekday_of(2000, 2, 29), 2);
        assert_eq!(weekday_of(2027, 1, 3), 0);
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(month_title(2026, 10), "2026년 10월");
            assert_eq!(date_of(2026, 10, 15), "10월 15일 목요일");
            assert_eq!(weekday_short(0), "일");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(month_title(2026, 10), "October 2026");
            assert_eq!(date_of(2026, 10, 15), "Thursday, October 15");
            assert_eq!(weekday_short(6), "Sat");
        });
    }

    #[test]
    fn a_stamp_is_six_digits_a_dash_and_six() {
        let stamp = stamp_at(epoch());
        assert_eq!(stamp.len(), 13, "{stamp}");
        assert!(
            stamp.chars().enumerate().all(|(i, c)| if i == 6 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }),
            "{stamp}"
        );
    }

    #[test]
    fn durations_in_words() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(duration_words(25 * 60), "25분");
            assert_eq!(duration_words(2 * 3600), "2시간");
            assert_eq!(duration_words(4800), "1시간 20분");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || {
            assert_eq!(duration_words(4800), "1 h 20 min")
        });
    }
}
