//! The top bar's status glyphs follow the machine: the battery's charge, charging and low, Wi-Fi's
//! signal and connection, Bluetooth's radio and links. The test machine has a battery at 80 % and
//! Wi-Fi up with no signal told; the control center is opened so the machine is read every 2 s.

mod common;

use std::fs;

use common::{Compositor, Shot, wait_for};
use subline_ipc::Action;

/// The machine's glyphs, without the clipboard's button.
fn status(c: &Compositor, want: &[&str]) {
    wait_for(&format!("the top bar to show {want:?}"), || {
        (c.state()
            .status
            .iter()
            .filter(|s| *s != "clipboard")
            .collect::<Vec<_>>()
            == want)
            .then_some(())
    });
}

/// Pixels of the top bar's right side (1280 wide at scale 1) that `pred` takes.
fn count(shot: &Shot, pred: impl Fn([u8; 3]) -> bool) -> usize {
    (980..1280)
        .flat_map(|x| (0..32).map(move |y| (x, y)))
        .filter(|&p| pred(shot.pixel(p)))
        .count()
}

fn red([r, g, b]: [u8; 3]) -> bool {
    r > 180 && g < 90 && b < 90
}

fn green([r, g, b]: [u8; 3]) -> bool {
    g > 160 && r < 100 && b < 160
}

#[test]
fn glyphs_follow_the_machine_and_are_drawn_once() {
    let c = Compositor::start("1280x800");
    c.action(Action::ControlCenter);
    status(&c, &["wifi-4", "battery-80"]);
    c.wait_still();
    wait_for("the keyboard's glyphs rasterized ahead", || {
        c.state().osk_prepared.then_some(())
    });
    let shot = c.screenshot();
    assert_eq!((count(&shot, red), count(&shot, green)), (0, 0));
    let bakes = c.state().glyph_bakes;
    for _ in 0..3 {
        assert!(c.screenshot().same(&shot));
    }
    assert_eq!(c.state().glyph_bakes, bakes, "drawn once, not every frame");

    fs::write(c.machine("/sys/class/power_supply/BAT0/capacity"), "12\n").unwrap();
    status(&c, &["saver", "wifi-4", "battery-12-low"]);
    assert!(
        c.state().saving,
        "the low battery turned the saver on, which its mark tells"
    );
    assert!(count(&c.screenshot(), red) > 0, "low is red");
    fs::write(
        c.machine("/sys/class/power_supply/BAT0/status"),
        "Charging\n",
    )
    .unwrap();
    status(&c, &["wifi-4", "battery-12-charging"]);
    let shot = c.screenshot();
    assert_eq!(count(&shot, red), 0, "not red while charging");
    assert!(count(&shot, green) > 0, "charging is green");
    fs::write(
        c.machine("/sys/class/power_supply/BAT0/status"),
        "Not charging\n",
    )
    .unwrap();
    status(&c, &["wifi-4", "battery-12-plugged"]);

    fs::write(
        c.machine("/proc/net/wireless"),
        "Inter-| sta-|\n face | tus |\n wlan0: 0000   20.  -85.  -256  0 0 0 0 0 0\n",
    )
    .unwrap();
    status(&c, &["wifi-1", "battery-12-plugged"]);
    fs::write(c.machine("/sys/class/net/wlan0/operstate"), "down\n").unwrap();
    status(&c, &["wifi-disconnected", "battery-12-plugged"]);

    fs::write(c.machine("/sys/class/bluetooth/hci0/rfkill0/soft"), "1\n").unwrap();
    fs::write(c.machine("/sys/class/bluetooth/hci0/rfkill0/hard"), "0\n").unwrap();
    fs::create_dir(c.machine("/sys/class/bluetooth/hci0:256")).unwrap();
    fs::write(c.machine("/sys/class/power_supply/BAT0/capacity"), "13\n").unwrap();
    status(&c, &["wifi-disconnected", "battery-13-plugged"]);
    fs::write(c.machine("/sys/class/bluetooth/hci0/rfkill0/soft"), "0\n").unwrap();
    status(
        &c,
        &[
            "bluetooth-connected",
            "wifi-disconnected",
            "battery-13-plugged",
        ],
    );
    fs::remove_dir(c.machine("/sys/class/bluetooth/hci0:256")).unwrap();
    status(
        &c,
        &["bluetooth", "wifi-disconnected", "battery-13-plugged"],
    );
}

fn readings(c: &Compositor, want: &[&str]) {
    wait_for(&format!("the top bar to read {want:?}"), || {
        (c.state().top_bar_monitor == want).then_some(())
    });
}

#[test]
fn the_monitor_reads_the_machine_and_a_click_opens_the_system_tab() {
    let c = Compositor::new("1280x800")
        .config("version = 1\n[top_bar]\nmonitor = true\n")
        .start();
    readings(&c, &["ram 48%", "net ↑0B ↓0B"]);
    fs::write(c.machine("/proc/stat"), "cpu  300 0 300 1100 100 0 0 0 0 0\ncpu0 150 0 150 550 50 0 0 0 0 0\ncpu1 150 0 150 550 50 0 0 0 0 0\n").unwrap();
    readings(&c, &["cpu 50% 45°", "ram 48%", "net ↑0B ↓0B"]);
    c.wait_still();
    let (x, w) = wait_for("the readings drawn", || {
        c.state().displays[0].top_bar_monitor
    });
    assert!(x > 640 && x + w < 1280, "on the right: {x} {w}");
    let [px, py] = c.outputs().pointer;
    c.pointer_by(x as f64 + 10.0 - px, 16.0 - py);
    c.click();
    wait_for("the system tab", || {
        (c.state().notifications && c.state().panel_tab == "monitor").then_some(())
    });

    c.configure("version = 1\n\n[top_bar]\nmonitor = false\n");
    readings(&c, &[]);
    wait_for("no readings drawn", || {
        c.state().displays[0]
            .top_bar_monitor
            .is_none()
            .then_some(())
    });
}
