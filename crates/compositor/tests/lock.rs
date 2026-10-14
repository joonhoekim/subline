//! The own lock screen: pulled up or tapped, the password typed on the on-screen keyboard or a
//! keyboard and checked by a stand-in for PAM (SUBLINE_TEST_PASSWORD, headless only); a wrong
//! one shakes and clears, too many wait; a failed lock stays black; a lock client gets the
//! on-screen keyboard from the bottom edge.

mod common;

use std::{path::Path, sync::atomic::Ordering, time::Duration};

use common::{Compositor, keys, shell::TestLock, wait_for};
use subline_ipc::{Action, PowerHook, Request, ShellState};

const PASSWORD: &str = "qwe";

fn start(args: &[&str], config: Option<&str>) -> Compositor {
    Compositor::start_custom("952x1520", 0, args, &[("SUBLINE_TEST_PASSWORD", Path::new(PASSWORD))], config)
}

fn locked(c: &Compositor) -> ShellState {
    c.action(Action::Lock);
    wait_for("the lock shown", || Some(c.state()).filter(|s| s.locked && s.power.lock == "locked"))
}

fn unlock(s: &ShellState) -> &str {
    s.power.unlock.as_deref().unwrap_or("")
}

fn key(c: &Compositor, code: u32) {
    c.send(Request::Key { code, pressed: true });
    c.send(Request::Key { code, pressed: false });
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
    assert_eq!((s.power.holder.as_deref(), unlock(&s)), (Some("own"), "locked"));
    assert!(!s.osk, "the keyboard waits for the panel");
    c.tap((0.5, 0.45));
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    assert_eq!(unlock(&c.state()), "typing");

    type_on_keys(&c, "qw");
    let s = wait_for("the wrong one turned down", || Some(c.state()).filter(|s| s.power.tries == 1));
    assert!(s.locked);
    let s = wait_for("typing again, cleared", || Some(c.state()).filter(|s| unlock(s) == "typing"));
    assert_eq!(s.power.typed, 0);

    for ch in PASSWORD.chars() {
        c.tap(keys::letter(ch));
    }
    assert_eq!(c.state().power.typed, 3, "a dot a character");
    c.tap(keys::at(2, 13.875));
    let s = wait_for("unlocked", || Some(c.state()).filter(|s| !s.locked));
    assert_eq!(s.power.lock, "unlocked");
    c.wait_still();
    assert!(!c.state().osk, "the keyboard goes with the lock");
}

#[test]
fn a_physical_keyboard_types_without_the_on_screen_one() {
    let c = start(&["--physical-keyboard"], None);
    locked(&c);
    key(&c, 16);
    let s = c.state();
    assert_eq!((unlock(&s), s.power.typed, s.osk), ("typing", 1, false), "any key brings the panel up, a letter is typed");
    key(&c, 14);
    assert_eq!(c.state().power.typed, 0, "backspace");
    key(&c, 1);
    assert_eq!(unlock(&c.state()), "locked", "Esc puts it down");
    for code in [16, 17, 18, 28] {
        key(&c, code);
    }
    wait_for("unlocked", || (!c.state().locked).then_some(()));
}

#[test]
fn too_many_wrong_passwords_wait() {
    let c = start(&["--physical-keyboard"], Some("version = 1\n[lock]\nretry = 2\nretry_wait = 30\n"));
    locked(&c);
    for _ in 0..2 {
        wait_for("ready to type", || matches!(unlock(&c.state()), "typing" | "locked").then_some(()));
        key(&c, 30);
        key(&c, 28);
        std::thread::sleep(Duration::from_millis(50));
    }
    wait_for("waiting", || (unlock(&c.state()) == "waiting").then_some(()));
    key(&c, 16);
    assert_eq!(c.state().power.typed, 0, "nothing typed while it waits");
    assert_eq!(c.state().power.tries, 2);
}

#[test]
fn a_pull_from_the_bottom_follows_the_finger() {
    let c = start(&[], None);
    locked(&c);
    let probe = (476, 1500);
    assert_eq!(c.screenshot().pixel(probe), [0, 0, 0], "black under the hint");
    // Held halfway up: the dark keyboard follows the finger, nothing springs.
    c.replay_events(&[(0, 0, "down", (0.5, 0.999)), (16_000, 0, "motion", (0.5, 0.97)), (32_000, 0, "motion", (0.5, 0.93)), (48_000, 0, "motion", (0.5, 0.9))]);
    let s = c.state();
    assert!(!s.osk && unlock(&s) == "locked", "not let go yet");
    assert_ne!(c.screenshot().pixel(probe), [0, 0, 0], "the keyboard under the finger");
    c.replay_events(&[(64_000, 0, "motion", (0.5, 0.8)), (300_000, 0, "up", (0.5, 0.8))]);
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    assert_eq!(unlock(&c.state()), "typing");
    // Pulled down again, it goes with what was typed.
    c.tap(keys::letter('a'));
    assert_eq!(c.state().power.typed, 1);
    c.replay_events(&[(400_000, 1, "down", (0.5, 0.3)), (416_000, 1, "motion", (0.5, 0.4)), (432_000, 1, "motion", (0.5, 0.6)), (700_000, 1, "up", (0.5, 0.6))]);
    let s = wait_for("down again", || Some(c.state()).filter(|s| unlock(s) == "locked"));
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
    assert!([(476, 760), (100, 200), (476, 1500)].iter().all(|p| shot.pixel(*p) == [0, 0, 0]), "black");
    for code in [16, 28] {
        key(&c, code);
    }
    assert!(c.state().locked, "no typing past it");
    let reply = subline_ipc::Socket::connect_to(&c.ipc).unwrap().send(&Request::Action(Action::Overview)).unwrap();
    assert!(reply.is_err(), "no shell actions past it");
    for code in [29, 56, 14] {
        c.send(Request::Key { code, pressed: true });
    }
    assert!(c.wait_exit(), "the way out is ending the session");
}

#[test]
fn the_own_lock_is_not_taken_by_a_client() {
    let c = start(&[], None);
    locked(&c);
    let client = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("the client refused", || client.finished.load(Ordering::Relaxed).then_some(()));
    assert_eq!(c.state().power.holder.as_deref(), Some("own"));
}

#[test]
fn lock_command_waits_for_its_client_and_the_own_lock_stands_in_without_it() {
    let c = start(&[], Some("version = 1\n[lock]\ncommand = \"true\"\n"));
    c.action(Action::Lock);
    assert_eq!(c.state().power.holder.as_deref(), Some("waiting"));
    assert_eq!(c.screenshot().pixel((476, 760)), [0, 0, 0], "black until the client draws");
    let client = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("the client holds it", || client.locked.load(Ordering::Relaxed).then_some(()));
    assert_eq!(c.state().power.holder.as_deref(), Some("client"));
    client.unlock();
    wait_for("unlocked", || (!c.state().locked).then_some(()));

    c.action(Action::Lock);
    let s = wait_for("the own lock standing in", || Some(c.state()).filter(|s| s.power.holder.as_deref() == Some("standing-in")));
    assert!(s.locked);
}

#[test]
fn a_lock_client_gets_the_keyboard_from_the_bottom_edge() {
    let c = start(&[], None);
    let lock = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("locked", || lock.locked.load(Ordering::Relaxed).then_some(()));
    assert!(!c.state().osk);
    c.replay_events(&[(0, 0, "down", (0.5, 0.999)), (16_000, 0, "motion", (0.5, 0.95)), (32_000, 0, "motion", (0.5, 0.85)), (48_000, 0, "motion", (0.5, 0.75)), (300_000, 0, "up", (0.5, 0.75))]);
    wait_for("the keyboard over the lock surface", || c.state().osk.then_some(()));
    c.wait_still();
    c.tap(keys::letter('a'));
    wait_for("the key at the lock client", || lock.input.keys.lock().unwrap().contains(&(30, true)).then_some(()));
    lock.unlock();
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    c.wait_still();
    assert!(!c.state().osk, "and down with the lock");
}

#[test]
fn the_unlock_hook_is_for_the_own_lock_only() {
    let c = start(&[], None);
    let lock = TestLock::lock(&c.wayland, 0xff00ff00);
    wait_for("locked", || lock.locked.load(Ordering::Relaxed).then_some(()));
    c.send(Request::Power(PowerHook::Unlock));
    assert!(c.state().locked, "a live client's lock is its own to let go");
    lock.unlock();
    wait_for("unlocked", || (!c.state().locked).then_some(()));
}

#[test]
fn no_hangul_behind_the_lock() {
    let c = start(&["--physical-keyboard"], None);
    let before = c.state().osk_hangul;
    key(&c, 100);
    assert_ne!(c.state().osk_hangul, before, "right Alt as Hangul (korean:ralt_hangul) switches before the lock");
    if before {
        key(&c, 100);
    }
    assert!(c.state().osk_hangul);
    let s = locked(&c);
    assert!(!s.osk_hangul, "a password is Latin");
    key(&c, 100);
    assert!(!c.state().osk_hangul);
    for code in [16, 17, 18, 28] {
        key(&c, code);
    }
    let s = wait_for("unlocked by the Latin password", || Some(c.state()).filter(|s| !s.locked));
    assert!(s.osk_hangul, "Hangul again, as before the lock");

    let c = start(&[], None);
    locked(&c);
    c.tap((0.5, 0.45));
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    assert!(!c.state().osk_hangul);
    c.tap(keys::at(4, 3.875));
    assert!(!c.state().osk_hangul, "한/영 does nothing behind the lock");
    type_on_keys(&c, PASSWORD);
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    c.wait_still();
    // The keyboard went with the lock; called up again, 한/영 switches.
    c.action(Action::ToggleKeyboard);
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    let before = c.state().osk_hangul;
    c.tap(keys::at(4, 3.875));
    assert_ne!(c.state().osk_hangul, before, "and once unlocked it switches");
}

#[test]
fn the_panel_goes_down_left_alone_as_lock_panel_idle_says() {
    let advance = |c: &Compositor, ms| c.send(Request::Power(PowerHook::Advance { ms }));
    let c = start(&["--physical-keyboard"], None);
    locked(&c);
    key(&c, 16);
    advance(&c, 25_000);
    let s = c.state();
    assert_eq!((unlock(&s), s.power.typed), ("typing", 1), "0: only the screen going off puts it down");

    let c = start(&["--physical-keyboard"], Some("version = 1\n[lock]\npanel_idle = 10\n"));
    locked(&c);
    key(&c, 16);
    advance(&c, 6_000);
    key(&c, 17);
    advance(&c, 6_000);
    let s = c.state();
    assert_eq!((unlock(&s), s.power.typed), ("typing", 2), "a key counts again");
    advance(&c, 5_000);
    let s = c.state();
    assert_eq!((unlock(&s), s.power.typed), ("locked", 0), "down, and what was typed gone");
    assert!(s.locked);
}
