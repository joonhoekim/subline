//! Control center 2.0: tiles from the settings' list and at any text size, a body that scrolls,
//! and each tile's detail opened by a long press against a NetworkManager, a BlueZ, wpctl,
//! pw-dump and rfkill of the test's own.

mod common;
#[path = "common/services.rs"]
mod services;

use std::{fs, path::Path, path::PathBuf};

use common::{Compositor, wait_for};
use services::{BtDevice, System};
use subline_ipc::{Action, ControlState, Request};

/// With SUBLINE_CHECK_SHOTS set, what each test shows is kept there.
fn shot(c: &Compositor, name: &str) {
    if let Some(dir) = std::env::var_os("SUBLINE_CHECK_SHOTS") {
        let dir = PathBuf::from(dir);
        fs::create_dir_all(&dir).unwrap();
        c.wait_still();
        c.send(Request::Screenshot { path: dir.join(format!("{name}.png")), output: None, shown: false });
    }
}

fn open(c: &Compositor) -> ControlState {
    c.action(Action::ControlCenter);
    c.wait_still();
    c.cc()
}

fn tile(c: &Compositor, name: &str) -> Option<(Option<bool>, String)> {
    c.state().control?.tiles.into_iter().find(|t| t.name == name).map(|t| (t.on, t.text))
}

fn row(c: &Compositor, name: &str) -> Option<subline_ipc::ControlRow> {
    c.state().control?.rows.into_iter().find(|r| r.name == name)
}

fn detail(c: &Compositor) -> Option<String> {
    c.state().control.and_then(|s| s.detail)
}

fn with_system(name: &str, size: &str, extra: &[(&str, &Path)]) -> (Compositor, System) {
    let dir = std::env::temp_dir().join(format!("subline-cc-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let system = System::start(&dir);
    let tools = system.tools();
    let mut envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    envs.extend_from_slice(extra);
    let c = Compositor::new(size).args(&["--system-services"]).envs(&envs).start();
    (c, system)
}

#[test]
fn the_tiles_follow_the_settings_list_and_grow_with_the_text() {
    let c = Compositor::start("952x1520");
    let all: Vec<String> = open(&c).tiles.into_iter().map(|t| t.name).collect();
    let mut expected: Vec<&str> = subline_config::control_center_tiles_default().collect();
    expected.retain(|t| !matches!(*t, "recording" | "screen_shader"));
    assert_eq!(all, expected, "every tile but recording, which needs a recorder, and the screen shader's, which needs one set");
    shot(&c, "tiles");

    c.configure("version = 1\n[control_center]\nlayout = \"tiles\"\ntiles = [\"lock\", \"wifi\", \"airplane\"]\n[appearance]\ntext_scale = 1.5\n");
    wait_for("the list", || (c.cc().tiles.len() == 3).then_some(()));
    let state = c.cc();
    assert_eq!(state.tiles.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["lock", "wifi", "airplane"]);
    let rect = |name: &str| state.hits.iter().find(|h| h.name == name).unwrap().rect;
    let (lock, wifi, airplane) = (rect("tile:lock"), rect("tile:wifi"), rect("tile:airplane"));
    assert!(lock[3] >= 70, "two lines at 1.5× fit: {lock:?}");
    assert_eq!((lock[1], wifi[1]), (wifi[1], lock[1]), "side by side");
    assert!(airplane[1] >= lock[1] + lock[3], "the odd one on a row of its own");
    shot(&c, "tiles-text-1.5");
}

#[test]
fn a_body_too_tall_scrolls_inside_the_panel() {
    let c = Compositor::new("800x480").config("version = 1\n[appearance]\ntext_scale = 1.5\n").start();
    let state = open(&c);
    let [max, at] = state.scroll;
    assert!(max > 0 && at == 0, "{:?}", state.scroll);
    assert!(state.rect[1] + state.rect[3] <= 480, "the panel stays on the screen: {:?}", state.rect);
    let from = c.cc_at("tile:keyboard");
    let to = (from.0, from.1 - 150.0 / 480.0);
    c.replay_finger(&common::drag(from, to, 300));
    c.wait_still();
    let state = c.cc();
    assert!(state.scroll[1] > 0 && state.scroll[1] <= state.scroll[0], "scrolled within its ends: {:?}", state.scroll);
    assert!(c.state().control_center, "the panel stays");
    assert!(state.hits.iter().any(|h| h.name == "slider:volume"), "the sliders come into sight");
    shot(&c, "tiles-scrolled");
}

#[test]
fn wifi_details_list_networks_and_join_them() {
    let (c, system) = with_system("wifi", "952x1520", &[]);
    open(&c);
    wait_for("NetworkManager read", || (tile(&c, "wifi")? == (Some(true), "Home".into())).then_some(()));

    // A tap is the tile's; a hold opens its detail and asks for a scan.
    c.cc_hold("tile:wifi");
    wait_for("the detail", || (detail(&c)? == "wifi").then_some(()));
    c.wait_still();
    assert!(!system.called("WirelessEnabled"), "held, not tapped: {:?}", system.calls());
    wait_for("a scan", || system.called("RequestScan").then_some(()));
    wait_for("the networks", || row(&c, "Office"));
    let words = |name: &str| row(&c, name).map(|r| (r.text, r.on));
    assert_eq!(words("Home"), Some(("연결됨".into(), true)), "the connected one first");
    assert_eq!(c.cc().rows[1].name, "Saved", "then the saved");
    assert_eq!(words("Saved").unwrap().0, "저장됨");
    assert_eq!(words("Cafe").unwrap().0, "열림");
    assert_eq!(words("Neighbour").unwrap().0, "보안");
    shot(&c, "wifi");

    c.cc_tap("row:Saved");
    wait_for("its saved connection", || system.called("ActivateConnection /org/freedesktop/NetworkManager/Settings/1 /org/freedesktop/NetworkManager/AccessPoint/1").then_some(()));
    c.cc_tap("row:Cafe");
    wait_for("an open one added", || system.called("AddAndActivateConnection /org/freedesktop/NetworkManager/AccessPoint/2  ").then_some(()));

    // A new secured one asks its password: the shell's own field, the keyboard up.
    c.cc_tap("row:Neighbour");
    wait_for("the password row", || (c.cc().password? == "").then_some(()));
    wait_for("the keyboard", || c.state().osk.then_some(()));
    for code in [25, 30, 31, 31, 17, 24, 19, 32, 2] {
        c.send(Request::KeyTap { code });
    }
    wait_for("typed, as dots", || (c.cc().password? == "•".repeat(9)).then_some(()));
    shot(&c, "wifi-password");
    c.cc_tap("join");
    wait_for("joined with it", || system.called("AddAndActivateConnection /org/freedesktop/NetworkManager/AccessPoint/3 wpa-psk password1").then_some(()));
    wait_for("the row and its field go", || c.cc().password.is_none().then_some(()));
    wait_for("the keyboard goes", || (!c.state().osk).then_some(()));

    // Back: a swipe right follows the finger, ‹, Esc.
    let from = c.cc_at("row:Saved");
    c.replay_finger(&common::drag(from, (from.0 + 300.0 / 952.0, from.1), 250));
    wait_for("swiped back", || detail(&c).is_none().then_some(()));
    assert!(c.state().control_center, "the panel stays");
    c.wait_still();
    c.cc_hold("tile:wifi");
    wait_for("the detail", || detail(&c));
    c.wait_still();
    c.cc_tap("back");
    wait_for("back by ‹", || detail(&c).is_none().then_some(()));
    c.wait_still();
    c.cc_hold("tile:wifi");
    wait_for("the detail", || detail(&c));
    c.wait_still();
    c.send(Request::KeyTap { code: 1 });
    wait_for("back by Esc", || detail(&c).is_none().then_some(()));
    assert!(c.state().control_center);
    c.wait_still();

    c.cc_tap("tile:wifi");
    wait_for("the radio off", || system.called("WirelessEnabled false").then_some(()));
}

#[test]
fn bluetooth_details_connect_pair_and_look_only_while_shown() {
    let (c, system) = with_system("bluetooth", "952x1520", &[]);
    wait_for("BlueZ's adapter", || c.state().status.iter().any(|s| s == "bluetooth").then_some(()));
    open(&c);
    c.cc_hold("tile:bluetooth");
    wait_for("the detail", || (detail(&c)? == "bluetooth").then_some(()));
    c.wait_still();
    wait_for("looking", || system.called("StartDiscovery").then_some(()));
    assert_eq!(row(&c, "Buds").map(|r| r.text), Some("연결 안 됨".into()));
    assert!(row(&c, "찾는 중…").is_some(), "nothing around yet");

    // A device comes into range: BlueZ says so, nothing polls.
    system.bluez_add("/org/bluez/hci0/dev_02", BtDevice { calls: system.calls.clone(), alias: "Speaker", paired: false, connected: false, rssi: -40 });
    wait_for("it shows", || row(&c, "Speaker"));
    shot(&c, "bluetooth");

    c.cc_tap("row:Buds");
    wait_for("connected", || (row(&c, "Buds")?.text == "연결됨").then_some(()));
    assert!(system.called("Connect Buds"));
    wait_for("the strip too", || c.state().status.iter().any(|s| s == "bluetooth-connected").then_some(()));

    c.cc_tap("row:Speaker");
    wait_for("paired, trusted, connected", || system.called("Connect Speaker").then_some(()));
    let calls = system.calls();
    let at = |what: &str| calls.iter().position(|c| c == what).unwrap_or_else(|| panic!("{what}: {calls:?}"));
    assert!(at("Pair Speaker") < at("Trusted Speaker true") && at("Trusted Speaker true") < at("Connect Speaker"));
    wait_for("among mine", || (row(&c, "Speaker")?.text == "연결됨").then_some(()));

    c.cc_tap("row:Buds");
    wait_for("let go", || system.called("Disconnect Buds").then_some(()));
    c.cc_tap("back");
    wait_for("no longer looking", || system.called("StopDiscovery").then_some(()));
}

#[test]
fn a_radio_shows_its_way_and_takes_no_second_switch_meanwhile() {
    let (c, system) = with_system("turning", "952x1520", &[]);
    open(&c);
    wait_for("NetworkManager read", || (tile(&c, "wifi")? == (Some(true), "Home".into())).then_some(()));
    c.wait_still();

    // Wi-Fi: off is there as soon as the device is down.
    c.cc_tap("tile:wifi");
    wait_for("off", || (tile(&c, "wifi")? == (Some(false), "꺼짐".into())).then_some(()));
    c.wait_still();

    // On: turning until the device is up, looking, then joined; a tap meanwhile does nothing.
    c.cc_tap("tile:wifi");
    wait_for("turning on", || (tile(&c, "wifi")? == (Some(true), "켜는 중…".into())).then_some(()));
    assert!(c.state().animating, "the ring goes round");
    c.cc_tap("tile:wifi");
    // The tile turns at the tap; NetworkManager is told after, and that puts the device down.
    let switched_on = || system.calls().iter().filter(|c| c.as_str() == "WirelessEnabled true").count() == 1;
    wait_for("NetworkManager told", || switched_on().then_some(()));
    *system.wifi_device.lock().unwrap() = 30;
    wait_for("looking", || (tile(&c, "wifi")?.1 == "찾는 중…").then_some(()));
    assert_eq!(system.calls().iter().filter(|c| c.starts_with("WirelessEnabled")).count(), 2, "one off, one on: {:?}", system.calls());
    *system.wifi_device.lock().unwrap() = 100;
    wait_for("joined", || (tile(&c, "wifi")? == (Some(true), "Home".into())).then_some(()));
    c.wait_still();

    // Bluetooth: the switch shows where it goes until BlueZ answers, however long that is.
    *system.power.held.lock().unwrap() = true;
    c.cc_tap("tile:bluetooth");
    wait_for("turning off", || (tile(&c, "bluetooth")? == (Some(false), "끄는 중…".into())).then_some(()));
    c.cc_tap("tile:bluetooth");
    assert!(c.state().animating);
    *system.power.held.lock().unwrap() = false;
    wait_for("off", || (tile(&c, "bluetooth")? == (Some(false), "꺼짐".into())).then_some(()));
    assert_eq!(system.calls().iter().filter(|c| c.starts_with("Powered")).count(), 1, "{:?}", system.calls());
    c.wait_still();

    // Refused: back as it was, and told.
    *system.power.refused.lock().unwrap() = true;
    c.cc_tap("tile:bluetooth");
    wait_for("told", || c.state().notification_list.iter().any(|n| n.summary == "켜지 못했어요").then_some(()));
    wait_for("back off", || (tile(&c, "bluetooth")? == (Some(false), "꺼짐".into())).then_some(()));
}

#[test]
fn sound_details_set_the_default_device() {
    let (c, system) = with_system("sound", "952x1520", &[]);
    open(&c);
    c.cc_tap("more:sound");
    wait_for("the detail", || (detail(&c)? == "sound").then_some(()));
    c.wait_still();
    wait_for("the devices", || c.cc().rows.iter().any(|r| r.kind == "item").then_some(()));
    let rows = c.cc().rows;
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names.first(), Some(&"출력"), "{names:?}");
    assert!(names.contains(&"입력"), "{names:?}");
    assert_eq!(rows.iter().filter(|r| r.on).count(), 2, "a default output and input: {rows:?}");
    shot(&c, "sound");
    let other = rows.iter().find(|r| r.kind == "item" && !r.on).expect("an output that is not the default");
    c.cc_tap(&format!("row:{}", other.name));
    wait_for("made the default", || system.wpctl_log().contains("set-default 80").then_some(()));

    // The microphone tile's long press opens the same.
    c.cc_tap("back");
    wait_for("back", || detail(&c).is_none().then_some(()));
    c.wait_still();
    c.cc_hold("tile:microphone");
    wait_for("the detail again", || (detail(&c)? == "sound").then_some(()));
}

#[test]
fn airplane_mode_and_the_microphone() {
    let (c, system) = with_system("radios", "952x1520", &[]);
    for (radio, kind) in [("rfkill0", "wlan"), ("rfkill1", "bluetooth")] {
        for (file, text) in [("type", kind), ("soft", "0"), ("hard", "0")] {
            let path = c.machine(&format!("sys/class/rfkill/{radio}/{file}"));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("{text}\n")).unwrap();
        }
    }
    open(&c);
    wait_for("the radios read", || (tile(&c, "airplane")?.0 == Some(false)).then_some(()));
    wait_for("the microphone read", || (tile(&c, "microphone")? == (Some(true), "켜짐".into())).then_some(()));
    c.cc_tap("tile:airplane");
    wait_for("every radio blocked", || (system.rfkill() == [0, 0, 0, 0, 0, 3, 1, 0]).then_some(()));
    // As the kernel would on that write.
    for radio in ["rfkill0", "rfkill1"] {
        fs::write(c.machine(&format!("sys/class/rfkill/{radio}/soft")), "1\n").unwrap();
    }
    wait_for("shown", || (tile(&c, "airplane")?.0 == Some(true)).then_some(()));
    wait_for("the strip's plane", || c.state().status.iter().any(|s| s == "airplane").then_some(()));
    c.cc_tap("tile:microphone");
    wait_for("muted", || system.wpctl_log().contains("set-mute @DEFAULT_AUDIO_SOURCE@ toggle").then_some(()));
    wait_for("shown muted", || (tile(&c, "microphone")? == (Some(false), "음소거".into())).then_some(()));
}

#[test]
fn the_power_saver_is_power_profiles_daemons_whoever_picks_it() {
    let (c, system) = with_system("saver", "952x1520", &[]);
    open(&c);
    wait_for("the profile read", || (tile(&c, "power_saver")?.0 == Some(false)).then_some(()));
    c.cc_tap("tile:power_saver");
    wait_for("asked of the daemon", || system.called("ActiveProfile power-saver").then_some(()));
    assert!(c.state().saving);
    system.profile_set("balanced");
    wait_for("another client's pick followed", || (!c.state().saving && tile(&c, "power_saver")?.0 == Some(false)).then_some(()));
    system.profile_set("power-saver");
    wait_for("and back", || c.state().saving.then_some(()));
}

#[test]
fn the_screen_is_recorded_until_its_tile_is_tapped_again() {
    let dir = std::env::temp_dir().join(format!("subline-cc-record-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (recorder, args) = (dir.join("recorder"), dir.join("args"));
    // Told to stop as soon as its arguments are seen, it must already catch SIGINT by then.
    fs::write(&recorder, format!("#!/bin/sh\nfor a; do last=$a; done\ntrap 'touch \"$last\"; exit 0' INT\necho \"$@\" > '{}'\nwhile kill -0 $PPID 2>/dev/null; do sleep 0.05; done\n", args.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&recorder, fs::Permissions::from_mode(0o755)).unwrap();
    let envs: [(&str, &Path); 2] = [("SUBLINE_RECORDER", &recorder), ("HOME", &dir)];
    let c = Compositor::new("952x1520").envs(&envs).start();
    assert!(open(&c).tiles.iter().any(|t| t.name == "recording"));
    c.cc_tap("tile:recording");
    wait_for("the panel goes in", || (!c.state().control_center).then_some(()));
    let mode = wait_for("capture mode, for a video", || c.state().capture);
    assert_eq!(mode.kind, subline_ipc::CaptureKind::Video);
    c.send(Request::Key { code: 28, pressed: true });
    c.send(Request::Key { code: 28, pressed: false });
    let started = wait_for("the recorder", || fs::read_to_string(&args).ok().filter(|a| !a.is_empty()));
    assert!(started.starts_with("-o headless "), "{started}");
    let file = started.trim().split_once(" -f ").unwrap_or_else(|| panic!("{started}")).1.to_owned();
    assert!(file.starts_with(&dir.join("Videos/Screencasts/Screencast from ").to_string_lossy().into_owned()) && file.ends_with(".mp4"), "{file}");
    wait_for("the red dot", || c.state().status.first().is_some_and(|s| s == "recording").then_some(()));
    open(&c);
    assert!(tile(&c, "recording").unwrap().1.starts_with("녹화 중"), "{:?}", tile(&c, "recording"));
    c.cc_tap("tile:recording");
    wait_for("saved and told", || c.state().notification_list.iter().any(|n| n.summary == "화면 녹화를 저장했어요").then_some(()));
    assert!(Path::new(&file).exists());
    assert!(!c.state().status.iter().any(|s| s == "recording"));
    drop(c);
    let _ = fs::remove_dir_all(&dir);
}
