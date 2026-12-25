//! The own lock screen: pulled up or tapped, the password typed on the on-screen keyboard or a
//! keyboard and checked by a stand-in for PAM (SUBLINE_TEST_PASSWORD, headless only); a wrong
//! one shakes and clears, too many wait; a failed lock stays black; a lock client gets the
//! on-screen keyboard from the bottom edge.

mod common;

use std::{path::Path, sync::atomic::Ordering, time::Duration};

use common::{Compositor, keys, shell::TestLock, wait_for};
use subline_ipc::{Action, Event, FeedbackKind, PowerHook, Request, Response, ShellState, Socket};

const PASSWORD: &str = "qwe";

fn start(args: &[&str], config: Option<&str>) -> Compositor {
    Compositor::korean("952x1520")
        .args(args)
        .envs(&[("SUBLINE_TEST_PASSWORD", Path::new(PASSWORD))])
        .config(config.unwrap_or("version = 1\n"))
        .start()
}

fn locked(c: &Compositor) -> ShellState {
    c.action(Action::Lock);
    wait_for("the lock shown", || {
        Some(c.state()).filter(|s| s.locked && s.power.lock == "locked")
    })
}

fn unlock(s: &ShellState) -> &str {
    s.power.unlock.as_deref().unwrap_or("")
}

/// Taps letters on the on-screen keyboard, then its Enter.
fn type_on_keys(c: &Compositor, text: &str) {
    for ch in text.chars() {
        c.tap(keys::letter(ch));
    }
    c.tap(keys::at(2, 13.875));
}

#[test]
fn a_tap_brings_up_the_keyboard_and_the_password_unlocks() {
    let c = start(&[], None);
    let s = locked(&c);
    assert_eq!(
        (s.power.holder.as_deref(), unlock(&s)),
        (Some("own"), "locked")
    );
    assert!(!s.osk, "the keyboard waits for the panel");
    c.tap((0.5, 0.45));
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    assert_eq!(unlock(&c.state()), "typing");

    type_on_keys(&c, "qw");
    let s = wait_for("the wrong one turned down", || {
        Some(c.state()).filter(|s| s.power.tries == 1)
    });
    assert!(s.locked);
    let s = wait_for("typing again, cleared", || {
        Some(c.state()).filter(|s| unlock(s) == "typing")
    });
    assert_eq!(s.power.typed, 0);

    for ch in PASSWORD.chars() {
        c.tap(keys::letter(ch));
    }
    assert_eq!(c.state().power.typed, 3, "a dot a character");
    c.tap((0.5, 0.52));
    let s = wait_for("unlocked", || Some(c.state()).filter(|s| !s.locked));
    assert_eq!(s.power.lock, "unlocked");
    c.wait_still();
    assert!(!c.state().osk, "the keyboard goes with the lock");
}

#[test]
fn the_own_lock_has_its_keyboard_whatever_the_shell_is_told() {
    // With the shell's keyboard turned off there is no other to unlock with.
    let c = start(&[], Some("version = 1\n[shell]\nosk = false\n"));
    locked(&c);
    c.tap((0.5, 0.45));
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    type_on_keys(&c, PASSWORD);
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    c.wait_still();
    assert!(!c.state().osk, "and it stays off in the session");

    // A keyboard counted as attached keeps it down until the panel is tapped for it.
    let c = start(&["--physical-keyboard"], None);
    locked(&c);
    c.send(Request::KeyTap { code: 30 });
    let s = wait_for("typing on the keyboard", || {
        Some(c.state()).filter(|s| unlock(s) == "typing")
    });
    assert!(!s.osk);
    c.wait_still();
    c.tap((0.5, 0.3));
    wait_for("the keyboard called by a tap on the panel", || {
        c.state().osk.then_some(())
    });
}

#[test]
fn the_power_menu_in_the_corner_sleeps_and_powers_off_when_held() {
    let c = start(&[], None);
    locked(&c);
    let at = |name: &str| {
        let r = wait_for(name, || {
            c.state()
                .lock_power?
                .into_iter()
                .find(|h| h.name == name)
                .map(|h| h.rect)
        });
        c.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        ))
    };
    assert_eq!(
        c.state().lock_power.map(|hits| hits.len()),
        Some(1),
        "only its button until asked"
    );
    c.pointer_to(at("button"));
    c.click();
    at("poweroff");
    c.click();
    wait_for("the mouse opens the menu and puts it away", || {
        (c.state().lock_power?.len() == 1).then_some(())
    });
    assert_eq!(unlock(&c.state()), "locked");
    c.tap(at("button"));
    let row = at("poweroff");
    assert_eq!(
        unlock(&c.state()),
        "locked",
        "the button's finger is not the unlock panel's"
    );
    c.keep_still("lock-power");

    // A tap does nothing: each is held.
    c.tap(row);
    c.wait_still();
    assert_eq!(c.state().power.system, None);
    assert!(
        c.state().locked && c.state().lock_power.is_some_and(|hits| hits.len() == 4),
        "the menu stays"
    );

    let suspend = at("suspend");
    c.replay_events(&[(0, 0, "down", suspend)]);
    wait_for("asleep once held", || {
        (c.state().power.suspends == 1).then_some(())
    });
    c.replay_events(&[(700_000, 0, "up", suspend)]);
    assert!(c.state().locked, "still locked");
    assert_eq!(
        c.state().lock_power.map(|hits| hits.len()),
        Some(1),
        "the menu went with it"
    );

    c.tap(at("button"));
    let row = at("poweroff");
    c.replay_events(&[(0, 0, "down", row)]);
    wait_for("power off asked for", || {
        (c.state().power.system.as_deref() == Some("power-off")).then_some(())
    });
    c.replay_events(&[(700_000, 0, "up", row)]);

    // Turned off in the settings, it is not there.
    let c = start(&[], Some("version = 1\n[lock]\npower_menu = false\n"));
    locked(&c);
    assert_eq!(c.state().lock_power, None);
}

#[test]
fn the_rotation_lock_is_set_from_the_lock_screen() {
    let c = start(&[], None);
    assert_eq!(c.state().lock_rotation, None, "not before it is locked");
    locked(&c);
    let button = |c: &Compositor| {
        let r = wait_for("the rotation lock's button", || c.state().lock_rotation);
        c.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        ))
    };
    let power = c.state().lock_power.unwrap()[0].rect;
    let beside = c.state().lock_rotation.unwrap();
    assert!(
        beside[0] + beside[2] < power[0] && beside[1] == power[1],
        "left of the power button: {beside:?} {power:?}"
    );
    assert!(!c.state().rotation_lock, "unlocked until set");
    c.tap(button(&c));
    assert!(
        !c.state().rotation_lock && unlock(&c.state()) == "locked",
        "with no accelerometer the button is there and does nothing"
    );
    c.send(Request::Sensor("normal".into()));
    c.tap(button(&c));
    wait_for("rotation locked by a tap", || {
        c.state().rotation_lock.then_some(())
    });
    assert_eq!(
        unlock(&c.state()),
        "locked",
        "the button's finger is not the unlock panel's"
    );
    c.tap(button(&c));
    wait_for("and unlocked by the next", || {
        (!c.state().rotation_lock).then_some(())
    });
    assert!(c.state().locked);

    // Without the power menu it takes the menu's button's place.
    let c = start(&[], Some("version = 1\n[lock]\npower_menu = false\n"));
    locked(&c);
    assert_eq!(wait_for("the button", || c.state().lock_rotation), power);
}

#[test]
fn a_physical_keyboard_types_without_the_on_screen_one() {
    let c = start(&["--physical-keyboard"], None);
    locked(&c);
    c.key(16);
    let s = c.state();
    assert_eq!(
        (unlock(&s), s.power.typed, s.osk),
        ("typing", 1, false),
        "any key brings the panel up, a letter is typed"
    );
    c.key(14);
    assert_eq!(c.state().power.typed, 0, "backspace");
    c.key(1);
    assert_eq!(unlock(&c.state()), "locked", "Esc puts it down");
    for code in [16, 17, 18, 28] {
        c.key(code);
    }
    wait_for("unlocked", || (!c.state().locked).then_some(()));
}

#[test]
fn too_many_wrong_passwords_wait() {
    let c = start(
        &["--physical-keyboard"],
        Some("version = 1\n[lock]\nretry = 2\nretry_wait = 30\n"),
    );
    locked(&c);
    for _ in 0..2 {
        wait_for("ready to type", || {
            matches!(unlock(&c.state()), "typing" | "locked").then_some(())
        });
        c.key(30);
        c.key(28);
        std::thread::sleep(Duration::from_millis(50));
    }
    wait_for("waiting", || {
        (unlock(&c.state()) == "waiting").then_some(())
    });
    c.key(16);
    assert_eq!(c.state().power.typed, 0, "nothing typed while it waits");
    assert_eq!(c.state().power.tries, 2);
}

#[test]
fn a_refusal_buzzes_and_the_unlock_ticks_twice() {
    let c = start(&["--physical-keyboard"], None);
    let mut events = Socket::connect_to(&c.ipc).unwrap();
    assert_eq!(
        events.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );
    locked(&c);
    let mut felt = |what: &str| {
        wait_for(what, || match events.read_event().ok()? {
            Event::Feedback {
                kind: FeedbackKind::Haptic,
                name,
                on,
            } if name != "key" => Some((name, on)),
            _ => None,
        })
    };
    common::swipe(&c, common::three_fingers(0, (0.5, 0.6), (0.2, 0.6), 160));
    assert_eq!(felt("a shell gesture refused"), ("buzz".to_owned(), true));
    wait_for("ready to type", || {
        matches!(unlock(&c.state()), "typing" | "locked").then_some(())
    });
    c.key(30);
    c.key(28);
    assert_eq!(felt("a wrong password"), ("buzz".to_owned(), true));
    wait_for("typing again", || {
        (unlock(&c.state()) == "typing").then_some(())
    });
    for code in [16, 17, 18, 28] {
        c.key(code);
    }
    assert_eq!(felt("unlocked"), ("double".to_owned(), true));
}

#[test]
fn a_pull_from_the_bottom_follows_the_finger() {
    let c = start(&[], None);
    locked(&c);
    let probe = (476, 1500);
    assert_eq!(
        c.screenshot().pixel(probe),
        [0, 0, 0],
        "black under the hint"
    );
    // Held halfway up: the dark keyboard follows the finger, nothing springs.
    c.replay_events(&[
        (0, 0, "down", (0.5, 0.999)),
        (16_000, 0, "motion", (0.5, 0.97)),
        (32_000, 0, "motion", (0.5, 0.93)),
        (48_000, 0, "motion", (0.5, 0.9)),
    ]);
    let s = c.state();
    assert!(!s.osk && unlock(&s) == "locked", "not let go yet");
    assert_ne!(
        c.screenshot().pixel(probe),
        [0, 0, 0],
        "the keyboard under the finger"
    );
    c.replay_events(&[
        (64_000, 0, "motion", (0.5, 0.8)),
        (300_000, 0, "up", (0.5, 0.8)),
    ]);
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    assert_eq!(unlock(&c.state()), "typing");
    // Pulled down again, it goes with what was typed.
    c.tap(keys::letter('a'));
    assert_eq!(c.state().power.typed, 1);
    c.replay_events(&[
        (400_000, 1, "down", (0.5, 0.3)),
        (416_000, 1, "motion", (0.5, 0.4)),
        (432_000, 1, "motion", (0.5, 0.6)),
        (700_000, 1, "up", (0.5, 0.6)),
    ]);
    let s = wait_for("down again", || {
        Some(c.state()).filter(|s| unlock(s) == "locked")
    });
    assert_eq!(s.power.typed, 0);
}

#[test]
fn a_failed_lock_stays_locked_and_black() {
    let mut c = start(&[], None);
    locked(&c);
    c.send(Request::Power(PowerHook::Break));
    let s = c.state();
    assert!(s.locked && s.power.holder.as_deref() == Some("broken"));
    let shot = c.screenshot();
    assert!(
        [(476, 760), (100, 200), (476, 1500)]
            .iter()
            .all(|p| shot.pixel(*p) == [0, 0, 0]),
        "black"
    );
    for code in [16, 28] {
        c.key(code);
    }
    assert!(c.state().locked, "no typing past it");
    let reply = subline_ipc::Socket::connect_to(&c.ipc)
        .unwrap()
        .send(&Request::action(Action::Overview))
        .unwrap();
    assert!(reply.is_err(), "no shell actions past it");
    for code in [29, 56, 14] {
        c.send(Request::Key {
            code,
            pressed: true,
        });
    }
    assert!(c.wait_exit(), "the way out is ending the session");
}

#[test]
fn the_own_lock_is_not_taken_by_a_client() {
    let c = start(&[], None);
    locked(&c);
    let client = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("the client refused", || {
        client.finished.load(Ordering::Relaxed).then_some(())
    });
    assert_eq!(c.state().power.holder.as_deref(), Some("own"));
}

#[test]
fn lock_command_waits_for_its_client_and_the_own_lock_stands_in_without_it() {
    let c = start(&[], Some("version = 1\n[lock]\ncommand = \"true\"\n"));
    c.action(Action::Lock);
    assert_eq!(c.state().power.holder.as_deref(), Some("waiting"));
    assert_eq!(
        c.screenshot().pixel((476, 760)),
        [0, 0, 0],
        "black until the client draws"
    );
    let client = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("the client holds it", || {
        client.locked.load(Ordering::Relaxed).then_some(())
    });
    assert_eq!(c.state().power.holder.as_deref(), Some("client"));
    client.unlock();
    wait_for("unlocked", || (!c.state().locked).then_some(()));

    c.action(Action::Lock);
    let s = wait_for("the own lock standing in", || {
        Some(c.state()).filter(|s| s.power.holder.as_deref() == Some("standing-in"))
    });
    assert!(s.locked);
}

#[test]
fn a_lock_client_gets_the_keyboard_from_the_bottom_edge() {
    let c = start(&[], None);
    let lock = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    assert!(!c.state().osk);
    c.replay_events(&[
        (0, 0, "down", (0.5, 0.999)),
        (16_000, 0, "motion", (0.5, 0.95)),
        (32_000, 0, "motion", (0.5, 0.85)),
        (48_000, 0, "motion", (0.5, 0.75)),
        (300_000, 0, "up", (0.5, 0.75)),
    ]);
    wait_for("the keyboard over the lock surface", || {
        c.state().osk.then_some(())
    });
    c.wait_still();
    c.tap(keys::letter('a'));
    wait_for("the key at the lock client", || {
        lock.input
            .keys
            .lock()
            .unwrap()
            .contains(&(30, true))
            .then_some(())
    });
    lock.unlock();
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    c.wait_still();
    assert!(!c.state().osk, "and down with the lock");
}

#[test]
fn the_unlock_hook_is_for_the_own_lock_only() {
    let c = start(&[], None);
    let lock = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    c.send(Request::Power(PowerHook::Unlock));
    assert!(
        c.state().locked,
        "a live client's lock is its own to let go"
    );
    lock.unlock();
    wait_for("unlocked", || (!c.state().locked).then_some(()));
}

#[test]
fn no_hangul_behind_the_lock() {
    let c = start(&["--physical-keyboard"], None);
    let before = c.state().language == "ko";
    c.key(100);
    assert_ne!(
        c.state().language == "ko",
        before,
        "right Alt switches before the lock"
    );
    if before {
        c.key(100);
    }
    assert!(c.state().language == "ko");
    let s = locked(&c);
    assert!(s.language != "ko", "a password is Latin");
    c.key(100);
    assert!(c.state().language != "ko");
    for code in [16, 17, 18, 28] {
        c.key(code);
    }
    let s = wait_for("unlocked by the Latin password", || {
        Some(c.state()).filter(|s| !s.locked)
    });
    assert!(s.language == "ko", "Hangul again, as before the lock");

    let c = start(&[], None);
    locked(&c);
    c.tap((0.5, 0.45));
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    assert!(c.state().language != "ko");
    c.tap(keys::at(4, 3.875));
    assert!(
        c.state().language != "ko",
        "한/영 does nothing behind the lock"
    );
    type_on_keys(&c, PASSWORD);
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    c.wait_still();
    // The keyboard went with the lock; up again over a window that takes text, 한/영 switches.
    let w = common::client::TestWindow::open_typing(&c.wayland, "test.typing", 0xff202020);
    wait_for("text input entered", || {
        w.text
            .entered
            .load(std::sync::atomic::Ordering::Relaxed)
            .then_some(())
    });
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    let before = c.state().language == "ko";
    c.tap(keys::at(4, 3.875));
    assert_ne!(
        c.state().language == "ko",
        before,
        "and once unlocked it switches"
    );
}

#[test]
fn the_panel_goes_down_left_alone_as_lock_panel_idle_says() {
    let advance = |c: &Compositor, ms| c.send(Request::Power(PowerHook::Advance { ms }));
    let c = start(&["--physical-keyboard"], None);
    locked(&c);
    c.key(16);
    advance(&c, 25_000);
    let s = c.state();
    assert_eq!(
        (unlock(&s), s.power.typed),
        ("typing", 1),
        "0: only the screen going off puts it down"
    );

    let c = start(
        &["--physical-keyboard"],
        Some("version = 1\n[lock]\npanel_idle = 10\n"),
    );
    locked(&c);
    c.key(16);
    advance(&c, 6_000);
    c.key(17);
    advance(&c, 6_000);
    let s = c.state();
    assert_eq!(
        (unlock(&s), s.power.typed),
        ("typing", 2),
        "a key counts again"
    );
    advance(&c, 5_000);
    let s = c.state();
    assert_eq!(
        (unlock(&s), s.power.typed),
        ("locked", 0),
        "down, and what was typed gone"
    );
    assert!(s.locked);
}

/// The styles there are, the built-in five and the example of one's own.
const STYLES: [&str; 6] = ["a", "b", "c", "d", "e", "thumb-dots"];

fn styled(style: &str, envs: &[(&str, &Path)], args: &[&str]) -> Compositor {
    let config = format!("version = 1\n[lock]\nstyle = \"{style}\"\n");
    let envs: Vec<(&str, &Path)> = std::iter::once(("SUBLINE_TEST_PASSWORD", Path::new(PASSWORD)))
        .chain(envs.iter().copied())
        .collect();
    let c = Compositor::new("952x1520")
        .args(args)
        .envs(&envs)
        .config(&config)
        .start();
    let dir = c.dir().join("subline/lock");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lock-styles/thumb-dots.toml"),
        dir.join("thumb-dots.toml"),
    )
    .unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lock-styles/minimal.toml"),
        dir.join("minimal.toml"),
    )
    .unwrap();
    c
}

/// How many pixels are not the colour of the top left corner.
fn drawn(shot: &common::Shot) -> usize {
    let ground = shot.pixel((0, 0));
    (0..shot.height)
        .step_by(4)
        .flat_map(|y| (0..shot.width).step_by(4).map(move |x| (x, y)))
        .filter(|p| shot.pixel(*p) != ground)
        .count()
}

#[test]
fn every_style_draws_its_own_and_unlocks_the_same_way() {
    let mut shots: Vec<(&str, common::Shot)> = Vec::new();
    for style in STYLES {
        let c = styled(style, &[], &[]);
        wait_for("the style read", || {
            (c.state().power.style == style).then_some(())
        });
        locked(&c);
        wait_for("drawn", || {
            (!c.state().power.texts.is_empty()).then_some(())
        });
        let shot = c.screenshot();
        assert!(drawn(&shot) > 200, "{style} draws something");
        c.keep(&format!("{style}-locked"));
        shots.push((style, shot));

        // Held halfway, then up: the same panel and keyboard in every style.
        c.replay_events(&[
            (0, 0, "down", (0.5, 0.999)),
            (16_000, 0, "motion", (0.5, 0.95)),
            (32_000, 0, "motion", (0.5, 0.9)),
        ]);
        c.keep(&format!("{style}-pulling"));
        c.replay_events(&[
            (48_000, 0, "motion", (0.5, 0.8)),
            (300_000, 0, "up", (0.5, 0.8)),
        ]);
        wait_for("the keyboard up", || c.state().osk.then_some(()));
        c.wait_still();
        c.tap(keys::letter('q'));
        c.tap(keys::letter('w'));
        assert_eq!(
            (unlock(&c.state()), c.state().power.typed),
            ("typing", 2),
            "{style}"
        );
        c.keep(&format!("{style}-unlocking"));
        c.tap(keys::letter('e'));
        c.tap(keys::at(2, 13.875));
        wait_for("unlocked", || (!c.state().locked).then_some(()));
    }
    let (_, e) = shots.iter().find(|(s, _)| *s == "e").unwrap();
    for (style, shot) in &shots {
        assert!(*style == "e" || !shot.same(e), "{style} is not e");
    }
}

#[test]
fn the_thumbs_style_keeps_to_the_bottom_left_turned_on_its_side() {
    let c = Compositor::new("1520x952")
        .rotation(90)
        .envs(&[("SUBLINE_TEST_PASSWORD", Path::new(PASSWORD))])
        .config("version = 1\n[lock]\nstyle = \"c\"\n")
        .start();
    locked(&c);
    wait_for("drawn", || {
        (!c.state().power.texts.is_empty()).then_some(())
    });
    c.wait_still();
    let shot = c.screenshot();
    assert!(
        shot.width > shot.height,
        "on its side: {}x{}",
        shot.width,
        shot.height
    );
    let ground = shot.pixel((0, shot.height - 1));
    let drawn_in = |xs: std::ops::Range<usize>| {
        (shot.height / 2..shot.height)
            .step_by(2)
            .flat_map(|y| xs.clone().step_by(2).map(move |x| (x, y)))
            .filter(|p| shot.pixel(*p) != ground)
            .count()
    };
    assert!(drawn_in(0..shot.width / 2) > 200, "the clock and its lines");
    assert_eq!(
        drawn_in(shot.width / 2..shot.width),
        0,
        "nothing in the other thumb's corner"
    );
}

#[test]
fn a_broken_style_shows_e_and_is_read_again_when_it_changes() {
    let c = styled("mine", &[], &["--physical-keyboard"]);
    let file = c.dir().join("subline/lock/mine.toml");
    locked(&c);
    assert_eq!(c.state().power.style, "e", "no file yet");
    std::fs::write(
        &file,
        "version = 1\n[[item]]\nkind = \"clock\"\nscript = \"rm -rf ~\"\n",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(c.state().power.style, "e", "broken: an unknown key");
    std::fs::write(
        &file,
        "version = 1\n[[item]]\nkind = \"text\"\ntext = \"first words\"\nanchor = \"center\"\n",
    )
    .unwrap();
    wait_for("read again", || {
        (c.state().power.style == "mine").then_some(())
    });
    wait_for("drawn", || {
        c.state()
            .power
            .texts
            .contains(&"first words".to_owned())
            .then_some(())
    });
    std::fs::write(
        &file,
        "version = 1\n[[item]]\nkind = \"text\"\ntext = \"other words\"\nanchor = \"center\"\n",
    )
    .unwrap();
    wait_for("drawn anew", || {
        c.state()
            .power
            .texts
            .contains(&"other words".to_owned())
            .then_some(())
    });
    c.keep("mine-locked");
    c.configure("version = 1\n[lock]\nstyle = \"minimal\"\n");
    wait_for("another chosen", || {
        (c.state().power.style == "minimal").then_some(())
    });
    c.keep("minimal-locked");
    c.key(16);
    c.keep("minimal-unlocking");
    c.configure("version = 1\n[lock]\nstyle = \"../../config\"\n");
    wait_for("never a path", || {
        (c.state().power.style == "e").then_some(())
    });
    for code in [14, 16, 17, 18, 28] {
        c.key(code);
    }
    wait_for("unlocked", || (!c.state().locked).then_some(()));
}

#[test]
fn only_b_shows_a_notification_title_and_only_when_asked_and_none_its_body() {
    let bus = common::Bus::start();
    let c = styled(
        "e",
        &[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))],
        &["--notifications"],
    );
    let notify = |summary: &str, body: &str| {
        wait_for("sent", || {
            let out = std::process::Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--dest",
                    "org.freedesktop.Notifications",
                    "--object-path",
                    "/org/freedesktop/Notifications",
                    "--method",
                    "org.freedesktop.Notifications.Notify",
                ])
                .args(["Chat", "0", "''", summary, body, "[]", "{}", "--", "-1"])
                .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
                .output()
                .ok()?;
            out.status.success().then_some(())
        })
    };
    notify("Title 51c9", "Body 7f3a");
    wait_for("the note", || {
        (!c.state().notification_list.is_empty()).then_some(())
    });
    locked(&c);
    let shows = |style: &str, summary: bool| {
        c.configure(&format!(
            "version = 1\n[lock]\nstyle = \"{style}\"\nnotification_summary = {summary}\n"
        ));
        wait_for(style, || (c.state().power.style == style).then_some(()));
        let texts = wait_for("drawn", || {
            Some(c.state().power.texts).filter(|t| !t.is_empty())
        })
        .join("\n");
        c.keep(&format!("{style}-summary-{summary}"));
        assert!(
            !texts.contains("7f3a") && !texts.contains("7F3A"),
            "{style}: never the body\n{texts}"
        );
        texts.contains("Title 51c9") || texts.contains("TITLE 51C9")
    };
    for style in ["a", "c", "d", "e", "thumb-dots", "minimal"] {
        assert!(!shows(style, true), "{style} shows no title");
    }
    assert!(!shows("b", false), "b without lock.notification_summary");
    assert!(shows("b", true), "b with it");
}

#[test]
fn the_lock_tells_what_events_and_the_song_are_called_unless_the_settings_hide_it() {
    let bus = common::Bus::start();
    let (_player, _conn) = common::media::Fake::start(&bus, "one", "Playing", "Song One");
    let c = styled(
        "e",
        &[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))],
        &["--notifications"],
    );
    common::calendar::sample(&c.data_home());
    wait_for("the player", || {
        c.state().media_player.is_some().then_some(())
    });
    locked(&c);
    // At the test clock's 09:41 the call at 12:00 is next; the review and the dinner follow.
    let texts = |style: &str, titles: bool, drawn: &str| {
        c.configure(&format!(
            "version = 1\n[lock]\nstyle = \"{style}\"\ntitles = {titles}\n"
        ));
        wait_for(style, || (c.state().power.style == style).then_some(()));
        let texts = wait_for(drawn, || {
            Some(c.state().power.texts).filter(|t| t.iter().any(|t| t.ends_with(drawn)))
        })
        .join("\n");
        c.keep(&format!("{style}-titles-{titles}"));
        texts
    };
    let named = |texts: &str| {
        ["New York call", "디자인 리뷰", "저녁 약속", "Song One"]
            .into_iter()
            .filter(|name| texts.contains(name))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        named(&texts("c", true, "12:00 New York call")),
        ["New York call"]
    );
    assert_eq!(
        named(&texts("d", true, "저녁 약속")),
        ["New York call", "디자인 리뷰", "저녁 약속"]
    );
    assert_eq!(named(&texts("b", true, "Song One")), ["Song One"]);
    for (style, drawn) in [("c", "12:00"), ("d", "18:30"), ("b", "재생 중")] {
        let texts = texts(style, false, drawn);
        assert!(
            named(&texts).is_empty(),
            "{style} without lock.titles\n{texts}"
        );
    }
    assert!(c.state().locked);
}

#[test]
fn a_notifications_time_on_the_lock_is_told_as_the_settings_say() {
    let bus = common::Bus::start();
    let c = styled(
        "b",
        &[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))],
        &["--notifications"],
    );
    bus.notify_as("Chat", 0, "Title", "Body", "[]");
    wait_for("the note", || {
        (!c.state().notification_list.is_empty()).then_some(())
    });
    locked(&c);
    let shows = |text: &str| c.state().power.texts.iter().any(|t| t == text);
    wait_for("the date and time it came", || {
        shows("261013-094100").then_some(())
    });
    c.configure(
        "version = 1\n[lock]\nstyle = \"b\"\n[notifications]\ntime_format = \"relative\"\n",
    );
    wait_for("how long ago instead", || shows("지금").then_some(()));
    assert!(!shows("261013-094100"));
    assert!(c.state().locked);
}

#[test]
fn b_works_the_player_without_unlocking() {
    let bus = common::Bus::start();
    let (player, _conn) = common::media::Fake::start(&bus, "one", "Playing", "Song One");
    let c = styled(
        "b",
        &[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))],
        &["--notifications"],
    );
    wait_for("the player", || {
        c.state().media_player.is_some().then_some(())
    });
    locked(&c);
    wait_for("the song shown", || {
        c.state()
            .power
            .texts
            .contains(&"Song One".to_owned())
            .then_some(())
    });
    c.keep("b-media");
    // The card at 58 % of 1520, its controls under two lines; play and pause the second.
    c.tap((324.0 / 952.0, 1002.0 / 1520.0));
    player.wait("PlayPause");
    let s = c.state();
    assert!(
        s.locked && unlock(&s) == "locked",
        "still locked, the panel down"
    );
    c.pointer_to((324.0 / 952.0, 1002.0 / 1520.0));
    c.click();
    wait_for("the mouse presses it too", || {
        let presses = player.calls.lock().unwrap();
        (presses
            .iter()
            .filter(|c| c.starts_with("PlayPause"))
            .count()
            == 2)
            .then_some(())
    });
    let s = c.state();
    assert!(s.locked && unlock(&s) == "locked");
    c.tap((0.5, 0.2));
    wait_for("elsewhere opens the panel", || {
        (unlock(&c.state()) == "typing").then_some(())
    });
}

/// Pictures of every style at the tablet's size in Korean, locked, pulled halfway and up with
/// three characters typed, with the study's morning around it (today's calendars, Discord's two
/// notifications that came while locked and Files' one from before, a song playing):
/// `SUBLINE_CHECK_SHOTS=<dir> cargo test -p subline --test lock -- --ignored pictures`.
#[test]
#[ignore]
fn pictures() {
    let Some(out) = std::env::var_os("SUBLINE_CHECK_SHOTS") else {
        return common::skipped("no SUBLINE_CHECK_SHOTS");
    };
    let out = Path::new(&out);
    std::fs::create_dir_all(out).unwrap();
    for style in STYLES.iter().chain(&["minimal"]) {
        let bus = common::Bus::start();
        let (_player, _conn) = common::media::Fake::start(&bus, "one", "Playing", "Song Title");
        let config =
            format!("version = 1\n[lock]\nstyle = \"{style}\"\nnotification_summary = true\n");
        let envs = [
            ("SUBLINE_TEST_PASSWORD", Path::new(PASSWORD)),
            ("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address)),
            ("LANGUAGE", Path::new("ko")),
        ];
        let c = Compositor::new("1904x3040@2")
            .args(&["--notifications"])
            .envs(&envs)
            .config(&config)
            .start();
        common::calendar::sample(&c.data_home());
        let dir = c.dir().join("subline/lock");
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["thumb-dots", "minimal"] {
            std::fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("../../tools/lock-styles/{file}.toml")),
                dir.join(format!("{file}.toml")),
            )
            .unwrap();
        }
        wait_for("the style read", || {
            (c.state().power.style == *style).then_some(())
        });
        let notify = |app: &str, summary: &str| {
            wait_for("sent", || {
                let out = std::process::Command::new("gdbus")
                    .args([
                        "call",
                        "--session",
                        "--dest",
                        "org.freedesktop.Notifications",
                        "--object-path",
                        "/org/freedesktop/Notifications",
                        "--method",
                        "org.freedesktop.Notifications.Notify",
                    ])
                    .args([app, "0", "''", summary, "body", "[]", "{}", "--", "-1"])
                    .env("DBUS_SESSION_BUS_ADDRESS", &bus.address)
                    .output()
                    .ok()?;
                out.status.success().then_some(())
            })
        };
        notify("Files", "내려받기 끝남");
        wait_for("the player", || {
            c.state().media_player.is_some().then_some(())
        });
        locked(&c);
        notify("Discord", "새 메시지");
        notify("Discord", "새 메시지 2개");
        wait_for("drawn", || {
            c.state()
                .power
                .texts
                .iter()
                .any(|t| {
                    t.to_lowercase().contains("discord")
                        || t.contains("Discord 2")
                        || t == "3"
                        || t.contains("알림 3")
                })
                .then_some(())
        });
        if ["c", "d", "e", "thumb-dots"].contains(style) {
            wait_for("today's calendars", || {
                c.state()
                    .power
                    .texts
                    .iter()
                    .any(|t| t.contains("12:00"))
                    .then_some(())
            });
        }
        let shot = |name: &str| {
            c.send(Request::Screenshot {
                path: out.join(format!("{style}-{name}.png")),
                output: None,
                rendition: subline_ipc::Rendition::Clean { cursor: true },
            })
        };
        shot("locked");
        c.replay_events(&[
            (0, 0, "down", (0.5, 0.999)),
            (16_000, 0, "motion", (0.5, 0.95)),
            (32_000, 0, "motion", (0.5, 0.88)),
        ]);
        shot("pulling");
        c.replay_events(&[
            (48_000, 0, "motion", (0.5, 0.75)),
            (300_000, 0, "up", (0.5, 0.75)),
        ]);
        wait_for("the keyboard up", || c.state().osk.then_some(()));
        c.wait_still();
        for ch in "qwe".chars() {
            c.tap(keys::letter(ch));
        }
        shot("unlocking");
    }
}

/// No pixel on `shot`, sampled every 8 px, is `color`.
fn nowhere(shot: &common::Shot, color: [u8; 3]) -> bool {
    (0..shot.height).step_by(8).all(|y| {
        (0..shot.width)
            .step_by(8)
            .all(|x| shot.pixel((x, y)) != color)
    })
}

#[test]
fn the_lock_covers_at_once_fades_in_over_black_and_fades_away_unlocked() {
    let c = start(&[], Some("version = 1\n[gesture]\nspring_omega = 8\n"));
    let w = common::client::TestWindow::open(&c.wayland, "test.a", 0xffff00ff);
    wait_for("the window drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    c.wait_still();
    assert!(!nowhere(&c.screenshot(), [255, 0, 255]), "the window shows");

    c.action(Action::Lock);
    // From the first frame the lock is up, nothing of the session shows, however far the lock
    // screen has faded in over its black.
    let s = wait_for("locked", || Some(c.state()).filter(|s| s.locked));
    assert!(
        s.power.lock_shown < 1000,
        "it fades in: {}",
        s.power.lock_shown
    );
    assert!(
        nowhere(&c.screenshot(), [255, 0, 255]),
        "the session covered at once"
    );
    c.wait_still();
    assert_eq!(c.state().power.lock_shown, 1000);

    c.send(Request::Power(PowerHook::Unlock));
    let s = c.state();
    assert!(!s.locked);
    assert!(s.power.lock_shown > 0, "it fades away over the session");
    c.wait_still();
    assert_eq!(c.state().power.lock_shown, 0);
    assert!(
        !nowhere(&c.screenshot(), [255, 0, 255]),
        "the window shows again"
    );
}

#[test]
fn fingers_held_on_a_window_are_cancelled_by_the_lock() {
    let c = start(&[], None);
    let w = common::client::TestWindow::open(&c.wayland, "test.held", 0xff3333cc);
    wait_for("the window", || {
        (c.focused_app()? == "test.held").then_some(())
    });
    wait_for("first buffer", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    c.wait_still();
    let events: Vec<_> = [(0, 0, "down", (0.4, 0.5)), (0, 1, "down", (0.6, 0.5))]
        .into_iter()
        .chain((1..=6).map(|i| (i * 16_000, 1, "motion", (0.6, 0.5 + i as f64 * 0.01))))
        .collect();
    c.replay_events(&events);
    wait_for("the app has the fingers", || {
        (w.touch.downs.load(Ordering::Relaxed) == 2).then_some(())
    });
    locked(&c);
    wait_for("the app hears its touch cancelled", || {
        (w.touch.cancels.load(Ordering::Relaxed) == 1).then_some(())
    });
}

#[test]
fn a_check_that_dies_is_a_wrong_password() {
    let c = Compositor::new("952x1520")
        .args(&["--physical-keyboard"])
        .envs(&[("SUBLINE_TEST_CHECK_DIES", Path::new("1"))])
        .config("version = 1\n")
        .start();
    locked(&c);
    wait_for("ready to type", || {
        matches!(unlock(&c.state()), "typing" | "locked").then_some(())
    });
    c.key(30);
    c.key(28);
    let s = wait_for("an answer", || {
        Some(c.state()).filter(|s| s.power.tries == 1)
    });
    assert!(s.locked);
    assert_ne!(unlock(&s), "checking");
}
