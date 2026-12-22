//! The power policy driven from outside, without waiting or sleeping: the hooks move its clock
//! on and stand in for logind; what is asked of logind is asked of the test's own.

mod common;
#[path = "common/services.rs"]
mod services;

use std::{fs, path::Path};

use common::{Compositor, wait_for};
use services::{Inhibitor, System};
use subline_ipc::{PowerHook, Request, ShellState, SwitchKind};

fn power(c: &Compositor) -> subline_ipc::PowerState {
    c.state().power
}

fn locked_own(s: &ShellState) -> bool {
    s.locked && s.power.holder.as_deref() == Some("own")
}

#[test]
fn idle_dims_then_blanks_then_locks() {
    let c = Compositor::start("1520x952");
    for (path, text) in [
        ("sys/class/backlight/panel/max_brightness", "1000\n"),
        ("sys/class/backlight/panel/brightness", "500\n"),
    ] {
        let file = c.machine(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let bright = wait_for("the backlight read", || c.state().brightness);
    assert_eq!(power(&c).screen, "on");
    // Real time passes too, while the backlight is read: well before, then past the dimming.
    c.advance(240.0);
    assert_eq!(power(&c).screen, "on");
    c.advance(30.0);
    let s = c.state();
    assert_eq!(s.power.screen, "dim", "thirty seconds before going off");
    assert!(
        s.brightness.unwrap() < bright,
        "dimmed: {:?} from {bright}",
        s.brightness
    );
    c.advance(30.0);
    let s = c.state();
    assert!(s.screen_off && s.power.screen == "off");
    assert_eq!(
        s.brightness,
        Some(bright),
        "the brightness back behind the dark screen"
    );
    assert!(!s.locked, "not yet: lock.after_off");
    c.advance(5.0);
    let s = c.state();
    assert!(locked_own(&s), "{:?}", s.power);
    assert_eq!(
        s.power.lock, "locked",
        "with the screen off nothing from before shows"
    );
}

#[test]
fn dimming_never_brightens_a_backlight_below_the_dimmest() {
    let c = Compositor::start("1520x952");
    for (path, text) in [
        ("sys/class/backlight/panel/max_brightness", "1000\n"),
        ("sys/class/backlight/panel/brightness", "500\n"),
    ] {
        fs::write(c.machine(path), text).unwrap();
    }
    wait_for("the backlight read", || c.state().brightness);
    c.send(Request::Backlight(Some(3)));
    c.advance(270.0);
    let s = c.state();
    assert_eq!(s.power.screen, "dim");
    assert_eq!(s.brightness, Some(3), "not up to the dimmest");
    c.advance(30.0);
    assert_eq!(c.state().brightness, Some(3), "back behind the dark screen");
}

#[test]
fn input_before_the_lock_needs_no_password() {
    let c = Compositor::start("1520x952");
    c.advance(300.0);
    assert!(c.state().screen_off);
    c.pointer_by(4.0, 4.0);
    let s = c.state();
    assert!(!s.screen_off && !s.locked, "woken within lock.after_off");
    c.advance(10.0);
    assert!(!c.state().locked, "idle counts again from the input");
}

#[test]
fn the_power_key_blanks_and_locks_then_wakes_to_the_lock() {
    let c = Compositor::start("1520x952");
    c.send(Request::DeviceKey { code: 116 });
    let s = c.state();
    assert!(s.screen_off && locked_own(&s), "{:?}", s.power);
    c.send(Request::DeviceKey { code: 116 });
    let s = c.state();
    assert!(!s.screen_off && s.locked, "on again, to the lock screen");
    c.advance(30.0);
    assert!(
        c.state().screen_off,
        "the lock screen goes off after lock.idle_off"
    );
}

#[test]
fn the_power_key_can_only_blank() {
    let c = Compositor::new("1520x952")
        .config("version = 1\n[power]\nkey = \"off\"\n")
        .start();
    c.send(Request::DeviceKey { code: 116 });
    let s = c.state();
    assert!(s.screen_off && !s.locked);
    c.advance(6.0);
    assert!(c.state().locked, "then locks as idle does");
}

#[test]
fn a_lid_over_the_only_display_sleeps_and_beside_another_only_the_panel_goes() {
    let c = Compositor::start("1520x952");
    c.send(Request::OutputAdd {
        size: [1920, 1080],
        scale: None,
    });
    wait_for("two displays", || {
        (c.outputs().outputs.len() == 2).then_some(())
    });
    c.send(Request::Switch {
        switch: SwitchKind::Lid,
        on: true,
    });
    wait_for("the panel off", || {
        c.outputs().outputs.iter().any(|o| !o.enabled).then_some(())
    });
    let s = c.state();
    assert_eq!(
        (s.power.suspends, s.locked),
        (0, false),
        "another display shows: no sleep"
    );
    c.send(Request::Switch {
        switch: SwitchKind::Lid,
        on: false,
    });
    wait_for("the panel back", || {
        c.outputs().outputs.iter().all(|o| o.enabled).then_some(())
    });
    let name = c
        .outputs()
        .outputs
        .iter()
        .find(|o| !o.primary)
        .unwrap()
        .name
        .clone();
    c.send(Request::OutputRemove { name });
    wait_for("one display", || {
        (c.outputs().outputs.len() == 1).then_some(())
    });
    c.send(Request::Switch {
        switch: SwitchKind::Lid,
        on: true,
    });
    let s = wait_for("asked to sleep", || {
        Some(c.state()).filter(|s| s.power.suspends == 1)
    });
    assert!(s.locked, "locked first, as lock.on_sleep says");
}

#[test]
fn sleep_waits_for_the_lock_to_show() {
    let c = Compositor::start("1520x952");
    assert!(power(&c).sleep_delay, "the delay is held while awake");
    c.send(Request::Power(PowerHook::PrepareForSleep(true)));
    let s = wait_for("asleep", || {
        Some(c.state()).filter(|s| s.power.sleep == "asleep")
    });
    assert!(
        locked_own(&s) && s.power.lock == "locked",
        "the lock showed first: {:?}",
        s.power
    );
    assert!(!s.power.sleep_delay, "let go once it showed");
    assert!(
        s.screen_off && s.power.screen == "off",
        "off before it sleeps: frozen on the way, it would stay lit"
    );
    c.send(Request::Power(PowerHook::PrepareForSleep(false)));
    let s = c.state();
    assert_eq!(s.power.sleep, "awake");
    assert!(s.power.sleep_delay && s.locked && !s.screen_off);
}

#[test]
fn logind_locks_and_unlocks_the_own_lock() {
    let c = Compositor::start("1520x952");
    c.send(Request::Power(PowerHook::SessionLock));
    assert!(locked_own(&c.state()));
    c.send(Request::Power(PowerHook::SessionUnlock));
    let s = c.state();
    assert!(!s.locked && s.power.lock == "unlocked");
}

#[test]
fn the_actions_lock_and_sleep() {
    let c = Compositor::start("1520x952");
    c.action(subline_ipc::Action::Lock);
    assert!(locked_own(&c.state()));
    c.action(subline_ipc::Action::Suspend);
    assert_eq!(power(&c).suspends, 1, "allowed while locked");
    c.send(Request::Power(PowerHook::Unlock));
    assert!(!c.state().locked);
}

#[test]
fn nothing_locks_by_itself_when_the_lock_is_off_but_it_still_locks_when_asked() {
    let c = Compositor::new("1520x952")
        .config("version = 1\n[lock]\nenabled = false\n")
        .start();
    c.send(Request::DeviceKey { code: 116 });
    c.advance(60.0);
    let s = c.state();
    assert!(s.screen_off && !s.locked);
    c.action(subline_ipc::Action::Lock);
    assert!(c.state().locked);
}

#[test]
fn on_the_charger_it_never_sleeps_by_itself() {
    let c = Compositor::start("1520x952");
    c.send(Request::Power(PowerHook::Ac(true)));
    c.advance(3600.0);
    assert_eq!(power(&c).suspends, 0);
    c.send(Request::Power(PowerHook::Ac(false)));
    c.advance(15.0 * 60.0);
    assert_eq!(
        power(&c).suspends,
        1,
        "on battery after power.suspend_idle_min_battery"
    );
}

#[test]
fn a_battery_running_down_on_the_charger_does_not_count_as_on_battery() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[display]\nidle_off_min = 0\n")
        .start();
    let supply = |file: &str, text: &str| {
        let path = c.machine(&format!("/sys/class/power_supply/{file}"));
        fs::write(path, text).unwrap();
    };
    let read = |level: &str| {
        wait_for("the battery read", || {
            c.state().status.iter().any(|s| s == level).then_some(())
        })
    };
    supply("ADP1/type", "Mains\n");
    supply("ADP1/online", "1\n");
    supply("BAT0/capacity", "79\n");
    read("battery-79");
    c.advance(3600.0);
    c.pointer_by(4.0, 4.0);
    let s = c.state();
    assert!(s.power.suspends == 0 && !s.locked, "{:?}", s.power);

    supply("ADP1/online", "0\n");
    supply("BAT0/capacity", "78\n");
    read("battery-78");
    c.advance(16.0 * 60.0);
    assert_eq!(power(&c).suspends, 1, "pulled out, it is on battery");
}

#[test]
fn the_charger_pulled_out_after_long_the_first_touch_does_not_put_it_to_sleep() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[display]\nidle_off_min = 0\n")
        .start();
    let status =
        |text: &str| fs::write(c.machine("/sys/class/power_supply/BAT0/status"), text).unwrap();
    let charging = |on: bool| {
        wait_for("the battery read", || {
            c.state()
                .status
                .iter()
                .any(|s| s.starts_with("battery-") && s.contains("charging") == on)
                .then_some(())
        })
    };
    status("Charging\n");
    charging(true);
    c.advance(2400.0);
    status("Discharging\n");
    charging(false);
    c.pointer_by(4.0, 4.0);
    let s = c.state();
    assert!(s.power.suspends == 0 && !s.locked, "{:?}", s.power);
    c.advance(16.0 * 60.0);
    assert_eq!(power(&c).suspends, 1, "idle on battery from then");
}

fn press(c: &Compositor, code: u32, pressed: bool) {
    c.send(Request::Key { code, pressed });
}

fn tap_key(c: &Compositor, code: u32) {
    press(c, code, true);
    press(c, code, false);
}

/// Mod+Esc, Super being Mod headless.
fn power_menu(c: &Compositor) {
    press(c, 125, true);
    tap_key(c, 1);
    press(c, 125, false);
}

#[test]
fn mod_esc_opens_the_power_menu_whose_letters_act() {
    let c = Compositor::new("952x1520")
        .args(&["--physical-keyboard"])
        .start();
    power_menu(&c);
    assert!(
        c.state().control_center,
        "Mod+Esc: the control center, at its power menu"
    );
    tap_key(&c, 1);
    wait_for("Esc closed it", || {
        (!c.state().control_center).then_some(())
    });

    power_menu(&c);
    tap_key(&c, 19);
    assert_eq!(power(&c).system, None, "a tap of R restarts nothing");
    press(&c, 19, true);
    wait_for("R held: restart asked for", || {
        power(&c).system.filter(|s| s == "reboot")
    });
    press(&c, 19, false);
    press(&c, 25, true);
    wait_for("P held: power off asked for", || {
        power(&c).system.filter(|s| s == "power-off")
    });
    press(&c, 25, false);
    power_menu(&c);
    wait_for("Mod+Esc again closed it", || {
        (!c.state().control_center).then_some(())
    });

    power_menu(&c);
    tap_key(&c, 38);
    let s = wait_for("L locked at once", || Some(c.state()).filter(locked_own));
    assert!(!s.control_center, "the panel goes with it");
    c.send(Request::Power(PowerHook::Unlock));
    power_menu(&c);
    tap_key(&c, 31);
    wait_for("S slept at once", || {
        (power(&c).suspends == 1).then_some(())
    });
}

#[test]
fn x_held_in_the_power_menu_logs_out() {
    let mut c = Compositor::new("952x1520")
        .args(&["--physical-keyboard"])
        .start();
    power_menu(&c);
    tap_key(&c, 45);
    assert!(c.alive(), "a tap of X does not log out");
    press(&c, 45, true);
    assert!(c.wait_exit(), "held, it does");
}

fn saving(c: &Compositor, on: bool) {
    wait_for(
        &format!("the power saver {}", if on { "on" } else { "off" }),
        || (c.state().saving == on).then_some(()),
    );
}

#[test]
fn the_power_saver_tile_quiets_the_top_bar_monitor_and_brings_it_back() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[top_bar]\nmonitor = true\n")
        .start();
    wait_for("the top bar's readings", || {
        (!c.state().top_bar_monitor.is_empty()).then_some(())
    });
    c.action(subline_ipc::Action::ControlCenter);
    c.wait_still();
    c.cc_tap("tile:power_saver");
    saving(&c, true);
    let tile = c
        .cc()
        .tiles
        .into_iter()
        .find(|t| t.name == "power_saver")
        .unwrap();
    assert_eq!(
        tile.on,
        Some(true),
        "with no power-profiles-daemon the shell keeps it"
    );
    wait_for("the readings gone", || {
        c.state().top_bar_monitor.is_empty().then_some(())
    });
    c.cc_tap("tile:power_saver");
    saving(&c, false);
    wait_for("the readings back", || {
        (!c.state().top_bar_monitor.is_empty()).then_some(())
    });
}

#[test]
fn a_low_battery_turns_the_power_saver_on_once_and_the_charger_off() {
    let c = Compositor::new("1280x800").config("version = 1\n").start();
    let battery = |file: &str, text: &str| {
        fs::write(
            c.machine(&format!("/sys/class/power_supply/BAT0/{file}")),
            text,
        )
        .unwrap()
    };
    battery("capacity", "21\n");
    wait_for("21 % read", || {
        c.state()
            .status
            .iter()
            .any(|s| s.starts_with("battery-21"))
            .then_some(())
    });
    assert!(!c.state().saving, "above power.saver_auto (20 %)");
    battery("capacity", "20\n");
    saving(&c, true);
    let note = wait_for("the notice", || {
        c.state()
            .notification_list
            .into_iter()
            .find(|n| n.summary == "절전 모드를 켰어요")
    });
    assert_eq!(note.body, "배터리 20% 남음");

    battery("status", "Charging\n");
    saving(&c, false);

    battery("status", "Discharging\n");
    battery("capacity", "18\n");
    saving(&c, true);
    wait_for("the banner gone", || {
        c.state().banner.is_none().then_some(())
    });
    c.action(subline_ipc::Action::ControlCenter);
    c.wait_still();
    c.cc_tap("tile:power_saver");
    saving(&c, false);
    battery("capacity", "17\n");
    wait_for("17 % read", || {
        c.state()
            .status
            .iter()
            .any(|s| s.starts_with("battery-17"))
            .then_some(())
    });
    assert!(
        !c.state().saving,
        "turned off by hand, it stays off for this discharge"
    );
}

#[test]
fn each_source_of_power_has_its_power_mode() {
    let c = Compositor::new("1280x800").config("version = 1\n[power]\nprofile_battery = \"power-saver\"\nprofile_ac = \"balanced\"\nsaver_auto = 0\n").start();
    let battery = |file: &str, text: &str| {
        fs::write(
            c.machine(&format!("/sys/class/power_supply/BAT0/{file}")),
            text,
        )
        .unwrap()
    };
    saving(&c, true);
    battery("status", "Charging\n");
    saving(&c, false);

    // Set by hand, it stays until the source changes.
    c.action(subline_ipc::Action::ControlCenter);
    c.wait_still();
    c.cc_tap("tile:power_saver");
    saving(&c, true);
    battery("capacity", "70\n");
    wait_for("70 % read", || {
        c.state()
            .status
            .iter()
            .any(|s| s.starts_with("battery-70"))
            .then_some(())
    });
    assert!(
        c.state().saving,
        "a reading of the same source changes nothing"
    );
    battery("status", "Discharging\n");
    wait_for("on the battery", || {
        c.state()
            .status
            .iter()
            .any(|s| s.starts_with("battery-70") && !s.contains("charging"))
            .then_some(())
    });
    saving(&c, true);
    c.cc_tap("tile:power_saver");
    saving(&c, false);

    // "keep" leaves it as it is; a pick changed for the source it is on is set at once.
    c.configure("version = 1\n[power]\nprofile_battery = \"keep\"\nprofile_ac = \"power-saver\"\nsaver_auto = 0\n");
    c.wait_still();
    assert!(!c.state().saving);
    battery("status", "Charging\n");
    saving(&c, true);
    battery("status", "Discharging\n");
    wait_for("on the battery", || {
        c.state()
            .status
            .iter()
            .any(|s| s.starts_with("battery-70") && !s.contains("charging"))
            .then_some(())
    });
    assert!(c.state().saving, "kept as it was");
    c.configure("version = 1\n[power]\nprofile_battery = \"balanced\"\nprofile_ac = \"power-saver\"\nsaver_auto = 0\n");
    saving(&c, false);
}

#[test]
fn an_all_but_empty_battery_is_told_and_then_sleeps() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[power]\nsaver_auto = 0\n")
        .start();
    let battery = |file: &str, text: &str| {
        fs::write(
            c.machine(&format!("/sys/class/power_supply/BAT0/{file}")),
            text,
        )
        .unwrap()
    };
    battery("capacity", "3\n");
    let note = wait_for("told", || {
        c.state()
            .notification_list
            .into_iter()
            .find(|n| n.summary == "배터리 3% 남음")
    });
    assert_eq!(note.body, "30초 뒤 잠들어요. 충전기를 꽂으면 그만둬요");
    assert!(c.state().banner.is_some(), "on its banner");
    assert_eq!(power(&c).suspends, 0, "not yet");
    c.send(Request::Power(PowerHook::Advance { ms: 31_000 }));
    wait_for("asleep for it", || (power(&c).suspends == 1).then_some(()));

    // The charger calls it off.
    let c = Compositor::new("1280x800")
        .config("version = 1\n[power]\nsaver_auto = 0\n")
        .start();
    let battery = |file: &str, text: &str| {
        fs::write(
            c.machine(&format!("/sys/class/power_supply/BAT0/{file}")),
            text,
        )
        .unwrap()
    };
    battery("capacity", "3\n");
    wait_for("told", || {
        c.state()
            .notification_list
            .into_iter()
            .find(|n| n.summary == "배터리 3% 남음")
    });
    battery("status", "Charging\n");
    wait_for("charging read", || {
        c.state()
            .status
            .iter()
            .any(|s| s.contains("charging"))
            .then_some(())
    });
    c.send(Request::Power(PowerHook::Advance { ms: 31_000 }));
    c.wait_still();
    assert_eq!(power(&c).suspends, 0);
}

#[test]
fn the_lock_held_off_lets_nothing_lock_by_itself_and_stays_through_a_lock() {
    use subline_ipc::Action;
    let c = Compositor::start("1520x952");
    c.action(Action::LockHold);
    assert!(power(&c).lock_hold);
    c.advance(400.0);
    let s = c.state();
    assert!(
        s.screen_off && !s.locked,
        "off by idle, and past lock.after_off unlocked"
    );
    assert!(
        s.status.iter().any(|g| g == "lock-held"),
        "the top bar shows it: {:?}",
        s.status
    );
    c.pointer_by(4.0, 4.0);
    c.action(Action::Lock);
    let s = wait_for("locked by name", || Some(c.state()).filter(|s| s.locked));
    assert!(s.power.lock_hold, "the hold stays until turned off");
}

#[test]
fn the_hold_and_keep_awake_are_kept_in_the_settings() {
    use subline_ipc::Action;
    let c = Compositor::start("1520x952");
    c.action(Action::LockHold);
    c.action(Action::KeepAwake);
    let text = c.config_text();
    assert!(
        text.contains("hold = true") && text.contains("keep_awake = true"),
        "{text}"
    );
    let again = Compositor::new("1520x952").config(&text).start();
    let p = power(&again);
    assert!(p.lock_hold && p.keep_awake, "on after a restart");
    again.action(Action::KeepAwake);
    assert!(!power(&again).keep_awake);
}

#[test]
fn locking_by_name_ends_the_hold_when_set_to() {
    use subline_ipc::Action;
    let c = Compositor::new("1520x952")
        .config("version = 1\n[lock]\nhold_ends_on_lock = true\n")
        .start();
    c.action(Action::LockHold);
    c.action(Action::Lock);
    let s = wait_for("locked by name", || Some(c.state()).filter(|s| s.locked));
    assert!(!s.power.lock_hold, "lock.hold_ends_on_lock");
}

#[test]
fn kept_awake_the_screen_stays_on_and_nothing_sleeps() {
    let c = Compositor::new("1520x952")
        .config("version = 1\n[power]\nsuspend_idle_min_ac = 20\n")
        .start();
    c.send(Request::Power(PowerHook::Ac(true)));
    c.action(subline_ipc::Action::KeepAwake);
    c.advance(3600.0);
    let s = c.state();
    assert!(
        !s.screen_off && !s.locked && s.power.suspends == 0,
        "{:?}",
        s.power
    );
    c.action(subline_ipc::Action::KeepAwake);
    c.advance(400.0);
    let s = c.state();
    assert!(s.screen_off, "off again by idle once it is turned off");
}

/// A compositor beside a logind of the test's own, asleep after 20 minutes on the charger.
fn with_logind(name: &str) -> (Compositor, System) {
    let dir = std::env::temp_dir().join(format!("subline-power-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let system = System::start(&dir);
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new("1520x952")
        .config("version = 1\n[power]\nsuspend_idle_min_ac = 20\n")
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    c.send(Request::Power(PowerHook::Ac(true)));
    (c, system)
}

fn idle_lock(who: &str, why: &str, mode: &'static str) -> Inhibitor {
    Inhibitor {
        what: "idle",
        who: who.into(),
        why: why.into(),
        mode,
    }
}

fn locks_until(c: &Compositor, want: &[&str]) {
    wait_for("logind's idle locks", || {
        (power(c).idle_locks == want).then_some(())
    });
}

#[test]
fn an_idle_lock_in_logind_holds_only_the_sleep_off_until_it_is_let_go() {
    for mode in ["block", "block-weak"] {
        let (c, system) = with_logind(mode);
        system.inhibit(vec![idle_lock("agent", "At work", mode)]);
        locks_until(&c, &["agent: At work"]);
        c.advance(3600.0);
        c.advance(5.0);
        let s = c.state();
        assert!(s.screen_off && s.locked, "as without it: {:?}", s.power);
        assert_eq!(s.power.suspends, 0, "{mode}: behind the lock too");
        c.advance(3600.0);
        assert_eq!(power(&c).suspends, 0);

        system.inhibit(Vec::new());
        locks_until(&c, &[]);
        assert_eq!(power(&c).suspends, 0, "counted from when it was let go");
        c.advance(1100.0);
        assert_eq!(power(&c).suspends, 0);
        c.advance(110.0);
        assert_eq!(power(&c).suspends, 1);
    }
}

#[test]
fn a_lock_held_before_the_desktop_came_counts_and_other_locks_do_not() {
    let (c, system) = with_logind("others");
    let mut lid = idle_lock("someone", "The lid", "block");
    lid.what = "sleep:handle-lid-switch";
    system.inhibit(vec![lid, idle_lock("waits", "Before idling", "delay")]);
    system.inhibit(vec![idle_lock("seen", "Told after the others", "block")]);
    locks_until(&c, &["seen: Told after the others"]);
    let mut backup = idle_lock("backup", "Copying", "block");
    backup.what = "sleep:idle";
    system.inhibit(vec![backup]);
    locks_until(&c, &["backup: Copying"]);

    let again = Compositor::new("1520x952")
        .args(&["--system-services"])
        .envs(
            &system
                .tools()
                .iter()
                .map(|(k, v)| (*k, v.as_path()))
                .collect::<Vec<_>>(),
        )
        .start();
    locks_until(&again, &["backup: Copying"]);
}

#[test]
fn sleep_asked_for_and_the_lid_pass_over_an_idle_lock() {
    let (c, system) = with_logind("asked");
    system.inhibit(vec![idle_lock("agent", "At work", "block")]);
    locks_until(&c, &["agent: At work"]);
    c.action(subline_ipc::Action::Suspend);
    assert_eq!(power(&c).suspends, 1);
}

#[test]
fn a_lock_does_not_outlive_the_bus_it_was_read_from() {
    let (c, system) = with_logind("bus");
    system.inhibit(vec![idle_lock("agent", "At work", "block")]);
    locks_until(&c, &["agent: At work"]);
    drop(system);
    locks_until(&c, &[]);
    c.advance(1300.0);
    assert_eq!(power(&c).suspends, 1);
}

#[test]
fn an_idle_lock_is_read_again_when_logind_comes_back() {
    let (c, system) = with_logind("restart");
    system.inhibit(vec![idle_lock("agent", "At work", "block")]);
    locks_until(&c, &["agent: At work"]);
    system.logind_there(false);
    locks_until(&c, &[]);
    system.logind_there(true);
    locks_until(&c, &["agent: At work"]);
    c.advance(3600.0);
    assert_eq!(power(&c).suspends, 0);
}
