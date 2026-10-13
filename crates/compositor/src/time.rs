fn local_now() -> libc::tm {
    // Safety: localtime_r only writes the tm we pass it.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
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
