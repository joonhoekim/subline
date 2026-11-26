//! A vdir of sample calendars for the calendar tab, around the test clock's day (Tuesday,
//! 2026-10-13, the compositor's zone UTC).

use std::{fs, path::Path};

fn ics(events: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//subline//test//EN\r\n{events}END:VCALENDAR\r\n"
    )
}

/// Writes `calendar/name.ics` under `root`.
pub fn write(root: &Path, file: &str, events: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, ics(events)).unwrap();
}

/// Two calendars under `data`/calendars: "Personal" (its name and colour from vdirsyncer's
/// metadata files) and "work" (neither). Today: a weekly stand-up kept in London time (08:30
/// UTC in summer time; not on the 20th, an EXDATE), a call in New York time (12:00 UTC), a
/// review in UTC and a floating dinner. Friday to Sunday an all-day trip; a yearly birthday on
/// the 27th.
pub fn sample(data: &Path) {
    let root = data.join("calendars");
    fs::create_dir_all(root.join("personal")).unwrap();
    fs::write(root.join("personal/displayname"), "Personal\n").unwrap();
    fs::write(root.join("personal/color"), "#9141ac\n").unwrap();
    write(
        &root,
        "personal/standup.ics",
        "BEGIN:VEVENT\r\nUID:standup\r\nSUMMARY:Stand-up\r\nDTSTART;TZID=Europe/London:20260929T093000\r\n\
         DTEND;TZID=Europe/London:20260929T094500\r\nRRULE:FREQ=WEEKLY;BYDAY=TU\r\n\
         EXDATE;TZID=Europe/London:20261020T093000\r\nEND:VEVENT\r\n",
    );
    write(
        &root,
        "personal/trip.ics",
        "BEGIN:VEVENT\r\nUID:trip\r\nSUMMARY:부산 여행\r\nDTSTART;VALUE=DATE:20261016\r\nDTEND;VALUE=DATE:20261019\r\nEND:VEVENT\r\n",
    );
    write(
        &root,
        "personal/birthday.ics",
        "BEGIN:VEVENT\r\nUID:birthday\r\nSUMMARY:엄마 생신\r\nDTSTART;VALUE=DATE:19601027\r\nRRULE:FREQ=YEARLY\r\nEND:VEVENT\r\n",
    );
    write(
        &root,
        "personal/dinner.ics",
        "BEGIN:VEVENT\r\nUID:dinner\r\nSUMMARY:저녁 약속\r\nDTSTART:20261013T183000\r\nDTEND:20261013T203000\r\nEND:VEVENT\r\n",
    );
    write(
        &root,
        "work/call.ics",
        "BEGIN:VEVENT\r\nUID:call\r\nSUMMARY:New York call\r\nDTSTART;TZID=America/New_York:20261013T080000\r\nDURATION:PT1H\r\nEND:VEVENT\r\n",
    );
    write(
        &root,
        "work/review.ics",
        "BEGIN:VEVENT\r\nUID:review\r\nSUMMARY:디자인 리뷰\r\nDTSTART:20261013T150000Z\r\nDTEND:20261013T160000Z\r\nEND:VEVENT\r\n",
    );
}
