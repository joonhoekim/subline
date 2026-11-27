//! The calendar tab: the month around the test clock's day (Tuesday, 2026-10-13) with the sample
//! vdir of `common::calendar`. A 952x1520 portrait display at scale 1: the page starts at y 82
//! under the tab header, its month grid at (240, 158), seven days of 472/7 px across and rows
//! of 44.

mod common;

use std::path::Path;

use common::{Compositor, calendar, drag, wait_for};
use subline_ipc::{Action, Request};

const W: f64 = 952.0;
const H: f64 = 1520.0;
const GRID: (f64, f64) = (240.0, 158.0);
const CELL: (f64, f64) = (472.0 / 7.0, 44.0);
/// The grid of October 2026 starts on Sunday the 27th of September.
const TODAY: usize = 16;
const TITLE: (f64, f64) = (476.0, 112.0);
const NEXT: (f64, f64) = (692.0, 112.0);
const PREVIOUS: (f64, f64) = (260.0, 112.0);
/// The first row of events under the month, and its colour bar.
const ROW: (usize, usize) = (241, 478);
const ACCENT: [u8; 3] = [53, 132, 228];
const PERSONAL: [u8; 3] = [0x91, 0x41, 0xac];
const WORK: [u8; 3] = [46, 194, 126];

fn at((x, y): (f64, f64)) -> (f64, f64) {
    (x / W, y / H)
}

/// The middle of day `i` of the grid.
fn day(i: usize) -> (f64, f64) {
    (
        GRID.0 + CELL.0 * ((i % 7) as f64 + 0.5),
        GRID.1 + CELL.1 * ((i / 7) as f64 + 0.5),
    )
}

fn open(c: &Compositor) {
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("calendar");
    wait_for("the calendar tab", || {
        (c.state().panel_tab == "calendar").then_some(())
    });
    c.wait_still();
}

fn events(c: &Compositor, n: usize) {
    wait_for(&format!("{n} events"), || {
        (c.state().calendar_events == n).then_some(())
    });
    c.wait_still();
}

fn shown(c: &Compositor, month: &str, day: &str) {
    wait_for(&format!("{month}, {day}"), || {
        let s = c.state();
        (s.calendar_month == month && s.calendar_day == day).then_some(())
    });
    c.wait_still();
}

/// Some pixel of the box around `at`, `r` px either way, is near `color`.
fn has(c: &Compositor, (x, y): (f64, f64), r: usize, color: [u8; 3]) -> bool {
    let shot = c.screenshot();
    let (x, y) = (x as usize, y as usize);
    (y - r..y + r).any(|y| (x - r..x + r).any(|x| common::near(shot.pixel((x, y)), color, 12)))
}

/// In sight, the provider reads the six weeks shown and the fortnight ahead: the stand-up five
/// times (not on its EXDATE), the trip, the birthday, and today's call, review and dinner.
const SAMPLE: usize = 10;

#[test]
fn the_month_shows_today_its_events_and_slides() {
    let c = Compositor::start("952x1520");
    calendar::sample(&c.dir().join("data"));
    open(&c);
    events(&c, SAMPLE);
    shown(&c, "2026-10", "2026-10-13");
    let today = day(TODAY);
    assert!(
        has(&c, (today.0 - 12.0, today.1 - 2.0), 3, ACCENT),
        "today is the accent"
    );
    assert!(
        has(&c, (day(19).0, day(19).1 + 17.0), 4, PERSONAL),
        "a dot under the trip's first day"
    );
    assert!(
        has(&c, (ROW.0 as f64, ROW.1 as f64), 2, PERSONAL),
        "today's first row: the stand-up"
    );

    c.tap(at(day(19)));
    shown(&c, "2026-10", "2026-10-16");
    assert!(
        has(&c, (ROW.0 as f64, ROW.1 as f64), 2, PERSONAL),
        "the 16th: the trip"
    );

    // Sideways over the month, the months follow the finger and spring to the next one.
    // Another month picks its first day, or today in today's month.
    c.replay_finger(&drag(at((600.0, 300.0)), at((300.0, 300.0)), 200));
    shown(&c, "2026-11", "2026-11-01");
    c.replay_finger(&drag(at((300.0, 300.0)), at((340.0, 300.0)), 600));
    shown(&c, "2026-11", "2026-11-01");
    c.replay_finger(&drag(at((300.0, 300.0)), at((700.0, 300.0)), 200));
    shown(&c, "2026-10", "2026-10-13");
    c.tap(at(NEXT));
    shown(&c, "2026-11", "2026-11-01");
    c.tap(at(PREVIOUS));
    shown(&c, "2026-10", "2026-10-13");

    // A day of the next month, drawn faint, takes the grid there.
    c.tap(at(day(35)));
    shown(&c, "2026-11", "2026-11-01");
    c.tap(at(TITLE));
    shown(&c, "2026-10", "2026-10-13");

    // The wheel over the month and Page Down and Up turn it too.
    c.pointer_to(at(day(17)));
    c.send(subline_ipc::Request::PointerAxis { dx: 0.0, dy: 60.0 });
    shown(&c, "2026-11", "2026-11-01");
    c.send(subline_ipc::Request::PointerAxis { dx: 0.0, dy: -60.0 });
    shown(&c, "2026-10", "2026-10-13");
    c.key(109);
    shown(&c, "2026-11", "2026-11-01");
    c.key(104);
    shown(&c, "2026-10", "2026-10-13");

    // Up over the month is the panel's.
    c.replay_finger(&drag(at((476.0, 400.0)), at((476.0, 60.0)), 200));
    wait_for("the panel put away", || {
        (!c.state().notifications).then_some(())
    });
}

#[test]
fn files_that_change_are_read_again_while_in_sight() {
    let c = Compositor::start("952x1520");
    let root = c.dir().join("data/calendars");
    calendar::sample(&c.dir().join("data"));
    open(&c);
    events(&c, SAMPLE);
    calendar::write(
        &root,
        "work/late.ics",
        "BEGIN:VEVENT\r\nUID:late\r\nSUMMARY:Late\r\nDTSTART:20261013T220000Z\r\nEND:VEVENT\r\n",
    );
    events(&c, SAMPLE + 1);
    std::fs::remove_file(root.join("personal/trip.ics")).unwrap();
    events(&c, SAMPLE);

    // Changed while out of sight, it is looked at again when the tab comes back.
    c.action(Action::Notifications);
    c.wait_still();
    calendar::write(
        &root,
        "work/early.ics",
        "BEGIN:VEVENT\r\nUID:early\r\nSUMMARY:Early\r\nDTSTART:20261013T060000Z\r\nEND:VEVENT\r\n",
    );
    c.action(Action::Notifications);
    events(&c, SAMPLE + 1);
}

#[test]
fn without_calendars_the_month_is_still_there() {
    let c = Compositor::start("952x1520");
    open(&c);
    shown(&c, "2026-10", "2026-10-13");
    assert_eq!(c.state().calendar_events, 0);
    let today = day(TODAY);
    assert!(has(&c, (today.0 - 12.0, today.1 - 2.0), 3, ACCENT));
    assert!(!has(&c, (ROW.0 as f64, ROW.1 as f64), 2, WORK), "no rows");
}

/// Pictures of the tab for a person to look at, in Korean and English:
/// `SUBLINE_CHECK_SHOTS=<dir> cargo test -p subline --test calendar -- --ignored`.
#[test]
#[ignore]
fn pictures() {
    let Some(out) = std::env::var_os("SUBLINE_CHECK_SHOTS") else {
        return common::skipped("no SUBLINE_CHECK_SHOTS");
    };
    let out = Path::new(&out);
    std::fs::create_dir_all(out).unwrap();
    for lang in ["ko", "en"] {
        let c = Compositor::new("952x1520")
            .envs(&[("LANGUAGE", Path::new(lang))])
            .start();
        calendar::sample(&c.dir().join("data"));
        open(&c);
        events(&c, SAMPLE);
        let shot = |name: &str| {
            c.wait_still();
            c.send(Request::Screenshot {
                path: out.join(format!("calendar-{lang}-{name}.png")),
                output: None,
                rendition: subline_ipc::Rendition::Clean { cursor: true },
            });
        };
        shot("today");
        c.tap(at(day(19)));
        shown(&c, "2026-10", "2026-10-16");
        shot("trip");
        c.tap(at(day(23)));
        shown(&c, "2026-10", "2026-10-20");
        shot("exdate");
        c.tap(at(NEXT));
        shown(&c, "2026-11", "2026-11-01");
        shot("november");
    }
}
