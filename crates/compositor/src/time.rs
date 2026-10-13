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
    const DAYS: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];
    format!("{}월 {}일 {}요일", tm.tm_mon + 1, tm.tm_mday, DAYS[tm.tm_wday as usize % 7])
}

/// `2026-10-13 09-05-00`, for file names.
pub fn stamp() -> String {
    let tm = local_now();
    format!("{}-{:02}-{:02} {:02}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

pub fn duration_words(seconds: i64) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}분"),
        (h, 0) => format!("{h}시간"),
        (h, m) => format!("{h}시간 {m}분"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_in_words() {
        assert_eq!(duration_words(25 * 60), "25분");
        assert_eq!(duration_words(2 * 3600), "2시간");
        assert_eq!(duration_words(4800), "1시간 20분");
    }
}
