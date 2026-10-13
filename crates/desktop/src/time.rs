use subline_i18n::tr;

/// SUBLINE_CLOCK, seconds since the epoch, stops the clock there: the clock and date drawn then
/// never turn over, so pictures taken a minute apart can be compared.
fn frozen() -> Option<libc::time_t> {
    static AT: std::sync::OnceLock<Option<libc::time_t>> = std::sync::OnceLock::new();
    *AT.get_or_init(|| std::env::var("SUBLINE_CLOCK").ok()?.parse().ok())
}

fn local_now() -> libc::tm {
    // Safety: localtime_r only writes the tm we pass it.
    unsafe {
        let now = frozen().unwrap_or_else(|| libc::time(std::ptr::null_mut()));
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&now, &mut tm);
        tm
    }
}

pub fn clock() -> String {
    let tm = local_now();
    format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
}

pub fn date() -> String {
    let tm = local_now();
    let weekday = match tm.tm_wday {
        0 => tr!("weekday-0"),
        1 => tr!("weekday-1"),
        2 => tr!("weekday-2"),
        3 => tr!("weekday-3"),
        4 => tr!("weekday-4"),
        5 => tr!("weekday-5"),
        _ => tr!("weekday-6"),
    };
    let month = match tm.tm_mon {
        0 => tr!("month-1"),
        1 => tr!("month-2"),
        2 => tr!("month-3"),
        3 => tr!("month-4"),
        4 => tr!("month-5"),
        5 => tr!("month-6"),
        6 => tr!("month-7"),
        7 => tr!("month-8"),
        8 => tr!("month-9"),
        9 => tr!("month-10"),
        10 => tr!("month-11"),
        _ => tr!("month-12"),
    };
    tr!("date", weekday = weekday, month = month, day = tm.tm_mday)
}

/// `2026-10-13 09-05-00`, for file names.
pub fn stamp() -> String {
    let tm = local_now();
    format!("{}-{:02}-{:02} {:02}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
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
    fn durations_in_words() {
        subline_i18n::with_lang(subline_i18n::Lang::Ko, || {
            assert_eq!(duration_words(25 * 60), "25분");
            assert_eq!(duration_words(2 * 3600), "2시간");
            assert_eq!(duration_words(4800), "1시간 20분");
        });
        subline_i18n::with_lang(subline_i18n::Lang::En, || assert_eq!(duration_words(4800), "1 h 20 min"));
    }
}
