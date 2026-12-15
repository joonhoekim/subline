//! The SSH mark: while logind has a session from another machine the top bar marks it, dimmed or
//! not at all with none, and the mark opens a menu that reads the logins there now and the past
//! ones. logind is the fake system's, the record of logins the fake machine's; the clock is the
//! tests' (UTC).

mod common;
#[path = "common/services.rs"]
mod services;

use std::{fs, path::Path};

use common::{CLOCK, Compositor, wait_for};
use services::{Login, System, Wtmp, wtmp};

/// The title over the past logins, under those there now.
const PAST: &str = "지난 접속";

fn with_system(name: &str) -> (Compositor, System) {
    with_config(name, "version = 1\n")
}

fn with_config(name: &str, config: &str) -> (Compositor, System) {
    let dir = std::env::temp_dir().join(format!("subline-ssh-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let system = System::start(&dir);
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new("1280x800")
        .config(config)
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    // The services' glyphs stand after the mark, which moves as each is drawn.
    wait_for("the services' glyphs drawn", || {
        let spots = c.state().displays[0].top_bar_spots.clone();
        ["sound", "bluetooth", "wifi"]
            .iter()
            .all(|glyph| spots.iter().any(|s| s.0 == *glyph))
            .then_some(())
    });
    (c, system)
}

/// `seconds` before the tests' clock, as logind tells a session's start.
fn before(seconds: u64) -> u64 {
    (CLOCK.parse::<u64>().unwrap() - seconds) * 1_000_000
}

fn marked(c: &Compositor) -> bool {
    c.state().status.iter().any(|s| s == "ssh")
}

/// Everything the menu reads.
fn lines(c: &Compositor) -> Vec<String> {
    c.state().ssh_menu.into_iter().map(|r| r.name).collect()
}

/// The logins there now as the menu reads them.
fn rows(c: &Compositor) -> Vec<String> {
    let mut lines = lines(c);
    if let Some(head) = lines.iter().position(|l| l == PAST) {
        lines.truncate(head);
    }
    lines
}

fn record(c: &Compositor, records: &[Wtmp]) {
    fs::write(c.machine("/var/log/wtmp"), wtmp(records)).unwrap();
}

/// Seconds since the epoch, `seconds` before the tests' clock.
fn ago(seconds: i64) -> i64 {
    CLOCK.parse::<i64>().unwrap() - seconds
}

fn press_mark(c: &Compositor) {
    let (x, w) = mark(c);
    pointer_to(c, (x as f64 + w as f64 / 2.0, 16.0));
    c.click();
}

/// The mark on the first display: x and width.
fn mark(c: &Compositor) -> (i32, i32) {
    wait_for("the mark drawn", || {
        c.state().displays[0]
            .top_bar_spots
            .iter()
            .find(|s| s.0 == "ssh")
            .map(|s| (s.1, s.2))
    })
}

fn pointer_to(c: &Compositor, (x, y): (f64, f64)) {
    let [px, py] = c.outputs().pointer;
    c.pointer_by(x - px, y - py);
}

const JH: Login = Login {
    id: "13",
    user: "jh",
    host: "192.168.0.5",
    remote: true,
    since: 0,
};

#[test]
fn the_mark_follows_the_logins_and_its_menu_reads_them() {
    let (c, system) = with_system("follows");
    system.login(Login {
        id: "3",
        user: "jh",
        host: "",
        remote: false,
        since: before(7200),
    });
    system.login(Login {
        since: before(1980),
        ..JH
    });
    wait_for("the mark", || marked(&c).then_some(()));
    let status = c.state().status;
    assert_eq!(
        status.first().map(String::as_str),
        Some("ssh"),
        "first of the marks here, before the radios: {status:?}"
    );

    let (x, w) = mark(&c);
    pointer_to(&c, (x as f64 + w as f64 / 2.0, 16.0));
    c.click();
    wait_for("the menu by a click", || {
        (rows(&c) == ["09:08 jh@192.168.0.5"]).then_some(())
    });
    assert!(!c.state().control_center, "the mark opens its menu alone");

    system.login(Login {
        id: "14",
        user: "alice",
        host: "fe80::1",
        remote: true,
        since: before(86_400 + 600),
    });
    wait_for("a login of yesterday's first, with its date", || {
        (rows(&c) == ["10월 12일 09:31 alice@fe80::1", "09:08 jh@192.168.0.5"]).then_some(())
    });

    pointer_to(&c, (640.0, 400.0));
    c.click();
    wait_for("closed by a click off it", || {
        rows(&c).is_empty().then_some(())
    });
    assert!(marked(&c));

    let (x, w) = mark(&c);
    let finger = c.at_px((x as f64 + w as f64 / 2.0, 10.0));
    c.tap(finger);
    wait_for("the menu by a finger", || {
        (rows(&c).len() == 2).then_some(())
    });
    assert!(
        !c.state().control_center,
        "a finger on the mark is not control center's"
    );
    c.tap(finger);
    wait_for("closed by the mark again", || {
        rows(&c).is_empty().then_some(())
    });
    assert!(!c.state().control_center);

    c.tap(finger);
    wait_for("open again", || (rows(&c).len() == 2).then_some(()));
    system.login_closing("13");
    wait_for("a closing session is no login", || {
        (rows(&c) == ["10월 12일 09:31 alice@fe80::1"]).then_some(())
    });
    system.logout("14");
    wait_for("no mark with no login", || (!marked(&c)).then_some(()));
    assert!(rows(&c).is_empty(), "the menu goes with the mark");

    system.login(Login {
        id: "15",
        since: before(60),
        ..JH
    });
    wait_for("the mark again", || marked(&c).then_some(()));
    c.wait_still();
    assert!(rows(&c).is_empty(), "a new login opens no menu");
}

const ALWAYS: &str = "version = 1\n[top_bar]\nssh = \"always\"\n";
const DAY: i64 = 86_400;

/// How far apart the channels of the mark's most coloured pixel are.
fn colour(c: &Compositor) -> u8 {
    c.wait_still();
    let (x, w) = mark(c);
    let shot = c.screenshot();
    (x as usize..(x + w) as usize)
        .flat_map(|x| (4..28).map(move |y| (x, y)))
        .map(|p| {
            let [r, g, b] = shot.pixel(p);
            r.max(g).max(b) - r.min(g).min(b)
        })
        .max()
        .unwrap()
}

#[test]
fn the_mark_is_there_unless_told_otherwise() {
    let c = Compositor::start("1280x800");
    assert!(
        !c.state().status.iter().any(|s| s.starts_with("ssh")),
        "what the tests set"
    );
    c.settings_write_bare("version = 1\n");
    wait_for("the dimmed mark by default", || {
        (c.state().status.first()? == "ssh-idle").then_some(())
    });
}

#[test]
fn with_no_login_the_mark_is_dimmed_and_reads_the_past_ones() {
    let (c, system) = with_config("past", ALWAYS);
    wait_for("the dimmed mark", || {
        (c.state().status.first()? == "ssh-idle").then_some(())
    });
    record(
        &c,
        &[
            Wtmp::Login(21, "alice", "fe80::1", ago(DAY + 600)),
            Wtmp::Logout(21, ago(DAY + 600 - 5400)),
            Wtmp::Login(22, "jh", "192.168.0.5", ago(7200)),
            Wtmp::Logout(22, ago(7195)),
            Wtmp::Login(23, "jh", "nas.local", ago(3600)),
        ],
    );
    press_mark(&c);
    let past = [
        "08:41 jh@nas.local",
        "07:41 jh@192.168.0.5 · 1분 미만",
        "10월 12일 09:31 alice@fe80::1 · 1시간 30분",
    ];
    wait_for("the past logins, the newest first", || {
        (lines(&c) == past).then_some(())
    });
    assert!(!c.state().control_center);

    // The login of the record that has no end is the one logind has: told once.
    system.login(Login {
        id: "23",
        user: "jh",
        host: "nas.local",
        remote: true,
        since: before(3600),
    });
    wait_for("the login there now over the past ones", || {
        (lines(&c) == ["08:41 jh@nas.local", PAST, past[1], past[2]]).then_some(())
    });
    assert!(marked(&c));

    let mut ended = fs::read(c.machine("/var/log/wtmp")).unwrap();
    ended.extend(wtmp(&[Wtmp::Logout(23, ago(0))]));
    fs::write(c.machine("/var/log/wtmp"), ended).unwrap();
    system.logout("23");
    wait_for("the one that went among the past ones", || {
        (lines(&c) == ["08:41 jh@nas.local · 1시간", past[1], past[2]]).then_some(())
    });
    assert!(!marked(&c));

    c.configure(&ALWAYS.replace("always", "connected"));
    wait_for("no mark and no menu once only logins are marked", || {
        let s = c.state();
        (s.ssh_menu.is_empty() && !s.status.iter().any(|m| m.starts_with("ssh"))).then_some(())
    });
    c.configure(ALWAYS);
    wait_for("the mark again", || {
        (c.state().status.first()? == "ssh-idle").then_some(())
    });
    c.wait_still();
    assert!(lines(&c).is_empty(), "the mark again opens no menu");
}

#[test]
fn a_record_without_logins_and_none_at_all_read_differently() {
    let c = Compositor::new("1280x800").config(ALWAYS).start();
    press_mark(&c);
    wait_for("no record", || {
        (lines(&c) == ["접속 기록을 읽을 수 없음"]).then_some(())
    });
    press_mark(&c);
    wait_for("closed", || lines(&c).is_empty().then_some(()));
    record(&c, &[]);
    press_mark(&c);
    wait_for("no login in the record", || {
        (lines(&c) == ["지난 접속 없음"]).then_some(())
    });
}

#[test]
fn the_logins_there_now_take_the_room_first() {
    let (c, system) = with_config("room", ALWAYS);
    let many: Vec<Wtmp> = (0..40)
        .map(|i| Wtmp::Login(100 + i, "jh", "10.0.0.1", ago(DAY - i as i64 * 60)))
        .collect();
    record(&c, &many);
    press_mark(&c);
    wait_for("the last of many", || (lines(&c).len() == 8).then_some(()));
    for id in ["1", "2", "3", "4", "5", "6", "7", "8", "9"] {
        system.login(Login {
            id,
            user: "jh",
            host: "10.0.0.2",
            remote: true,
            since: before(60),
        });
    }
    wait_for("every login there now", || {
        (rows(&c).len() == 9 && lines(&c).len() > 10).then_some(())
    });
    let menu = c.state().ssh_menu;
    let [_, y, _, h] = menu.last().unwrap().rect;
    assert!(y + h <= 800, "in the display: {y} {h}");
}

#[test]
fn a_lock_takes_the_menu_away() {
    let c = Compositor::new("1280x800").config(ALWAYS).start();
    record(&c, &[Wtmp::Login(21, "alice", "fe80::1", ago(600))]);
    press_mark(&c);
    wait_for("the menu", || (lines(&c).len() == 1).then_some(()));
    c.action(subline_ipc::Action::Lock);
    wait_for("locked", || c.state().locked.then_some(()));
    assert!(lines(&c).is_empty());
    c.click();
    c.wait_still();
    assert!(lines(&c).is_empty(), "no menu under a lock");
}

#[test]
fn the_dimmed_mark_has_no_colour_in_a_dark_look_and_a_light_one() {
    for look in ["default", "paper"] {
        let config = format!("{ALWAYS}[appearance]\nlook = \"{look}\"\n");
        let (c, system) = with_config(look, &config);
        wait_for("the dimmed mark", || {
            (c.state().status.first()? == "ssh-idle").then_some(())
        });
        let idle = colour(&c);
        assert!(idle < 40, "{look}: grey, not {idle}");
        system.login(JH);
        wait_for("the lit mark", || marked(&c).then_some(()));
        let lit = colour(&c);
        assert!(lit > 100, "{look}: lit, not {lit}");
    }
}
