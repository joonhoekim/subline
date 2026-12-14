//! The SSH mark: while logind has a session from another machine the top bar marks it, and the mark
//! opens a menu that reads the logins. logind is the fake system's; its clock is the tests' (UTC).

mod common;
#[path = "common/services.rs"]
mod services;

use std::{fs, path::Path};

use common::{CLOCK, Compositor, wait_for};
use services::{Login, System};

fn with_system(name: &str) -> (Compositor, System) {
    let dir = std::env::temp_dir().join(format!("subline-ssh-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let system = System::start(&dir);
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new("1280x800")
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    (c, system)
}

/// `seconds` before the tests' clock, as logind tells a session's start.
fn before(seconds: u64) -> u64 {
    (CLOCK.parse::<u64>().unwrap() - seconds) * 1_000_000
}

fn marked(c: &Compositor) -> bool {
    c.state().status.iter().any(|s| s == "ssh")
}

fn rows(c: &Compositor) -> Vec<String> {
    c.state().ssh_menu.into_iter().map(|r| r.name).collect()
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
