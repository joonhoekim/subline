//! The notification center's tabs: 알림, 달력, 타이머, 시스템, 미디어, 파일, 트레이. A 952x1520 portrait display at scale 1:
//! the panel is 504 wide from x 224, its top at 38, and its tab header 44 tall.

mod common;

use std::{path::Path, sync::atomic::Ordering};

use common::{Bus, Compositor, client::TestWindow, drag, media::Fake, shell::TestLock, wait_for};
use subline_ipc::{Action, Request};

const W: f64 = 952.0;
const H: f64 = 1520.0;
const TAB_Y: f64 = 64.0;
/// The page under the header starts here.
const PAGE_Y: f64 = 82.0;

fn at(x: f64, y: f64) -> (f64, f64) {
    (x / W, y / H)
}

fn wait_tab(c: &Compositor, tab: &str) {
    wait_for(tab, || (c.state().panel_tab == tab).then_some(()));
    c.wait_still();
}

fn watchers(c: &Compositor, n: usize) {
    wait_for(&format!("{n} watching the monitor"), || {
        (c.state().monitor_watchers == n).then_some(())
    });
}

const CTRL: u32 = 29;
const SHIFT: u32 = 42;
const TAB: u32 = 15;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;

#[test]
fn tabs_switch_by_tap_swipe_keys_and_click() {
    let c = Compositor::start("952x1520");
    c.action(Action::Notifications);
    c.wait_still();
    let state = c.state();
    assert!(state.notifications);
    assert_eq!(state.panel_tab, "notifications");
    assert_eq!(
        state.monitor_watchers, 0,
        "the monitor is not read unless its tab is in sight"
    );

    c.tap_tab("monitor");
    wait_tab(&c, "monitor");
    watchers(&c, 1);

    // Pulled across the header the pages follow; let go past halfway, the next one springs in.
    c.replay_finger(&drag(at(600.0, TAB_Y), at(300.0, TAB_Y), 200));
    wait_tab(&c, "media");
    watchers(&c, 0);
    // However far, one tab per swipe.
    c.replay_finger(&drag(at(300.0, TAB_Y), at(900.0, TAB_Y), 200));
    wait_tab(&c, "monitor");
    // Not far enough: back where it was.
    c.replay_finger(&drag(at(500.0, TAB_Y), at(400.0, TAB_Y), 600));
    wait_tab(&c, "monitor");

    // Sideways over the page is the page's; the tabs stay.
    c.replay_finger(&drag(at(300.0, 400.0), at(800.0, 400.0), 200));
    c.wait_still();
    assert_eq!(c.state().panel_tab, "monitor");
    assert!(c.state().notifications);

    c.keys(&[CTRL, TAB]);
    wait_tab(&c, "media");
    c.keys(&[CTRL, TAB]);
    wait_tab(&c, "files");
    c.keys(&[CTRL, TAB]);
    wait_tab(&c, "tray");
    c.keys(&[CTRL, TAB]);
    wait_tab(&c, "notifications");
    c.keys(&[CTRL, SHIFT, TAB]);
    wait_tab(&c, "tray");
    c.keys(&[RIGHT]);
    c.wait_still();
    assert_eq!(c.state().panel_tab, "tray", "Right stops at the last");
    c.keys(&[LEFT]);
    wait_tab(&c, "files");
    c.keys(&[LEFT]);
    wait_tab(&c, "media");
    c.keys(&[LEFT]);
    wait_tab(&c, "monitor");

    let [x, y] = c.outputs().pointer;
    let (first, third) = (c.tab_middle("notifications"), c.tab_middle("monitor"));
    c.pointer_by(first.0 - x, first.1 - y);
    c.click();
    wait_tab(&c, "notifications");
    c.pointer_by(third.0 - first.0, 0.0);
    c.click();
    wait_tab(&c, "monitor");

    // Closed, the tab is kept, and the monitor let go.
    c.action(Action::Notifications);
    c.wait_still();
    assert!(!c.state().notifications);
    watchers(&c, 0);
    assert_eq!(c.state().panel_tab, "monitor");
    c.action(Action::Notifications);
    c.wait_still();
    assert_eq!(c.state().panel_tab, "monitor", "opens on the last tab");
    watchers(&c, 1);
}

/// The panel's height follows the page's as the tabs slide: its background is not rasterized
/// anew at each height.
#[test]
fn the_panel_grows_with_its_page_without_rasterizing_it() {
    let c = Compositor::start("952x1520");
    c.wait_still();
    let shapes = || c.state().shape_bakes;
    let before = shapes();
    c.action(Action::Notifications);
    c.wait_still();
    for tab in ["calendar", "monitor", "media", "notifications", "monitor"] {
        c.tap_tab(tab);
        wait_tab(&c, tab);
    }
    assert_eq!(shapes(), before, "no big shape for the panel");
}

#[test]
fn the_monitor_is_let_go_while_the_session_is_locked() {
    let c = Compositor::start("952x1520");
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("monitor");
    wait_tab(&c, "monitor");
    watchers(&c, 1);

    let lock = TestLock::lock(&c.wayland, 0xff20a040);
    wait_for("locked", || {
        lock.locked.load(Ordering::Relaxed).then_some(())
    });
    watchers(&c, 0);
    lock.unlock();
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    watchers(&c, 1);
}

#[test]
fn tabs_can_be_turned_off() {
    let c = Compositor::new("952x1520")
        .config(
            "version = 1\n[panel]\ncalendar_tab = false\ntimer_tab = false\nsystem_tab = false\nmedia_tab = false\nfiles_tab = false\ntray_tab = false\n",
        )
        .start();
    c.action(Action::Notifications);
    c.wait_still();
    // No header: a tap where it would be is on the page, and a swipe there goes nowhere.
    c.replay_finger(&drag(at(600.0, TAB_Y), at(200.0, TAB_Y), 200));
    c.wait_still();
    assert_eq!(c.state().panel_tab, "notifications");
    c.keys(&[CTRL, TAB]);
    c.wait_still();
    assert_eq!(c.state().panel_tab, "notifications");
    assert_eq!(c.state().monitor_watchers, 0);

    // Two tabs, each half the header.
    c.configure(
        "version = 1\n[panel]\ncalendar_tab = false\ntimer_tab = false\nmedia_tab = false\nfiles_tab = false\ntray_tab = false\n",
    );
    c.wait_still();
    c.tap(at(600.0, TAB_Y));
    wait_tab(&c, "monitor");
    c.wait_still();
    watchers(&c, 1);
    c.configure(
        "version = 1\n[panel]\ncalendar_tab = false\ntimer_tab = false\nsystem_tab = false\nfiles_tab = false\ntray_tab = false\n",
    );
    wait_tab(&c, "notifications");
    watchers(&c, 0);
}

/// The system tab drawn in `style` with the fake machine: memory at 48 %, a battery at 80 %.
/// Without the timer tab, whose figures the tabs would slide past on the way.
fn system_tab(style: &str) -> Compositor {
    system_tab_on("952x1520", style)
}

fn system_tab_on(size: &str, style: &str) -> Compositor {
    let c = Compositor::new(size)
        .config(&format!(
            "version = 1\n[panel]\ntimer_tab = false\nsystem_style = \"{style}\"\n"
        ))
        .start();
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("monitor");
    wait_tab(&c, "monitor");
    watchers(&c, 1);
    c
}

const ACCENT: [u8; 3] = [53, 132, 228];

/// Waits until some pixel of the box from `from` to `to` is near `color`.
fn wait_color(
    c: &Compositor,
    what: &str,
    from: (usize, usize),
    to: (usize, usize),
    color: [u8; 3],
) {
    wait_for(what, || {
        let shot = c.screenshot();
        (from.1..to.1)
            .any(|y| (from.0..to.0).any(|x| common::near(shot.pixel((x, y)), color, 8)))
            .then_some(())
    });
}

#[test]
fn the_list_style_bars_memory_and_gives_way_as_the_settings_change() {
    let c = system_tab("list");
    wait_color(&c, "the memory bar", (240, 196), (300, 202), ACCENT);
    // Another style is taken up as the settings file changes.
    c.configure("version = 1\n[panel]\nsystem_style = \"dots\"\n");
    wait_color(&c, "the black card", (640, 92), (660, 98), [17, 18, 20]);
}

#[test]
fn each_look_keeps_its_own_system_tab_style() {
    let c = system_tab("list");
    let config = |look: &str| {
        format!(
            "version = 1\n[appearance]\nlook = \"{look}\"\n[panel]\nsystem_style = \"list\"\n[look.default]\nsystem = \"dots\"\n"
        )
    };
    c.configure(&config("default"));
    wait_color(
        &c,
        "the black card of the look's own style",
        (640, 92),
        (660, 98),
        [17, 18, 20],
    );
    c.configure(&config("braun"));
    wait_for(
        "the list the file gives the looks without their own",
        || (!common::near(c.screenshot().pixel((650, 95)), [17, 18, 20], 8)).then_some(()),
    );
}

#[test]
fn the_cards_style_rings_the_battery() {
    let c = system_tab("cards");
    // The battery's card is right of the temperature's, under the loads'; its ring is filled past
    // its right side at 80 %, and the memory's, at 48 %, not as far as its left.
    wait_color(&c, "the battery's ring", (545, 248), (552, 254), ACCENT);
    let shot = c.screenshot();
    assert!(
        common::near(shot.pixel((437, 112)), ACCENT, 8),
        "the memory's ring starts from its top"
    );
    assert!(
        !common::near(shot.pixel((415, 131)), ACCENT, 8),
        "and stops short of it"
    );
    assert!(c.state().figure_bakes > 0);
}

#[test]
fn the_dots_style_is_a_black_card() {
    let c = system_tab("dots");
    wait_color(&c, "the black card", (640, 92), (660, 98), [17, 18, 20]);
    // The battery's tile, the fourth of two by two, lights eight of its ten dots.
    let shot = c.screenshot();
    let dots: Vec<bool> = (0..10)
        .map(|k| common::near(shot.pixel((500 + 16 * k, 439)), [242, 242, 242], 8))
        .collect();
    assert_eq!(
        dots,
        [true, true, true, true, true, true, true, true, false, false]
    );
    assert!(
        common::near(shot.pixel((644, 439)), [42, 43, 46], 8),
        "the rest dark"
    );
    assert!(c.state().figure_bakes > 0);
}

/// On a display too low for it the page scrolls 62 down, its end the battery's bar 20 above the
/// panel's bottom at 348, and a finger pulling on from there closes the panel.
#[test]
fn the_system_tab_scrolls_where_it_does_not_fit() {
    const LOW: f64 = 360.0;
    const PAGE_UP: u32 = 104;
    const PAGE_DOWN: u32 = 109;
    let c = system_tab_on("952x360", "list");
    let top = || wait_color(&c, "the memory bar", (240, 196), (300, 202), ACCENT);
    let end = |how: &str| wait_color(&c, how, (240, 322), (300, 328), ACCENT);
    top();
    let up = || {
        c.replay_finger(&drag(
            (476.0 / W, 320.0 / LOW),
            (476.0 / W, 120.0 / LOW),
            200,
        ));
        c.wait_still();
    };
    up();
    end("the battery's bar, the finger having scrolled");
    assert!(c.state().notifications, "the panel stays");
    c.keys(&[PAGE_UP]);
    top();
    c.keys(&[PAGE_DOWN]);
    end("the battery's bar, the key having scrolled");
    c.wait_still();
    up();
    assert!(!c.state().notifications, "pulled on at its end it closes");
}

#[test]
fn the_media_tab_commands_the_active_player_and_switches() {
    let bus = Bus::start();
    let (one, _one) = Fake::start(&bus, "one", "Playing", "Song One");
    let (two, _two) = Fake::start(&bus, "two", "Paused", "Song Two");
    let c = Compositor::new("952x1520")
        .args(&["--notifications"])
        .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
        .start();
    wait_for("the players", || {
        (c.state().media_player.as_deref() == Some("org.mpris.MediaPlayer2.one")).then_some(())
    });
    c.action(Action::Notifications);
    c.wait_still();
    c.tap_tab("media");
    wait_tab(&c, "media");

    // The page: the art 16 below its top, the position bar under the art, the buttons under the times.
    let (bar_y, buttons_y, row_y) = (PAGE_Y + 144.0, PAGE_Y + 218.0, PAGE_Y + 316.0);
    c.tap(at(476.0, buttons_y));
    one.wait("PlayPause");
    c.tap(at(390.0, buttons_y));
    one.wait("Previous");
    c.tap(at(562.0, buttons_y));
    one.wait("Next");
    // A quarter along the track (472 wide from 240): to a quarter of 200 s.
    c.tap(at(240.0 + 118.0, bar_y));
    let call = one.wait("SetPosition");
    let position: f64 = call.rsplit(' ').next().unwrap().parse().unwrap();
    assert!(
        call.starts_with("SetPosition /track/1 ") && (position - 50e6).abs() < 1e6,
        "{call}"
    );
    // Dragged along, it goes where the finger lets go.
    c.replay_finger(&drag(
        at(300.0, bar_y),
        at(240.0 + 354.0, bar_y + 40.0),
        300,
    ));
    wait_for("the second seek", || {
        one.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with("SetPosition"))
            .nth(1)
            .cloned()
    });
    assert!(
        c.state().notifications,
        "the bar keeps the finger from the panel"
    );

    // The other player, listed below, becomes the one shown and commanded.
    c.tap(at(476.0, row_y));
    wait_for("two chosen", || {
        (c.state().media_player.as_deref() == Some("org.mpris.MediaPlayer2.two")).then_some(())
    });
    c.wait_still();
    c.tap(at(476.0, buttons_y));
    two.wait("PlayPause");
    c.tap(at(300.0, PAGE_Y + 60.0));
    two.wait("Raise");
    assert!(!one.calls.lock().unwrap().iter().any(|c| c == "Raise"));
}

#[test]
fn media_keys_command_the_active_player() {
    let bus = Bus::start();
    let (one, _one) = Fake::start(&bus, "one", "Playing", "Song One");
    let (two, _two) = Fake::start(&bus, "two", "Paused", "Song Two");
    let c = Compositor::new("952x1520")
        .args(&["--notifications"])
        .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
        .start();
    wait_for("the players", || {
        (c.state().media_player.as_deref() == Some("org.mpris.MediaPlayer2.one")).then_some(())
    });
    for (code, call) in [
        (164, "PlayPause"),
        (163, "Next"),
        (165, "Previous"),
        (166, "Stop"),
        (200, "Play"),
        (201, "Pause"),
    ] {
        c.send(Request::DeviceKey { code });
        one.wait(call);
    }
    assert!(
        two.calls.lock().unwrap().is_empty(),
        "only the active player hears them"
    );
}

#[test]
fn many_players_at_once_are_all_read() {
    let bus = Bus::start();
    let _players: Vec<_> = (0..40)
        .map(|i| {
            Fake::start(
                &bus,
                Box::leak(format!("p{i}").into_boxed_str()),
                "Paused",
                "Song",
            )
        })
        .collect();
    let _last = Fake::start(&bus, "zz", "Playing", "Last");
    let c = Compositor::new("952x1520")
        .args(&["--notifications"])
        .envs(&[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))])
        .start();
    wait_for("the players", || {
        (c.state().media_player.as_deref() == Some("org.mpris.MediaPlayer2.zz")).then_some(())
    });
}

const PANEL_BG: [u8; 3] = [33, 36, 41];

/// Every pixel of the box from `from` to `to` that is not the panel's own color.
fn not_panel(
    shot: &common::Shot,
    from: (usize, usize),
    to: (usize, usize),
) -> Vec<((usize, usize), [u8; 3])> {
    (from.1..to.1)
        .flat_map(|y| (from.0..to.0).map(move |x| (x, y)))
        .map(|p| (p, shot.pixel(p)))
        .filter(|(_, c)| c.iter().zip(PANEL_BG).any(|(a, b)| a.abs_diff(b) > 2))
        .collect()
}

#[test]
fn nothing_under_the_panel_shows_through_it() {
    let c = Compositor::start("952x1520");
    c.wait_still();
    let home = c.screenshot();
    // Home's clock stands in the panel's middle, under the gap between the tabs and 알림 없음,
    // and its date line beside that text.
    let clock = ((300, 88), (650, 112));
    let date = ((380, 120), (440, 140));
    assert!(
        !not_panel(&home, clock.0, clock.1).is_empty(),
        "home's clock is there"
    );
    c.action(Action::Notifications);
    c.wait_still();
    let shot = c.screenshot();
    for (what, (from, to)) in [("clock", clock), ("date", date)] {
        let seen = not_panel(&shot, from, to);
        assert!(
            seen.is_empty(),
            "home's {what} shows through the panel: {:?}",
            &seen[..seen.len().min(5)]
        );
    }
    c.action(Action::Notifications);
    c.wait_still();

    let w = TestWindow::open(&c.wayland, "test.white", 0xffffffff);
    wait_for("the window drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    c.wait_still();
    assert_eq!(c.screenshot().pixel((475, 100)), [255, 255, 255]);
    c.action(Action::Notifications);
    c.wait_still();
    let seen = not_panel(&c.screenshot(), (240, 88), (712, 112));
    assert!(
        seen.is_empty(),
        "the window shows through the panel: {:?}",
        &seen[..seen.len().min(5)]
    );
}

/// Over the open panel the mouse is the panel's or nothing's: on every page neither the right
/// button nor the wheel reach the window under it, and Esc closes the panel where the page does
/// not use it.
#[test]
fn on_every_page_the_mouse_stays_with_the_panel_and_esc_closes_it() {
    const ESC: u32 = 1;
    let c = Compositor::start("952x1520");
    let w = c.open("test.a", 0xff808080);
    c.wait_still();
    let reached = || {
        (
            w.pointer.buttons.load(std::sync::atomic::Ordering::Relaxed),
            w.pointer.scrolls.load(std::sync::atomic::Ordering::Relaxed),
        )
    };
    c.action(Action::Notifications);
    c.wait_still();
    let tabs: Vec<String> = c.state().panel_tabs.into_iter().map(|t| t.name).collect();
    assert!(tabs.len() > 1, "{tabs:?}");
    for tab in &tabs {
        if !c.state().notifications {
            c.action(Action::Notifications);
            c.wait_still();
        }
        c.tap_tab(tab);
        wait_tab(&c, tab);
        c.wait_still();
        c.pointer_to((0.5, 0.4));
        c.click_secondary();
        c.send(subline_ipc::Request::PointerAxis { dx: 0.0, dy: 40.0 });
        c.wait_still();
        assert_eq!(reached(), (0, 0), "on {tab}");
        c.keys(&[ESC]);
        wait_for(&format!("Esc closing the panel on {tab}"), || {
            (!c.state().notifications).then_some(())
        });
    }
    c.action(Action::ControlCenter);
    c.wait_still();
    assert!(c.state().control.is_some());
    c.keys(&[ESC]);
    wait_for("Esc closing control center", || {
        c.state().control.is_none().then_some(())
    });
    assert_eq!(reached(), (0, 0));
}

/// On a wider display the panel takes 0.4 of the logical width, from 504 to 720, whatever the
/// display's scale makes of its pixels; the tabs and the timer's chips lie in it and take taps.
#[test]
fn the_panel_widens_with_the_logical_width_and_its_pages_follow() {
    for (size, width) in [
        ("1920x1080", 720),
        ("3840x2160@2", 720),
        ("1920x1080@1.5", 512),
    ] {
        let c = Compositor::start(size);
        c.action(Action::Notifications);
        c.wait_still();
        let o = &c.outputs().outputs[0];
        let view_w = (o.mode[0] as f64 / o.scale).round() as i32;
        let panel = wait_for("the panel", || c.state().panel_rect);
        assert_eq!(panel[2], width, "{size}");
        assert_eq!(panel[0], (view_w - width) / 2, "in the middle: {size}");
        let tabs = c.state().panel_tabs;
        assert_eq!(tabs.len(), 7, "{size}: {tabs:?}");
        assert!(
            tabs.iter()
                .all(|t| t.rect[0] >= panel[0] && t.rect[0] + t.rect[2] <= panel[0] + panel[2]),
            "{size}: {tabs:?}"
        );

        c.tap_tab("timer");
        wait_tab(&c, "timer");
        let preset = |name: &str| {
            wait_for(name, || {
                c.state().panel_timer.into_iter().find(|t| t.name == name)
            })
            .rect
        };
        let (one, thirty) = (preset("add:1"), preset("add:30"));
        assert!(
            thirty[0] + thirty[2] <= panel[0] + panel[2],
            "{size}: {thirty:?} in {panel:?}"
        );
        assert_eq!(
            one[1] == thirty[1],
            width == 720,
            "one row only when wide: {size}"
        );
        c.tap_rect(preset("add:10"));
        preset("set:600");
    }
}
