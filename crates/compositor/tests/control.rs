//! Control center 2.0: tiles from the settings' list and at any text size, a body that scrolls,
//! and each tile's detail opened by a long press against a NetworkManager, a BlueZ, wpctl,
//! pw-dump and rfkill of the test's own.

mod common;
#[path = "common/services.rs"]
mod services;

use std::{fs, path::Path};

use common::{Compositor, wait_for};
use services::{BtDevice, Inhibitor, System};
use subline_ipc::{Action, ControlState, Request};

fn open(c: &Compositor) -> ControlState {
    c.action(Action::ControlCenter);
    c.wait_still();
    c.cc()
}

fn tile(c: &Compositor, name: &str) -> Option<(Option<bool>, String)> {
    c.state()
        .control?
        .tiles
        .into_iter()
        .find(|t| t.name == name)
        .map(|t| (t.on, t.text))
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
    let c = Compositor::new(size)
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    (c, system)
}

#[test]
fn the_tiles_follow_the_settings_list_and_grow_with_the_text() {
    let c = Compositor::start("952x1520");
    let usable: Vec<String> = open(&c).tiles.into_iter().map(|t| t.name).collect();
    let mut expected: Vec<&str> = subline_config::control_center_tiles_default().collect();
    expected.retain(|t| !matches!(*t, "recording" | "screen_shader" | "invert_colors"));
    let cannot = [
        "wifi",
        "bluetooth",
        "airplane",
        "microphone",
        "torch",
        "hotspot",
        "haptics",
        "power_mode",
        "vpn",
        "charge_limit",
    ];
    assert_eq!(
        usable,
        expected
            .iter()
            .copied()
            .filter(|t| !cannot.contains(t))
            .collect::<Vec<_>>(),
        "what this machine cannot do is left out"
    );
    c.keep_still("tiles-usable");

    c.configure("version = 1\n[control_center]\nshow_unavailable = true\n");
    wait_for("the unavailable too", || {
        (c.cc().tiles.len() == expected.len()).then_some(())
    });
    let all = c.cc().tiles;
    assert_eq!(
        all.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        expected,
        "every tile but recording, which needs a recorder, and the screen shader's, which needs one set"
    );
    assert!(
        all.iter()
            .all(|t| t.on.is_none() == cannot.contains(&t.name.as_str())),
        "{all:?}"
    );
    c.keep_still("tiles");

    let hidden = subline_config::ControlTile::NAMES
        .iter()
        .filter(|t| !["lock", "wifi", "airplane"].contains(t))
        .map(|t| format!("\"{t}\""))
        .collect::<Vec<_>>()
        .join(", ");
    c.configure(&format!("version = 1\n[control_center]\nshow_unavailable = true\nlayout = \"tiles\"\norder = [\"lock\", \"wifi\", \"airplane\"]\nhidden = [{hidden}]\n[appearance]\ntext_scale = 1.5\n"));
    wait_for("the list", || (c.cc().tiles.len() == 3).then_some(()));
    let state = c.cc();
    assert_eq!(
        state
            .tiles
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        ["lock", "wifi", "airplane"]
    );
    let rect = |name: &str| state.hits.iter().find(|h| h.name == name).unwrap().rect;
    let (lock, wifi, airplane) = (rect("tile:lock"), rect("tile:wifi"), rect("tile:airplane"));
    assert!(lock[3] >= 70, "two lines at 1.5× fit: {lock:?}");
    assert_eq!((lock[1], wifi[1]), (wifi[1], lock[1]), "side by side");
    assert!(
        airplane[1] >= lock[1] + lock[3],
        "the odd one on a row of its own"
    );
    c.keep_still("tiles-text-1.5");
}

#[test]
fn a_body_too_tall_scrolls_inside_the_panel() {
    let c = Compositor::new("800x480")
        .config("version = 1\n[appearance]\ntext_scale = 1.5\n")
        .start();
    let state = open(&c);
    let [max, at] = state.scroll;
    assert!(max > 0 && at == 0, "{:?}", state.scroll);
    assert!(
        state.rect[1] + state.rect[3] <= 480,
        "the panel stays on the screen: {:?}",
        state.rect
    );
    let last = format!(
        "tile:{}",
        state.tiles[state.tiles.len().min(state.page[2]) - 1].name
    );
    let in_sight = |s: &ControlState| {
        s.hits
            .iter()
            .find(|h| h.name == last)
            .is_some_and(|h| h.rect[1] + h.rect[3] <= s.rect[1] + s.rect[3] - 12)
    };
    assert!(!in_sight(&state), "the last tile is below the panel's end");
    let from = c.cc_at("tile:keyboard");
    let to = (from.0, from.1 - 150.0 / 480.0);
    c.replay_finger(&common::drag(from, to, 300));
    c.wait_still();
    let state = c.cc();
    assert!(
        state.scroll[1] > 0 && state.scroll[1] <= state.scroll[0],
        "scrolled within its ends: {:?}",
        state.scroll
    );
    assert!(c.state().control_center, "the panel stays");
    assert!(
        in_sight(&state),
        "the last tile comes into sight: {:?}",
        state.hits.iter().find(|h| h.name == last)
    );
    c.keep_still("tiles-scrolled");
}

#[test]
fn wifi_details_list_networks_and_join_them() {
    let (c, system) = with_system("wifi", "952x1520", &[]);
    open(&c);
    wait_for("NetworkManager read", || {
        (tile(&c, "wifi")? == (Some(true), "Home".into())).then_some(())
    });

    // A tap is the tile's; a hold opens its detail and asks for a scan.
    c.cc_hold("tile:wifi");
    wait_for("the detail", || (detail(&c)? == "wifi").then_some(()));
    c.wait_still();
    assert!(
        !system.called("WirelessEnabled"),
        "held, not tapped: {:?}",
        system.calls()
    );
    wait_for("a scan", || system.called("RequestScan").then_some(()));
    wait_for("the networks", || row(&c, "Office"));
    let words = |name: &str| row(&c, name).map(|r| (r.text, r.on));
    assert_eq!(
        words("Home"),
        Some(("연결됨".into(), true)),
        "the connected one first"
    );
    assert_eq!(c.cc().rows[1].name, "Saved", "then the saved");
    assert_eq!(words("Saved").unwrap().0, "저장됨");
    assert_eq!(words("Cafe").unwrap().0, "열림");
    assert_eq!(words("Neighbour").unwrap().0, "보안");
    c.keep_still("wifi");

    c.cc_tap("row:Saved");
    wait_for("its saved connection", || {
        system.called("ActivateConnection /org/freedesktop/NetworkManager/Settings/1 /org/freedesktop/NetworkManager/AccessPoint/1").then_some(())
    });
    c.cc_tap("row:Cafe");
    wait_for("an open one added", || {
        system
            .called("AddAndActivateConnection /org/freedesktop/NetworkManager/AccessPoint/2  ")
            .then_some(())
    });

    // A new secured one asks its password on a card of its own, in the room above the keyboard.
    c.cc_tap("row:Neighbour");
    let card = wait_for("the card", || {
        c.state().join.filter(|j| j.password.is_empty())
    });
    assert_eq!(
        (
            card.network.as_deref(),
            card.security.as_str(),
            card.focus.as_str(),
            card.ready
        ),
        (Some("Neighbour"), "wpa2", "password", false)
    );
    wait_for("the keyboard", || c.state().osk.then_some(()));
    c.wait_still();
    let card = c.state().join.unwrap();
    assert!(
        card.rect[1] > 0 && ((card.rect[1] + card.rect[3]) as f64) < common::keys::TOP,
        "all of the card over the keyboard: {:?}",
        card.rect
    );
    assert!(
        card.hits
            .iter()
            .all(|h| ((h.rect[1] + h.rect[3]) as f64) < common::keys::TOP)
    );

    // A key of the keyboard touched is the keyboard's: the panel under the card stays.
    c.tap(common::keys::letter('a'));
    wait_for("a key typed by touch", || {
        (c.state().join?.password.chars().count() == 1).then_some(())
    });
    assert!(
        c.state().control_center && detail(&c).as_deref() == Some("wifi"),
        "the panel and its detail stay under the card"
    );
    c.send(Request::KeyTap { code: 14 });
    wait_for("taken back", || {
        c.state().join?.password.is_empty().then_some(())
    });

    for code in [25, 30, 31, 31, 17, 24, 19, 32, 2] {
        c.send(Request::KeyTap { code });
    }
    wait_for("typed, as dots", || {
        (c.state().join?.password == "•".repeat(9)).then_some(())
    });
    assert!(c.state().join.unwrap().ready);
    c.keep_still("wifi-password");
    c.join_tap("peek");
    wait_for("looked at", || {
        (c.state().join?.password == "password1").then_some(())
    });
    c.join_tap("join");
    wait_for("joined with it", || {
        system.called("AddAndActivateConnection /org/freedesktop/NetworkManager/AccessPoint/3 wpa-psk password1").then_some(())
    });
    wait_for("the card goes", || c.state().join.is_none().then_some(()));
    wait_for("the keyboard goes", || (!c.state().osk).then_some(()));
    assert!(c.state().control_center, "the panel stays");

    // Cancelled by its button, by Esc, and by a tap beside it while nothing is typed.
    c.cc_tap("row:Neighbour");
    wait_for("the card", || c.state().join);
    c.wait_still();
    c.join_tap("cancel");
    wait_for("cancelled", || c.state().join.is_none().then_some(()));
    c.cc_tap("row:Neighbour");
    wait_for("the card", || c.state().join);
    c.send(Request::KeyTap { code: 1 });
    wait_for("away by Esc", || c.state().join.is_none().then_some(()));
    assert_eq!(
        detail(&c).as_deref(),
        Some("wifi"),
        "Esc was the card's, not the detail's"
    );
    c.cc_tap("row:Neighbour");
    wait_for("the card", || c.state().join);
    c.wait_still();
    c.send(Request::KeyTap { code: 30 });
    wait_for("typed", || {
        (!c.state().join?.password.is_empty()).then_some(())
    });
    c.tap(c.at_px((20.0, 300.0)));
    c.wait_still();
    assert!(
        c.state().join.is_some() && c.state().control_center,
        "a tap beside it loses nothing typed"
    );
    c.send(Request::KeyTap { code: 14 });
    wait_for("emptied", || {
        c.state().join?.password.is_empty().then_some(())
    });
    c.tap(c.at_px((20.0, 300.0)));
    wait_for("away by a tap beside it", || {
        c.state().join.is_none().then_some(())
    });
    assert!(
        c.state().control_center,
        "the tap was the card's, not the panel's to go by"
    );
    c.wait_still();

    // One that does not tell its name: named, its security picked, then its password.
    c.cc_tap("row:다른 네트워크에 연결…");
    let card = wait_for("the card", || c.state().join);
    assert_eq!(
        (
            card.network,
            card.security.as_str(),
            card.focus.as_str(),
            card.ready
        ),
        (None, "wpa2", "name", false)
    );
    for code in [35, 23, 32] {
        c.send(Request::KeyTap { code });
    }
    wait_for("named", || (c.state().join?.name == "hid").then_some(()));
    c.wait_still();
    c.join_tap("kind:none");
    let card = wait_for("open: no password asked", || {
        c.state().join.filter(|j| j.security == "none")
    });
    assert!(
        card.ready && !card.hits.iter().any(|h| h.name == "password"),
        "{card:?}"
    );
    c.join_tap("kind:wpa3");
    let card = wait_for("WPA3: its password", || {
        c.state().join.filter(|j| j.security == "wpa3")
    });
    assert!(!card.ready && card.hits.iter().any(|h| h.name == "password"));
    c.keep_still("wifi-hidden");
    // Enter in the name goes on to the password, Enter there joins.
    c.send(Request::KeyTap { code: 28 });
    wait_for("on to the password", || {
        (c.state().join?.focus == "password").then_some(())
    });
    for code in [31, 18, 46] {
        c.send(Request::KeyTap { code });
    }
    wait_for("typed", || c.state().join?.ready.then_some(()));
    c.send(Request::KeyTap { code: 28 });
    wait_for("joined hidden", || {
        system
            .called("AddAndActivateConnection / sae sec hidden")
            .then_some(())
    });
    wait_for("the card goes", || c.state().join.is_none().then_some(()));
    c.wait_still();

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
    wait_for("the radio off", || {
        system.called("WirelessEnabled false").then_some(())
    });
}

#[test]
fn bluetooth_details_connect_pair_and_look_only_while_shown() {
    let (c, system) = with_system("bluetooth", "952x1520", &[]);
    wait_for("BlueZ's adapter", || {
        c.state()
            .status
            .iter()
            .any(|s| s == "bluetooth")
            .then_some(())
    });
    open(&c);
    c.cc_hold("tile:bluetooth");
    wait_for("the detail", || (detail(&c)? == "bluetooth").then_some(()));
    c.wait_still();
    wait_for("looking", || system.called("StartDiscovery").then_some(()));
    assert_eq!(row(&c, "Buds").map(|r| r.text), Some("연결 안 됨".into()));
    assert!(row(&c, "찾는 중…").is_some(), "nothing around yet");

    // A device comes into range: BlueZ says so, nothing polls.
    system.bluez_add(
        "/org/bluez/hci0/dev_02",
        BtDevice {
            calls: system.calls.clone(),
            alias: "Speaker",
            paired: false,
            connected: false,
            rssi: -40,
        },
    );
    wait_for("it shows", || row(&c, "Speaker"));
    c.keep_still("bluetooth");

    c.cc_tap("row:Buds");
    wait_for("connected", || {
        (row(&c, "Buds")?.text == "연결됨").then_some(())
    });
    assert!(system.called("Connect Buds"));
    wait_for("the top bar too", || {
        c.state()
            .status
            .iter()
            .any(|s| s == "bluetooth-connected")
            .then_some(())
    });

    c.cc_tap("row:Speaker");
    wait_for("paired, trusted, connected", || {
        system.called("Connect Speaker").then_some(())
    });
    let calls = system.calls();
    let at = |what: &str| {
        calls
            .iter()
            .position(|c| c == what)
            .unwrap_or_else(|| panic!("{what}: {calls:?}"))
    };
    assert!(
        at("Pair Speaker") < at("Trusted Speaker true")
            && at("Trusted Speaker true") < at("Connect Speaker")
    );
    wait_for("among mine", || {
        (row(&c, "Speaker")?.text == "연결됨").then_some(())
    });

    c.cc_tap("row:Buds");
    wait_for("let go", || system.called("Disconnect Buds").then_some(()));
    c.cc_tap("back");
    wait_for("no longer looking", || {
        system.called("StopDiscovery").then_some(())
    });
}

#[test]
fn a_radio_shows_its_way_and_takes_no_second_switch_meanwhile() {
    let (c, system) = with_system("turning", "952x1520", &[]);
    open(&c);
    wait_for("NetworkManager read", || {
        (tile(&c, "wifi")? == (Some(true), "Home".into())).then_some(())
    });
    c.wait_still();

    // Wi-Fi: off is there as soon as the device is down.
    c.cc_tap("tile:wifi");
    wait_for("off", || {
        (tile(&c, "wifi")? == (Some(false), "꺼짐".into())).then_some(())
    });
    c.wait_still();

    // On: turning until the device is up, looking, then joined; a tap meanwhile does nothing.
    c.cc_tap("tile:wifi");
    wait_for("turning on", || {
        (tile(&c, "wifi")? == (Some(true), "켜는 중…".into())).then_some(())
    });
    assert!(c.state().animating, "the ring goes round");
    c.cc_tap("tile:wifi");
    // The tile turns at the tap; NetworkManager is told after, and that puts the device down.
    let switched_on = || {
        system
            .calls()
            .iter()
            .filter(|c| c.as_str() == "WirelessEnabled true")
            .count()
            == 1
    };
    wait_for("NetworkManager told", || switched_on().then_some(()));
    *system.wifi_device.lock().unwrap() = 30;
    wait_for("looking", || {
        (tile(&c, "wifi")?.1 == "찾는 중…").then_some(())
    });
    assert_eq!(
        system
            .calls()
            .iter()
            .filter(|c| c.starts_with("WirelessEnabled"))
            .count(),
        2,
        "one off, one on: {:?}",
        system.calls()
    );
    *system.wifi_device.lock().unwrap() = 100;
    wait_for("joined", || {
        (tile(&c, "wifi")? == (Some(true), "Home".into())).then_some(())
    });
    c.wait_still();

    // Bluetooth: the switch shows where it goes until BlueZ answers, however long that is.
    *system.power.held.lock().unwrap() = true;
    c.cc_tap("tile:bluetooth");
    wait_for("turning off", || {
        (tile(&c, "bluetooth")? == (Some(false), "끄는 중…".into())).then_some(())
    });
    c.cc_tap("tile:bluetooth");
    assert!(c.state().animating);
    *system.power.held.lock().unwrap() = false;
    wait_for("off", || {
        (tile(&c, "bluetooth")? == (Some(false), "꺼짐".into())).then_some(())
    });
    assert_eq!(
        system
            .calls()
            .iter()
            .filter(|c| c.starts_with("Powered"))
            .count(),
        1,
        "{:?}",
        system.calls()
    );
    c.wait_still();

    // Refused: back as it was, and told.
    *system.power.refused.lock().unwrap() = true;
    c.cc_tap("tile:bluetooth");
    wait_for("told", || {
        c.state()
            .notification_list
            .iter()
            .any(|n| n.summary == "켜지 못했어요")
            .then_some(())
    });
    wait_for("back off", || {
        (tile(&c, "bluetooth")? == (Some(false), "꺼짐".into())).then_some(())
    });
}

#[test]
fn the_sliders_are_over_the_tiles_and_brightness_has_its_switches() {
    let c = Compositor::new("952x1520")
        .config("version = 1\n[color]\nfade = 0\n")
        .start();
    let state = open(&c);
    let rect = |name: &str| state.hits.iter().find(|h| h.name == name).unwrap().rect;
    let (brightness, volume) = (rect("slider:brightness"), rect("slider:volume"));
    let first = state
        .hits
        .iter()
        .find(|h| h.name.starts_with("tile:"))
        .unwrap()
        .rect;
    assert!(
        brightness[1] < volume[1] && volume[1] + volume[3] <= first[1],
        "{brightness:?} {volume:?} {first:?}"
    );
    c.keep_still("sliders-first");

    c.cc_tap("more:display");
    wait_for("the detail", || (detail(&c)? == "display").then_some(()));
    c.wait_still();
    let names: Vec<String> = c.cc().rows.into_iter().map(|r| r.name).collect();
    assert_eq!(
        names,
        [
            "자동 밝기",
            "배율",
            "글자 크기",
            "다크 모드",
            "야간 조명",
            "야간 조명 색온도",
            "화이트 포인트",
            "흰색의 밝기",
            "설정 앱에서 더 보기"
        ]
    );
    c.keep_still("display-detail");
    let value = |name: &str| row(&c, name).map(|r| r.text);
    assert_eq!(value("글자 크기").as_deref(), Some("100%"));
    c.cc_tap("step:글자 크기:+");
    wait_for("the text a step bigger", || {
        c.config_text().contains("text_scale = 1.1").then_some(())
    });
    wait_for("its row says so", || {
        (value("글자 크기")? == "110%").then_some(())
    });
    c.wait_still();
    c.cc_tap("step:글자 크기:-");
    wait_for("and back", || (value("글자 크기")? == "100%").then_some(()));
    c.wait_still();
    let held_off = |c: &Compositor, name: &str| {
        !c.cc()
            .hits
            .iter()
            .any(|h| h.name.starts_with(&format!("step:{name}:")))
    };
    assert!(
        held_off(&c, "야간 조명 색온도") && held_off(&c, "흰색의 밝기"),
        "nothing to step while what they belong to is off"
    );
    let inside = c.cc();
    let slider = inside
        .hits
        .iter()
        .find(|h| h.name == "slider:brightness")
        .expect("the detail has the slider too")
        .rect;
    let first = inside
        .hits
        .iter()
        .find(|h| h.name == "row:자동 밝기")
        .unwrap()
        .rect;
    assert!(
        slider[1] + slider[3] <= first[1],
        "over its rows: {slider:?} {first:?}"
    );
    assert!(
        !inside.hits.iter().any(|h| h.name.starts_with("more:")),
        "no › inside"
    );
    c.cc_tap("row:야간 조명");
    wait_for("night light on", || c.state().color.night.then_some(()));
    wait_for("its row lit", || {
        row(&c, "야간 조명").filter(|r| r.on).map(|_| ())
    });
    assert!(!held_off(&c, "야간 조명 색온도"));
    c.cc_tap("step:야간 조명 색온도:-");
    wait_for("warmer by a step", || {
        c.config_text().contains("temperature = 3000").then_some(())
    });
    c.cc_tap("row:화이트 포인트");
    wait_for("the white point reduced", || {
        (c.state().color.white == 800).then_some(())
    });
    c.cc_tap("step:흰색의 밝기:-");
    wait_for("a step further", || {
        (c.state().color.white == 700).then_some(())
    });
    c.wait_still();

    let before = c.outputs().outputs[0].scale;
    c.cc_tap("step:배율:+");
    wait_for("the row ahead of the screen", || {
        (value("배율")? == format!("{}%", ((before + 0.25) * 100.0).round())).then_some(())
    });
    wait_for("the scale set once the steps stopped", || {
        ((c.outputs().outputs[0].scale - (before + 0.25)).abs() < 1e-9).then_some(())
    });
    c.wait_still();
    c.cc_tap("step:배율:-");
    wait_for("and back", || {
        ((c.outputs().outputs[0].scale - before).abs() < 1e-9).then_some(())
    });
    c.wait_still();
    c.cc_tap("row:야간 조명");
    wait_for("night light off again", || {
        (!c.state().color.night).then_some(())
    });
    c.cc_tap("row:자동 밝기");
    wait_for("automatic brightness written", || {
        c.config_text()
            .contains("auto_brightness = true")
            .then_some(())
    });
    assert!(row(&c, "화이트 포인트").is_some_and(|r| r.on));
    assert_eq!(
        row(&c, "흰색의 밝기").map(|r| r.text).as_deref(),
        Some("70%"),
        "the level is its own row's"
    );
    c.keep_still("brightness-detail");
}

#[test]
fn sound_details_set_the_default_device() {
    let (c, system) = with_system("sound", "952x1520", &[]);
    open(&c);
    c.cc_tap("more:sound");
    wait_for("the detail", || (detail(&c)? == "sound").then_some(()));
    c.wait_still();
    wait_for("the devices", || {
        c.cc().rows.iter().any(|r| r.kind == "item").then_some(())
    });
    let rows = c.cc().rows;
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names[..2], ["키 소리", "출력"], "{names:?}");
    assert!(names.contains(&"입력"), "{names:?}");
    let input = names.iter().position(|n| *n == "입력").unwrap();
    assert_eq!(
        (
            names[input + 1],
            rows[input + 1].on,
            rows[input + 1].text.as_str()
        ),
        ("마이크", true, "켜짐"),
        "the microphone leads its devices: {rows:?}"
    );
    assert_eq!(
        rows.iter().filter(|r| r.on).count(),
        3,
        "a default output and input, and the microphone live: {rows:?}"
    );
    c.keep_still("sound");
    c.cc_tap("row:마이크");
    wait_for("muted by its row", || {
        system
            .wpctl_log()
            .contains("set-mute @DEFAULT_AUDIO_SOURCE@ toggle")
            .then_some(())
    });
    wait_for("its row says so", || {
        (row(&c, "마이크")?.text == "음소거").then_some(())
    });
    let rows = c.cc().rows;
    let other = rows
        .iter()
        .find(|r| r.kind == "item" && !r.on && r.name != "마이크" && r.name != "키 소리")
        .expect("an output that is not the default");
    c.cc_tap(&format!("row:{}", other.name));
    wait_for("made the default", || {
        system.wpctl_log().contains("set-default 80").then_some(())
    });

    // The microphone tile's long press opens the same.
    c.cc_tap("back");
    wait_for("back", || detail(&c).is_none().then_some(()));
    c.wait_still();
    c.cc_hold("tile:microphone");
    wait_for("the detail again", || {
        (detail(&c)? == "sound").then_some(())
    });
}

#[test]
fn a_tile_that_came_stays_when_it_cannot_be_used_any_more() {
    let (c, _system) = with_system("radio-gone", "952x1520", &[]);
    let rfkill = c.machine("sys/class/rfkill/rfkill0");
    fs::create_dir_all(&rfkill).unwrap();
    for (file, text) in [("type", "wlan"), ("soft", "0"), ("hard", "0")] {
        fs::write(rfkill.join(file), format!("{text}\n")).unwrap();
    }
    open(&c);
    assert_eq!(tile(&c, "torch"), None);
    wait_for("the radio read: its tile comes", || {
        (tile(&c, "airplane")?.0 == Some(false)).then_some(())
    });
    fs::remove_dir_all(&rfkill).unwrap();
    wait_for("dim, in its place", || {
        tile(&c, "airplane")?.0.is_none().then_some(())
    });
    c.action(Action::ControlCenter);
    c.wait_still();
    assert_eq!(
        open(&c)
            .tiles
            .into_iter()
            .find(|t| t.name == "airplane")
            .map(|t| t.on),
        Some(None),
        "still there when opened again"
    );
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
    wait_for("the radios read", || {
        (tile(&c, "airplane")?.0 == Some(false)).then_some(())
    });
    wait_for("the microphone read", || {
        (tile(&c, "microphone")? == (Some(true), "켜짐".into())).then_some(())
    });
    c.cc_tap("tile:airplane");
    wait_for("every radio blocked", || {
        (system.rfkill() == [0, 0, 0, 0, 0, 3, 1, 0]).then_some(())
    });
    // As the kernel would on that write.
    for radio in ["rfkill0", "rfkill1"] {
        fs::write(c.machine(&format!("sys/class/rfkill/{radio}/soft")), "1\n").unwrap();
    }
    wait_for("shown", || {
        (tile(&c, "airplane")?.0 == Some(true)).then_some(())
    });
    wait_for("the top bar's plane", || {
        c.state()
            .status
            .iter()
            .any(|s| s == "airplane")
            .then_some(())
    });
    c.cc_tap("tile:microphone");
    wait_for("muted", || {
        system
            .wpctl_log()
            .contains("set-mute @DEFAULT_AUDIO_SOURCE@ toggle")
            .then_some(())
    });
    wait_for("shown muted", || {
        (tile(&c, "microphone")? == (Some(false), "음소거".into())).then_some(())
    });
    // The volume's name mutes the output and back; the volume raised unmutes.
    c.cc_tap("mute");
    wait_for("the output muted", || {
        system
            .wpctl_log()
            .contains("set-mute @DEFAULT_AUDIO_SINK@ toggle")
            .then_some(())
    });
    c.cc_tap("slider:volume");
    wait_for("unmuted by the slider", || {
        system
            .wpctl_log()
            .contains("set-mute @DEFAULT_AUDIO_SINK@ 0")
            .then_some(())
    });
    let state = c.cc();
    let rect = |name: &str| state.hits.iter().find(|h| h.name == name).unwrap().rect;
    let (slider, more) = (rect("slider:volume"), rect("more:sound"));
    assert!(
        more[2] >= 48 && more[0] >= slider[0] + slider[2],
        "the › is a finger wide, beside the slider: {more:?} {slider:?}"
    );

    c.cc_tap("more:sound");
    wait_for("the sound's detail", || {
        (detail(&c)? == "sound").then_some(())
    });
    c.wait_still();
    let sets = |log: String| log.matches("set-volume @DEFAULT_AUDIO_SINK@").count();
    let before = sets(system.wpctl_log());
    c.cc_tap("slider:volume");
    wait_for("the volume set from inside the detail", || {
        (sets(system.wpctl_log()) > before).then_some(())
    });
    assert_eq!(detail(&c).as_deref(), Some("sound"), "the detail stays");
}

#[test]
fn the_volume_keys_turn_the_sound_of_a_screen_that_is_off_and_leave_it_off() {
    let (c, system) = with_system("off-volume", "952x1520", &[]);
    c.send(Request::ScreenPower(false));
    assert!(c.state().screen_off);
    c.send(Request::DeviceKey { code: 115 });
    wait_for("a step up", || {
        system
            .wpctl_log()
            .contains("set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 5%+")
            .then_some(())
    });
    assert!(c.state().screen_off, "the key does not light the screen");
}

#[test]
fn the_power_saver_is_power_profiles_daemons_whoever_picks_it() {
    let (c, system) = with_system("saver", "952x1520", &[]);
    open(&c);
    wait_for("the profile read", || {
        (tile(&c, "power_saver")?.0 == Some(false)).then_some(())
    });
    c.cc_tap("tile:power_saver");
    wait_for("asked of the daemon", || {
        system.called("ActiveProfile power-saver").then_some(())
    });
    assert!(c.state().saving);
    system.profile_set("balanced");
    wait_for("another client's pick followed", || {
        (!c.state().saving && tile(&c, "power_saver")?.0 == Some(false)).then_some(())
    });
    system.profile_set("power-saver");
    wait_for("and back", || c.state().saving.then_some(()));
}

#[test]
fn the_power_mode_picked_for_the_source_of_power_is_asked_of_the_daemon() {
    let dir = std::env::temp_dir().join(format!("subline-cc-profile-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let system = System::start(&dir);
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new("952x1520").args(&["--system-services"]).envs(&envs).config("version = 1\n[power]\nprofile_battery = \"power-saver\"\nprofile_ac = \"performance\"\n").start();
    let battery = |file: &str, text: &str| {
        fs::write(
            c.machine(&format!("/sys/class/power_supply/BAT0/{file}")),
            text,
        )
        .unwrap()
    };
    wait_for("on the battery at the start", || {
        system.called("ActiveProfile power-saver").then_some(())
    });
    wait_for("the saver follows", || c.state().saving.then_some(()));
    battery("status", "Charging\n");
    wait_for("plugged in", || {
        system.called("ActiveProfile performance").then_some(())
    });
    wait_for("the saver off", || (!c.state().saving).then_some(()));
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
    wait_for("the panel goes in", || {
        (!c.state().control_center).then_some(())
    });
    let mode = wait_for("capture mode, for a video", || c.state().capture);
    assert_eq!(mode.kind, subline_ipc::CaptureKind::Video);
    c.send(Request::Key {
        code: 28,
        pressed: true,
    });
    c.send(Request::Key {
        code: 28,
        pressed: false,
    });
    let started = wait_for("the recorder", || {
        fs::read_to_string(&args).ok().filter(|a| !a.is_empty())
    });
    assert!(started.starts_with("-o headless "), "{started}");
    let file = started
        .trim()
        .split_once(" -f ")
        .unwrap_or_else(|| panic!("{started}"))
        .1
        .to_owned();
    assert!(
        file.starts_with(
            &dir.join("Videos/Screencasts/Screencast from ")
                .to_string_lossy()
                .into_owned()
        ) && file.ends_with(".mp4"),
        "{file}"
    );
    wait_for("the red dot", || {
        c.state()
            .status
            .first()
            .is_some_and(|s| s == "recording")
            .then_some(())
    });
    open(&c);
    assert!(
        tile(&c, "recording").unwrap().1.starts_with("녹화 중"),
        "{:?}",
        tile(&c, "recording")
    );
    c.cc_tap("tile:recording");
    wait_for("saved and told", || {
        c.state()
            .notification_list
            .iter()
            .any(|n| n.summary == "화면 녹화를 저장했어요")
            .then_some(())
    });
    assert!(Path::new(&file).exists());
    assert!(!c.state().status.iter().any(|s| s == "recording"));
    drop(c);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_torch_lights_where_there_is_one() {
    let c = Compositor::start("952x1520");
    open(&c);
    assert_eq!(tile(&c, "torch"), None, "no torch, no tile");
    c.configure("version = 1\n[control_center]\nshow_unavailable = true\n");
    wait_for("shown, dim, when asked for", || {
        tile(&c, "torch")?.0.is_none().then_some(())
    });

    let machine = std::env::temp_dir().join(format!("subline-torch-{}", std::process::id()));
    let led = machine.join("sys/class/leds/white:torch");
    std::fs::create_dir_all(&led).unwrap();
    std::fs::write(led.join("max_brightness"), "255").unwrap();
    let c = Compositor::new("952x1520")
        .envs(&[("SUBLINE_SYSINFO_ROOT", &machine)])
        .start();
    open(&c);
    assert_eq!(tile(&c, "torch").map(|t| t.0), Some(Some(false)));
    c.cc_tap("tile:torch");
    wait_for("lit", || {
        (tile(&c, "torch").map(|t| t.0) == Some(Some(true))).then_some(())
    });
    let _ = std::fs::remove_dir_all(&machine);
}

/// No logind answers on the test's bus, so a level set is written to the LED's own file.
#[test]
fn the_display_detail_has_a_keyboards_backlight_while_one_is_attached() {
    use subline_ipc::Response;
    let (c, _system) = with_system("keyboard-backlight", "952x1520", &[]);
    let slider = || {
        c.cc()
            .hits
            .into_iter()
            .find(|h| h.name == "slider:keyboardbacklight")
            .map(|h| h.rect)
    };
    let backlight = |set| c.reply(Request::KeyboardBacklight(set));
    let says = |set, value| {
        // A file being written may be read empty, as if there were none.
        wait_for("the backlight's level", || {
            (backlight(set) == Ok(Response::KeyboardBacklight { value, max: 3 })).then_some(())
        });
    };
    open(&c);
    c.cc_tap("more:display");
    wait_for("the detail", || (detail(&c)? == "display").then_some(()));
    c.wait_still();
    assert_eq!(slider(), None, "no backlight, no slider");
    assert!(backlight(None).is_err() && backlight(Some(1)).is_err());

    let led = "sys/class/leds/surface::kbd_backlight";
    let level = c.machine(&format!("{led}/brightness"));
    fs::write(c.machine(&format!("{led}/max_brightness")), "3\n").unwrap();
    fs::write(&level, "0\n").unwrap();
    wait_for("the keyboard put on", slider);
    c.wait_still();
    says(None, 0);
    // Before anything is set: a level set is kept until it is read back.
    fs::write(&level, "1\n").unwrap();
    says(None, 1);
    let tap = |share: f64| {
        let [x, y, w, h] = wait_for("the slider", slider);
        c.wait_still();
        let (track, end) = ((w - 24) as f64, (x + 12) as f64);
        c.tap(c.at_px((end + track * share, (y + h / 2) as f64)));
    };
    let written = |value: &str| {
        wait_for("the LED set", || {
            (fs::read_to_string(&level).ok()?.trim() == value).then_some(())
        });
    };
    tap(0.6);
    written("2");
    says(None, 2);
    tap(0.1);
    written("0");
    says(Some(9), 3);
    written("3");

    c.cc_tap("back");
    wait_for("the tiles", || detail(&c).is_none().then_some(()));
    c.wait_still();
    assert_eq!(slider(), None, "not over the tiles");
    c.cc_tap("more:display");
    wait_for("in the detail again", slider);

    fs::remove_dir_all(c.machine(led)).unwrap();
    wait_for("the keyboard taken off", || {
        slider().is_none().then_some(())
    });
    wait_for("nothing to ask", || backlight(None).is_err().then_some(()));
}

#[test]
fn a_keyboards_backlight_asked_for_is_read_anew_unless_nobody_sees() {
    let c = Compositor::new("952x1520")
        .config("version = 1\n[lock]\nenabled = false\n")
        .start();
    // Once the panel's is read, so was what is read as it starts.
    let panel = "sys/class/backlight/panel";
    fs::write(c.machine(&format!("{panel}/max_brightness")), "1000\n").unwrap();
    fs::write(c.machine(&format!("{panel}/brightness")), "500\n").unwrap();
    open(&c);
    wait_for("the panel's backlight read", || c.state().brightness);
    let backlight = |set| c.reply(Request::KeyboardBacklight(set));

    c.send(Request::ScreenPower(false));
    let led = "sys/class/leds/surface::kbd_backlight";
    fs::write(c.machine(&format!("{led}/max_brightness")), "3\n").unwrap();
    fs::write(c.machine(&format!("{led}/brightness")), "1\n").unwrap();
    for _ in 0..3 {
        assert!(backlight(None).is_err(), "not read while the screen is off");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    c.send(Request::ScreenPower(true));
    wait_for("the keyboard put on found by setting alone", || {
        backlight(Some(2)).ok()
    });
    fs::remove_dir_all(c.machine(led)).unwrap();
    wait_for("the keyboard taken off found by setting alone", || {
        backlight(Some(2)).err()
    });
}

#[test]
fn the_hotspot_is_dim_without_a_device_that_can_be_one() {
    let (c, _system) = with_system("no-hotspot", "952x1520", &[]);
    open(&c);
    wait_for("NetworkManager read", || {
        (tile(&c, "wifi")? == (Some(true), "Home".into())).then_some(())
    });
    assert_eq!(tile(&c, "hotspot"), None, "left out");
    c.configure("version = 1\n[control_center]\nshow_unavailable = true\n");
    wait_for("shown, dim, when asked for", || {
        (tile(&c, "hotspot")? == (None, "없음".into())).then_some(())
    });
}

fn hotspot_system(name: &str, hotspot: services::Hotspot) -> (Compositor, System) {
    let dir = std::env::temp_dir().join(format!("subline-cc-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let system = System::start_with(&dir, hotspot);
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new("952x1520")
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    (c, system)
}

fn hotspot_card(c: &Compositor, kind: &str) -> subline_ipc::JoinState {
    wait_for(kind, || {
        c.state()
            .join
            .filter(|j| j.hotspot.as_deref() == Some(kind))
    })
}

#[test]
fn the_hotspot_asks_its_name_and_password_once_and_before_it_takes_wifi_down() {
    let (c, system) = hotspot_system(
        "hotspot",
        services::Hotspot {
            ap: true,
            ..Default::default()
        },
    );
    let host = fs::read_to_string("/proc/sys/kernel/hostname")
        .unwrap()
        .trim()
        .to_owned();
    open(&c);
    wait_for("NetworkManager read", || {
        (tile(&c, "hotspot")? == (Some(false), "꺼짐".into())).then_some(())
    });
    wait_for("the microphone's tile, which comes before it", || {
        tile(&c, "microphone").map(|_| ())
    });
    c.keep_still("hotspot-tile-off");
    c.cc_hold("tile:hotspot");
    wait_for("its detail, nothing saved yet", || {
        (detail(&c).as_deref() == Some("hotspot") && c.cc().rows.iter().any(|r| r.kind == "note"))
            .then_some(())
    });
    c.wait_still();

    c.cc_tap("switch");
    let card = hotspot_card(&c, "make");
    assert_eq!(
        (
            card.name.as_str(),
            card.password.chars().count(),
            card.ready
        ),
        (host.as_str(), 12, true),
        "offered the host's name and a password of twelve, shown"
    );
    assert!(!card.password.contains('•'), "{card:?}");
    c.keep_still("hotspot-make");
    c.join_tap("cancel");
    wait_for("cancelled", || c.state().join.is_none().then_some(()));
    assert!(
        !system.called("AddAndActivateConnection") && !system.called("DeactivateConnection"),
        "Wi-Fi is left alone: {:?}",
        system.calls()
    );
    assert_eq!(tile(&c, "hotspot").map(|t| t.0), Some(Some(false)));

    c.cc_tap("switch");
    hotspot_card(&c, "make");
    c.join_tap("password");
    wait_for("the password typed into", || {
        (c.state().join?.focus == "password").then_some(())
    });
    for code in [14; 12].into_iter().chain([25, 30, 31, 31, 17]) {
        c.send(Request::KeyTap { code });
    }
    wait_for("too short", || {
        let card = c.state().join?;
        (card.password == "passw" && !card.ready).then_some(())
    });
    c.join_tap("join");
    for code in [24, 19, 32, 2] {
        c.send(Request::KeyTap { code });
    }
    let card = wait_for("long enough", || {
        c.state().join.filter(|j| j.password == "password1")
    });
    assert!(card.ready, "the short one was refused and the card stayed");
    assert!(!system.called("AddAndActivateConnection"));
    c.join_tap("join");
    wait_for("made", || {
        system
            .called("AddAndActivateConnection ap subline-hotspot wpa-psk shared")
            .then_some(())
    });
    {
        let made = system.hotspot.lock().unwrap();
        assert_eq!(
            (made.ssid.as_str(), made.psk.as_str()),
            (&*host, "password1")
        );
    }
    wait_for("up, by its name", || {
        (tile(&c, "hotspot")? == (Some(true), host.clone())).then_some(())
    });
    assert!(
        c.state().notification_list.is_empty(),
        "nothing is told of the password: {:?}",
        c.state().notification_list
    );

    let text = |name: &str| row(&c, name).map(|r| r.text);
    wait_for("the detail says what is set", || {
        (text("이름")? == host && text("비밀번호")? == "•".repeat(9)).then_some(())
    });
    assert!(c.cc().rows.iter().any(|r| r.kind == "qr"), "{:?}", c.cc());
    c.wait_still();
    c.keep_still("hotspot-detail");
    c.cc_tap("row:비밀번호");
    wait_for("the password looked at", || {
        (text("비밀번호")? == "password1").then_some(())
    });

    c.cc_tap("switch");
    wait_for("stopped", || {
        system
            .called("DeactivateConnection /org/freedesktop/NetworkManager/ActiveConnection/2")
            .then_some(())
    });
    wait_for("down", || {
        (tile(&c, "hotspot")? == (Some(false), "꺼짐".into())).then_some(())
    });
    c.wait_still();

    c.cc_tap("switch");
    let card = hotspot_card(&c, "confirm");
    assert!(
        card.ready && card.hits.iter().all(|h| h.name != "password"),
        "only asked: {card:?}"
    );
    c.keep_still("hotspot-confirm");
    c.join_tap("join");
    wait_for("its saved connection again", || {
        system
            .called("ActivateConnection /org/freedesktop/NetworkManager/Settings/2 /")
            .then_some(())
    });
    wait_for("up again", || {
        (tile(&c, "hotspot")? == (Some(true), host.clone())).then_some(())
    });
    c.wait_still();

    c.cc_tap("row:이름과 비밀번호 바꾸기…");
    let card = hotspot_card(&c, "change");
    assert_eq!(
        (card.name.as_str(), card.password.as_str()),
        (&*host, "password1")
    );
    c.join_tap("name");
    wait_for("the name typed into", || {
        (c.state().join?.focus == "name").then_some(())
    });
    for code in std::iter::repeat_n(14, host.len()).chain([46, 30, 33, 18]) {
        c.send(Request::KeyTap { code });
    }
    wait_for("named anew", || {
        (c.state().join?.name == "cafe").then_some(())
    });
    c.join_tap("join");
    wait_for("saved, and started again as it", || {
        (system.called("Update uuid-of-subline-hotspot cafe ap")
            && system
                .calls()
                .iter()
                .filter(|c| c.starts_with("ActivateConnection"))
                .count()
                == 2)
            .then_some(())
    });
    wait_for("up as the new name", || {
        (tile(&c, "hotspot")? == (Some(true), "cafe".into()) && text("이름")? == "cafe")
            .then_some(())
    });
    c.cc_tap("back");
    wait_for("the tiles", || detail(&c).is_none().then_some(()));
    c.keep_still("hotspot-tile-on");
    assert_eq!(
        system
            .calls()
            .iter()
            .filter(|c| c.starts_with("AddAndActivateConnection"))
            .count(),
        1,
        "made once: {:?}",
        system.calls()
    );
}

#[test]
fn the_hotspot_turns_on_at_once_with_no_wifi_to_lose() {
    let (c, system) = hotspot_system(
        "hotspot-offline",
        services::Hotspot {
            ap: true,
            saved: true,
            offline: true,
            ..Default::default()
        },
    );
    open(&c);
    wait_for("NetworkManager read", || {
        (tile(&c, "hotspot")?.0 == Some(false)).then_some(())
    });
    wait_for("the microphone's tile, which comes before it", || {
        tile(&c, "microphone").map(|_| ())
    });
    c.cc_hold("tile:hotspot");
    wait_for("its detail, as saved", || {
        (row(&c, "이름")?.text == "tablet" && row(&c, "비밀번호")?.text == "•".repeat(12))
            .then_some(())
    });
    c.wait_still();
    c.cc_tap("switch");
    wait_for("started with nothing asked", || {
        system
            .called("ActivateConnection /org/freedesktop/NetworkManager/Settings/2 /")
            .then_some(())
    });
    assert!(c.state().join.is_none());
    wait_for("up", || {
        (tile(&c, "hotspot")? == (Some(true), "tablet".into())).then_some(())
    });
}

#[test]
fn the_vibration_tile_is_dim_without_a_motor_and_its_detail_sets_the_strengths() {
    let c = Compositor::new("952x1520")
        .config("version = 1\n[control_center]\nshow_unavailable = true\n")
        .start();
    open(&c);
    assert_eq!(
        tile(&c, "haptics"),
        Some((None, "없음".to_owned())),
        "shown, dim, on a machine without a motor"
    );
    c.cc_tap("tile:haptics");
    c.wait_still();
    assert!(
        !c.config_text().contains("[haptics]"),
        "nothing to turn without a motor: {}",
        c.config_text()
    );

    c.cc_hold("tile:haptics");
    wait_for("the detail", || (detail(&c)? == "haptics").then_some(()));
    c.wait_still();
    let rows = c.cc().rows;
    let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "진동 세기",
            "약하게",
            "보통",
            "세게",
            "키 진동 세기",
            "약하게",
            "보통",
            "세게",
            "설정 앱에서 더 보기"
        ]
    );
    assert_eq!(
        rows.iter()
            .filter(|r| r.on)
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>(),
        ["100%", "56%"],
        "the defaults are checked"
    );
    c.keep_still("haptics");
    c.cc_tap("row:약하게");
    wait_for("the tick's strength written", || {
        c.config_text().contains("strength = 0.4").then_some(())
    });
}

#[test]
fn a_panel_put_away_forgets_its_detail() {
    let c = Compositor::start("952x1520");
    open(&c);
    c.cc_hold("tile:keyboard");
    wait_for("the detail", || (detail(&c)? == "keyboard").then_some(()));
    c.wait_still();
    c.action(Action::ControlCenter);
    wait_for("the panel in", || c.state().control.is_none().then_some(()));
    c.wait_still();
    let state = open(&c);
    assert_eq!(state.detail, None, "opened again it shows its tiles");
    assert!(
        state.hits.iter().any(|h| h.name == "tile:keyboard"),
        "{:?}",
        state.hits
    );
}

#[test]
fn the_tiles_turn_in_pages_by_a_swipe_and_a_dot() {
    let c = Compositor::new("952x1520")
        .config("version = 1\n[control_center]\nshow_unavailable = true\n")
        .start();
    let state = open(&c);
    assert_eq!(
        state.page[..2],
        [0, 1],
        "every tile at once unless asked for pages"
    );
    assert!(!state.hits.iter().any(|h| h.name.starts_with("page:")));
    c.configure("version = 1\n[control_center]\nshow_unavailable = true\npages = true\n");
    wait_for("pages", || (c.cc().page[1] > 1).then_some(()));
    c.wait_still();
    let state = c.cc();
    let [page, pages, holds] = state.page;
    assert_eq!((page, holds), (0, 12), "three rows of four");
    assert_eq!(pages, state.tiles.len().div_ceil(12));
    assert!(pages > 1, "{} tiles", state.tiles.len());
    let shown = |c: &Compositor| {
        c.cc()
            .hits
            .into_iter()
            .filter_map(|h| h.name.strip_prefix("tile:").map(str::to_owned))
            .collect::<Vec<_>>()
    };
    let names: Vec<String> = state.tiles.iter().map(|t| t.name.clone()).collect();
    assert_eq!(shown(&c), names[..12], "the first page's alone");
    let height = state.rect[3];
    c.keep_still("pages-first");

    let from = c.cc_at(&format!("tile:{}", names[3]));
    let to = c.cc_at(&format!("tile:{}", names[0]));
    c.replay_finger(&common::drag(from, to, 200));
    wait_for("the next page", || (c.cc().page[0] == 1).then_some(()));
    c.wait_still();
    assert_eq!(shown(&c), names[12..names.len().min(24)]);
    assert_eq!(c.cc().rect[3], height, "the panel as high on every page");
    assert_eq!(
        state.tiles.iter().map(|t| t.on).collect::<Vec<_>>(),
        c.cc().tiles.iter().map(|t| t.on).collect::<Vec<_>>(),
        "the swipe tapped nothing"
    );
    c.keep_still("pages-second");

    c.cc_tap(&format!("page:{}", pages - 1));
    wait_for("the last page by its dot", || {
        (c.cc().page[0] == pages - 1).then_some(())
    });
    c.wait_still();
    c.cc_tap("page:0");
    wait_for("the first again", || (c.cc().page[0] == 0).then_some(()));
    c.wait_still();

    c.replay_finger(&common::drag(to, from, 200));
    c.wait_still();
    assert_eq!(c.cc().page[0], 0, "nothing before the first");

    c.configure(
        "version = 1\n[control_center]\nshow_unavailable = true\npages = true\npage_rows = 8\n",
    );
    wait_for("one page that holds them all", || {
        (c.cc().page[1] == 1).then_some(())
    });
    c.wait_still();
    let state = c.cc();
    assert!(
        !state.hits.iter().any(|h| h.name.starts_with("page:")),
        "no dots for one page"
    );
    assert_eq!(shown(&c).len(), names.len());
}

#[test]
fn settings_tiles_flip_what_the_file_says() {
    let c = Compositor::new("952x1520").start();
    open(&c);
    assert_eq!(
        tile(&c, "resource_monitor").map(|t| t.0),
        Some(Some(false)),
        "off in the tests' settings"
    );
    c.cc_tap("tile:resource_monitor");
    wait_for("the monitor on", || {
        (tile(&c, "resource_monitor")?.0 == Some(true)).then_some(())
    });
    wait_for("its readings on the top bar", || {
        (!c.state().top_bar_monitor.is_empty()).then_some(())
    });
    c.wait_still();
    for (name, key) in [
        ("grayscale", "grayscale = true"),
        ("reduce_motion", "motion = \"reduced\""),
        ("focus_dim", "dim = true"),
    ] {
        c.cc_tap(&format!("tile:{name}"));
        wait_for(name, || c.config_text().contains(key).then_some(()));
        c.wait_still();
    }
    assert!(
        c.config_text().contains("highlight = true")
            || !c.config_text().contains("highlight = false"),
        "the highlight the dimming needs: {}",
        c.config_text()
    );
    assert_eq!(tile(&c, "resource_monitor").map(|t| t.0), Some(Some(true)));
    assert_eq!(tile(&c, "reduce_motion").map(|t| t.0), Some(Some(true)));
    assert_eq!(
        tile(&c, "invert_colors"),
        None,
        "inverting needs the screen shader, which a CPU renderer has not"
    );

    c.cc_tap("tile:power_saver");
    wait_for("the saver's name under what it holds", || {
        (tile(&c, "reduce_motion")? == (Some(true), "절전".into())).then_some(())
    });
    c.cc_tap("tile:reduce_motion");
    wait_for("written though the saver still holds it", || {
        (!c.config_text().contains("motion = \"reduced\"")).then_some(())
    });
    wait_for("off, waiting for the saver", || {
        (tile(&c, "reduce_motion")? == (Some(false), "절전".into())).then_some(())
    });
    c.cc_tap("tile:power_saver");
    wait_for("the saver off", || {
        (tile(&c, "reduce_motion")? == (Some(false), "꺼짐".into())).then_some(())
    });

    c.cc_hold("tile:reduce_motion");
    wait_for("its detail", || (detail(&c)? == "motion").then_some(()));
    c.wait_still();
    assert_eq!(
        c.cc()
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.on))
            .collect::<Vec<_>>(),
        [
            ("모두", true),
            ("줄임", false),
            ("없음", false),
            ("설정 앱에서 더 보기", false)
        ]
    );
    c.cc_tap("row:없음");
    wait_for("no motion at all", || {
        c.config_text().contains("motion = \"off\"").then_some(())
    });
    wait_for("checked", || row(&c, "없음")?.on.then_some(()));
    assert_eq!(tile(&c, "reduce_motion"), Some((Some(true), "없음".into())));
}

#[test]
fn the_power_mode_is_picked_in_its_detail() {
    let (c, system) = with_system("power-mode", "952x1520", &[]);
    open(&c);
    wait_for("the daemon read", || {
        (tile(&c, "power_mode")? == (Some(false), "균형".into())).then_some(())
    });
    c.cc_tap("tile:power_mode");
    wait_for("its detail by a tap", || {
        (detail(&c)? == "power").then_some(())
    });
    c.wait_still();
    let rows = c.cc().rows;
    assert_eq!(
        rows.iter()
            .map(|r| (r.name.as_str(), r.on))
            .collect::<Vec<_>>(),
        [
            ("절전", false),
            ("균형", true),
            ("성능", false),
            ("화면 꺼짐", false),
            ("설정 앱에서 더 보기", false)
        ]
    );
    assert_eq!(row(&c, "화면 꺼짐").map(|r| r.text).as_deref(), Some("5분"));
    c.cc_tap("step:화면 꺼짐:+");
    wait_for("the next rung, not the next minute", || {
        c.config_text().contains("idle_off_min = 10").then_some(())
    });
    c.keep_still("power-mode");
    c.cc_tap("row:성능");
    wait_for("asked of the daemon", || {
        system.called("ActiveProfile performance").then_some(())
    });
    wait_for("checked", || row(&c, "성능")?.on.then_some(()));
    c.cc_tap("row:절전");
    wait_for("the saver by its row", || {
        system.called("ActiveProfile power-saver").then_some(())
    });
    wait_for("the shell saves too", || c.state().saving.then_some(()));
    wait_for("the saver's mark on the top bar", || {
        c.state().status.iter().any(|s| s == "saver").then_some(())
    });
    c.configure("version = 1\n[top_bar]\nmarks = \"quiet vpn\"\n");
    wait_for("left out of the marks", || {
        (!c.state().status.iter().any(|s| s == "saver")).then_some(())
    });
}

#[test]
fn the_vpn_tile_brings_up_the_last_used_and_its_detail_each() {
    let dir = std::env::temp_dir().join(format!("subline-cc-vpn-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let system = System::start_with(
        &dir,
        services::Hotspot {
            vpns: true,
            ..Default::default()
        },
    );
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new("952x1520")
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    open(&c);
    wait_for("the saved ones read", || {
        (tile(&c, "vpn")?.0 == Some(false)).then_some(())
    });
    wait_for("a battery that can be held", || {
        (tile(&c, "charge_limit")?.0 == Some(false)).then_some(())
    });

    c.cc_tap("tile:vpn");
    wait_for("the last used", || {
        system
            .called("ActivateConnection /org/freedesktop/NetworkManager/Settings/9")
            .then_some(())
    });
    wait_for("up, by its name", || {
        (tile(&c, "vpn")? == (Some(true), "Work".into())).then_some(())
    });
    wait_for("its mark on the top bar", || {
        c.state().status.iter().any(|s| s == "vpn").then_some(())
    });
    c.wait_still();
    c.cc_hold("tile:vpn");
    wait_for("its row at rest", || {
        (row(&c, "Work")?.text == "연결됨").then_some(())
    });
    wait_for("the detail", || (detail(&c)? == "vpn").then_some(()));
    c.wait_still();
    let rows = c.cc().rows;
    assert_eq!(
        rows.iter()
            .map(|r| (r.name.as_str(), r.text.as_str(), r.on))
            .collect::<Vec<_>>(),
        [("Home VPN", "연결 안 됨", false), ("Work", "연결됨", true)]
    );
    c.keep_still("vpn");
    c.cc_tap("row:Home VPN");
    wait_for("the other too", || {
        system
            .called("ActivateConnection /org/freedesktop/NetworkManager/Settings/8")
            .then_some(())
    });
    wait_for("both up", || {
        (row(&c, "Home VPN")?.text == "연결됨").then_some(())
    });
    c.cc_tap("switch");
    wait_for("both down by the switch", || {
        (system.called("DeactivateConnection /org/freedesktop/NetworkManager/ActiveConnection/8")
            && system
                .called("DeactivateConnection /org/freedesktop/NetworkManager/ActiveConnection/9"))
        .then_some(())
    });
    wait_for("off", || (tile(&c, "vpn")?.0 == Some(false)).then_some(()));
    c.cc_tap("back");
    c.wait_still();

    c.cc_tap("tile:charge_limit");
    wait_for("asked of UPower", || {
        system.called("EnableChargeThreshold true").then_some(())
    });
    wait_for("held at its limit", || {
        (tile(&c, "charge_limit")? == (Some(true), "80%".into())).then_some(())
    });
}

#[test]
fn the_keep_awake_detail_names_who_keeps_the_machine_awake() {
    let (c, system) = with_system("awake", "952x1520", &[]);
    assert_eq!(
        open(&c)
            .tiles
            .iter()
            .find(|t| t.name == "keep_awake")
            .map(|t| (t.on, t.text.clone())),
        Some((Some(false), "꺼짐".into()))
    );
    c.cc_hold("tile:keep_awake");
    wait_for("the detail", || {
        (detail(&c).as_deref() == Some("keep_awake")).then_some(())
    });
    wait_for("nobody", || row(&c, "지금 잠들지 않게 막는 앱이 없어요"));

    let lock = |who: &str, why: &str| Inhibitor {
        what: "idle",
        who: who.into(),
        why: why.into(),
        mode: "block",
    };
    system.inhibit(vec![
        lock("agent", "Working\n\u{202e}in a\u{7} session"),
        lock("", &"long ".repeat(4000)),
    ]);
    let agent = wait_for("the one at work", || row(&c, "agent"));
    assert_eq!(agent.text, "Working in a session");
    let unnamed = row(&c, "이름 없는 프로그램").expect("one without a name");
    assert!(unnamed.text.len() < 200, "{}", unnamed.text.len());
    assert!(row(&c, "잠만 막는 앱").is_some());
    assert_eq!(
        tile(&c, "keep_awake"),
        Some((Some(false), "앱이 막는 중".into()))
    );
    c.wait_still();
    c.keep("keep-awake-detail");

    system.inhibit((0..11).map(|i| lock(&format!("app {i}"), "")).collect());
    wait_for("the rest are counted", || row(&c, "외 3개"));
    assert!(row(&c, "app 7").is_some() && row(&c, "app 8").is_none());

    // More than can be of use, each with more to say than fits: the screen goes on moving.
    let much = "a ".repeat(2000);
    system.inhibit(
        (0..8000)
            .map(|i| lock(&format!("{i} {much}"), &much))
            .collect(),
    );
    wait_for("the flood", || row(&c, "외 248개"));
    c.wait_still();

    system.inhibit(Vec::new());
    wait_for("nobody again", || {
        row(&c, "지금 잠들지 않게 막는 앱이 없어요")
    });
}

#[test]
fn what_this_machine_lacks_has_no_tile() {
    let (c, _system) = with_system("no-vpn", "952x1520", &[]);
    open(&c);
    wait_for("NetworkManager read", || {
        (tile(&c, "wifi")? == (Some(true), "Home".into())).then_some(())
    });
    wait_for("the daemon read", || tile(&c, "power_mode").map(|_| ()));
    assert_eq!(
        (tile(&c, "vpn"), tile(&c, "charge_limit")),
        (None, None),
        "no saved VPN, a battery that cannot be held"
    );
}

#[test]
fn a_vpn_that_does_not_come_up_is_told() {
    let dir = std::env::temp_dir().join(format!("subline-cc-vpn-fails-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let system = System::start_with(
        &dir,
        services::Hotspot {
            vpns: true,
            vpn_fails: true,
            ..Default::default()
        },
    );
    let tools = system.tools();
    let envs: Vec<(&str, &Path)> = tools.iter().map(|(k, v)| (*k, v.as_path())).collect();
    let c = Compositor::new("952x1520")
        .args(&["--system-services"])
        .envs(&envs)
        .start();
    open(&c);
    wait_for("the saved ones read", || {
        (tile(&c, "vpn")?.0 == Some(false)).then_some(())
    });
    c.cc_tap("tile:vpn");
    wait_for("asked", || {
        system
            .called("ActivateConnection /org/freedesktop/NetworkManager/Settings/9")
            .then_some(())
    });
    let told = wait_for("told", || {
        c.state()
            .notification_list
            .into_iter()
            .find(|n| n.summary == "연결하지 못했어요")
    });
    assert_eq!(told.app, "VPN", "{told:?}");
    wait_for("off again", || {
        (tile(&c, "vpn")? == (Some(false), "꺼짐".into())).then_some(())
    });
}

#[test]
fn a_click_on_a_status_glyph_opens_where_it_is_changed_and_the_wheel_turns_the_sound() {
    let (c, system) = with_system("spots", "1280x800", &[]);
    wait_for("the sound read for the top bar", || {
        c.state()
            .status
            .iter()
            .any(|s| s == "volume-2")
            .then_some(())
    });
    c.wait_still();
    let over = |name: &str| {
        let (x, w) = wait_for(name, || {
            c.state().displays[0]
                .top_bar_spots
                .iter()
                .find(|s| s.0 == name)
                .map(|s| (s.1, s.2))
        });
        let [px, py] = c.outputs().pointer;
        c.pointer_by(x as f64 + w as f64 / 2.0 - px, 16.0 - py);
    };
    over("sound");
    c.click();
    wait_for("the sound's detail", || {
        (detail(&c)? == "sound").then_some(())
    });
    c.wait_still();
    c.click();
    wait_for("in again by the same click", || {
        (!c.state().control_center && !c.state().animating).then_some(())
    });

    c.send(subline_ipc::Request::PointerAxis { dx: 0.0, dy: -30.0 });
    wait_for("a step up by the wheel", || {
        system
            .wpctl_log()
            .contains("set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 5%+")
            .then_some(())
    });
    assert!(!c.state().control_center, "the wheel opens nothing");

    over("wifi");
    c.click();
    wait_for("the networks", || (detail(&c)? == "wifi").then_some(()));
    c.wait_still();
    over("clock");
    c.click();
    wait_for("the calendar", || {
        (c.state().notifications && c.state().panel_tab == "calendar").then_some(())
    });
}

/// The keep awake tile as the icons layout draws it, its name's place included.
fn keep_awake_drawn(c: &Compositor) -> Vec<[u8; 3]> {
    c.wait_still();
    let [x, y, w, h] = c
        .cc()
        .hits
        .into_iter()
        .find(|h| h.name == "tile:keep_awake")
        .expect("the keep awake tile in sight")
        .rect;
    let shot = c.screenshot();
    (y..y + h)
        .flat_map(|y| (x..x + w).map(move |x| (x, y)))
        .map(|(x, y)| shot.pixel((x as usize, y as usize)))
        .collect()
}

#[test]
fn the_icons_layout_shows_that_an_app_keeps_the_machine_awake() {
    for (look, text) in [("dots", 1.0), ("paper", 1.0), ("dots", 1.5), ("paper", 1.5)] {
        for language in ["en", "ko"] {
            let name = format!("awake-{look}-{text}-{language}");
            let (c, system) = with_system(&name, "952x1520", &[]);
            c.configure(&format!(
                "version = 1\n[appearance]\nlook = \"{look}\"\nlanguage = \"{language}\"\ntext_scale = {text:?}\n"
            ));
            open(&c);
            let off = keep_awake_drawn(&c);
            c.keep(&format!("{name}-off"));
            system.inhibit(vec![Inhibitor {
                what: "idle",
                who: "agent".into(),
                why: "Working".into(),
                mode: "block",
            }]);
            wait_for("the tile told", || {
                let (on, line) = tile(&c, "keep_awake")?;
                (on == Some(false) && ["Held by an app", "앱이 막는 중"].contains(&line.as_str()))
                    .then_some(())
            });
            let held = keep_awake_drawn(&c);
            c.keep(&format!("{name}-held"));
            c.cc_tap("tile:keep_awake");
            wait_for("on", || {
                (tile(&c, "keep_awake")?.0 == Some(true)).then_some(())
            });
            let on = keep_awake_drawn(&c);
            c.keep(&format!("{name}-on"));
            let light = |p: &[u8; 3]| p.iter().map(|c| *c as i32).sum::<i32>() / 3;
            let apart = |a: &[[u8; 3]], b: &[[u8; 3]]| {
                a.iter()
                    .zip(b)
                    .filter(|(a, b)| (light(a) - light(b)).abs() > 60)
                    .count()
            };
            assert!(apart(&off, &held) > 100, "{name}: as plain off");
            assert!(apart(&on, &held) > 100, "{name}: as on");
        }
    }
}
