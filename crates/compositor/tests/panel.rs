//! The notifications panel's tabs: 알림, 달력, 시스템, 미디어. A 952x1520 portrait display at scale 1:
//! the panel is 504 wide from x 224, its top at 38, and its tab header 44 tall.

mod common;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering},
};

use common::{Bus, Compositor, client::TestWindow, drag, shell::TestLock, wait_for};
use subline_ipc::{Action, Request};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const W: f64 = 952.0;
const H: f64 = 1520.0;
const TAB_Y: f64 = 64.0;
/// The tabs' middles: 알림, 달력, 시스템, 미디어.
const TABS: [f64; 4] = [293.0, 415.0, 537.0, 659.0];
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
    wait_for(&format!("{n} watching the monitor"), || (c.state().monitor_watchers == n).then_some(()));
}

/// Evdev codes, pressed in order and let go in reverse.
fn keys(c: &Compositor, codes: &[u32]) {
    for &code in codes {
        c.send(Request::Key { code, pressed: true });
    }
    for &code in codes.iter().rev() {
        c.send(Request::Key { code, pressed: false });
    }
}

const CTRL: u32 = 29;
const SHIFT: u32 = 42;
const TAB: u32 = 15;
const LEFT: u32 = 105;
const RIGHT: u32 = 106;

#[test]
fn tabs_switch_by_tap_swipe_keys_and_click() {
    let c = Compositor::start_with("952x1520", 0, &[], &[]);
    c.action(Action::Notifications);
    c.wait_still();
    let state = c.state();
    assert!(state.notifications);
    assert_eq!(state.panel_tab, "notifications");
    assert_eq!(state.monitor_watchers, 0, "the monitor is not read unless its tab is in sight");

    c.tap(at(TABS[2], TAB_Y));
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

    keys(&c, &[CTRL, TAB]);
    wait_tab(&c, "media");
    keys(&c, &[CTRL, TAB]);
    wait_tab(&c, "notifications");
    keys(&c, &[CTRL, SHIFT, TAB]);
    wait_tab(&c, "media");
    keys(&c, &[RIGHT]);
    c.wait_still();
    assert_eq!(c.state().panel_tab, "media", "Right stops at the last");
    keys(&c, &[LEFT]);
    wait_tab(&c, "monitor");

    let [x, y] = c.outputs().pointer;
    c.pointer_by(TABS[0] - x, TAB_Y - y);
    c.click();
    wait_tab(&c, "notifications");
    c.pointer_by(TABS[2] - TABS[0], 0.0);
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
    let c = Compositor::start_with("952x1520", 0, &[], &[]);
    c.wait_still();
    let shapes = || c.state().shape_bakes;
    let before = shapes();
    c.action(Action::Notifications);
    c.wait_still();
    for tab in [1, 2, 3, 0, 2] {
        c.tap(at(TABS[tab], TAB_Y));
        wait_tab(&c, ["notifications", "calendar", "monitor", "media"][tab]);
    }
    assert_eq!(shapes(), before, "no big shape for the panel");
}

#[test]
fn the_monitor_is_let_go_while_the_session_is_locked() {
    let c = Compositor::start_with("952x1520", 0, &[], &[]);
    c.action(Action::Notifications);
    c.wait_still();
    c.tap(at(TABS[2], TAB_Y));
    wait_tab(&c, "monitor");
    watchers(&c, 1);

    let lock = TestLock::lock(&c.wayland, 0xff20a040);
    wait_for("locked", || lock.locked.load(Ordering::Relaxed).then_some(()));
    watchers(&c, 0);
    lock.unlock();
    wait_for("unlocked", || (!c.state().locked).then_some(()));
    watchers(&c, 1);
}

#[test]
fn tabs_can_be_turned_off() {
    let c = Compositor::start_configured("952x1520", 0, "version = 1\n[panel]\ncalendar_tab = false\nsystem_tab = false\nmedia_tab = false\n");
    c.action(Action::Notifications);
    c.wait_still();
    // No header: a tap where it would be is on the page, and a swipe there goes nowhere.
    c.replay_finger(&drag(at(600.0, TAB_Y), at(200.0, TAB_Y), 200));
    c.wait_still();
    assert_eq!(c.state().panel_tab, "notifications");
    keys(&c, &[CTRL, TAB]);
    c.wait_still();
    assert_eq!(c.state().panel_tab, "notifications");
    assert_eq!(c.state().monitor_watchers, 0);

    // Two tabs, each half the header; the settings file is read within a second.
    c.configure("version = 1\n[panel]\ncalendar_tab = false\nmedia_tab = false\n");
    wait_for("the system tab", || {
        c.tap(at(600.0, TAB_Y));
        std::thread::sleep(std::time::Duration::from_millis(100));
        (c.state().panel_tab == "monitor").then_some(())
    });
    c.wait_still();
    watchers(&c, 1);
    c.configure("version = 1\n[panel]\ncalendar_tab = false\nsystem_tab = false\n");
    wait_tab(&c, "notifications");
    watchers(&c, 0);
}

/// The system tab drawn in `style` with the fake machine: memory at 48 %, a battery at 80 %.
fn system_tab(style: &str) -> Compositor {
    let c = Compositor::start_configured("952x1520", 0, &format!("version = 1\n[panel]\nsystem_style = \"{style}\"\n"));
    c.action(Action::Notifications);
    c.wait_still();
    c.tap(at(TABS[2], TAB_Y));
    wait_tab(&c, "monitor");
    watchers(&c, 1);
    c
}

const ACCENT: [u8; 3] = [53, 132, 228];

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 8)
}

/// Waits until some pixel of the box from `from` to `to` is near `color`.
fn wait_color(c: &Compositor, what: &str, from: (usize, usize), to: (usize, usize), color: [u8; 3]) {
    wait_for(what, || {
        let shot = c.screenshot();
        (from.1..to.1).any(|y| (from.0..to.0).any(|x| near(shot.pixel((x, y)), color))).then_some(())
    });
}

#[test]
fn the_list_style_draws_no_figures() {
    let c = system_tab("list");
    wait_color(&c, "the memory bar", (240, 216), (300, 222), ACCENT);
    assert_eq!(c.state().figure_bakes, 0);
    // Another style is taken up as the settings file changes.
    c.configure("version = 1\n[panel]\nsystem_style = \"dots\"\n");
    wait_color(&c, "the black card", (640, 92), (660, 98), [17, 18, 20]);
}

#[test]
fn the_cards_style_rings_the_battery() {
    let c = system_tab("cards");
    // The battery's card is the fourth, right of the temperature's; its ring is filled past
    // its right side at 80 %, and not at all where the memory's ring, at 48 %, ends left of its top.
    wait_color(&c, "the battery's ring", (545, 220), (552, 226), ACCENT);
    let shot = c.screenshot();
    assert!(near(shot.pixel((531, 107)), ACCENT), "the memory's ring starts from its top");
    assert!(!near(shot.pixel((509, 109)), ACCENT), "and stops short of it");
    assert!(c.state().figure_bakes > 0);
}

#[test]
fn the_graphs_style_charts_memory() {
    let c = system_tab("graphs");
    // The memory chart's line ends in a dot at the right edge, halfway up.
    wait_color(&c, "the memory chart's end", (700, 226), (712, 244), ACCENT);
    assert!(c.state().figure_bakes > 0);
}

#[test]
fn the_dots_style_is_a_black_card() {
    let c = system_tab("dots");
    wait_color(&c, "the black card", (640, 92), (660, 98), [17, 18, 20]);
    // The battery's tile, the third, lights eight of its ten dots.
    let shot = c.screenshot();
    let dots: Vec<bool> = (0..10).map(|k| near(shot.pixel((574 + 12 * k, 277)), [242, 242, 242])).collect();
    assert_eq!(dots, [true, true, true, true, true, true, true, true, false, false]);
    assert!(near(shot.pixel((682, 277)), [42, 43, 46]), "the rest dark");
    assert!(c.state().figure_bakes > 0);
}

/// An MPRIS player of the test's own, which notes what it is asked.
struct Fake {
    calls: Arc<Mutex<Vec<String>>>,
}

struct FakeRoot {
    name: &'static str,
    calls: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl FakeRoot {
    fn raise(&self) {
        self.calls.lock().unwrap().push("Raise".into());
    }

    #[zbus(property)]
    fn identity(&self) -> String {
        self.name.to_owned()
    }
}

struct FakePlayer {
    status: &'static str,
    title: &'static str,
    calls: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl FakePlayer {
    fn play_pause(&self) {
        self.calls.lock().unwrap().push("PlayPause".into());
    }

    fn next(&self) {
        self.calls.lock().unwrap().push("Next".into());
    }

    fn play(&self) {
        self.calls.lock().unwrap().push("Play".into());
    }

    fn pause(&self) {
        self.calls.lock().unwrap().push("Pause".into());
    }

    fn stop(&self) {
        self.calls.lock().unwrap().push("Stop".into());
    }

    fn previous(&self) {
        self.calls.lock().unwrap().push("Previous".into());
    }

    fn set_position(&self, track: OwnedObjectPath, position: i64) {
        self.calls.lock().unwrap().push(format!("SetPosition {} {position}", track.as_str()));
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.status.to_owned()
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let value = |v: Value| OwnedValue::try_from(v).unwrap();
        HashMap::from([
            ("mpris:trackid".to_owned(), value(Value::from(ObjectPath::try_from("/track/1").unwrap()))),
            ("mpris:length".to_owned(), OwnedValue::from(200_000_000i64)),
            ("xesam:title".to_owned(), value(Value::from(self.title))),
            ("xesam:artist".to_owned(), value(Value::from(vec!["Band"]))),
        ])
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        10_000_000
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
}

impl Fake {
    fn start(bus: &Bus, name: &'static str, status: &'static str, title: &'static str) -> (Self, zbus::blocking::Connection) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let conn = zbus::blocking::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .serve_at("/org/mpris/MediaPlayer2", FakeRoot { name, calls: calls.clone() })
            .unwrap()
            .serve_at("/org/mpris/MediaPlayer2", FakePlayer { status, title, calls: calls.clone() })
            .unwrap()
            .name(format!("org.mpris.MediaPlayer2.{name}"))
            .unwrap()
            .build()
            .unwrap();
        (Self { calls }, conn)
    }

    fn wait(&self, what: &str) -> String {
        wait_for(what, || self.calls.lock().unwrap().iter().find(|c| c.starts_with(what)).cloned())
    }
}

#[test]
fn the_media_tab_commands_the_active_player_and_switches() {
    let bus = Bus::start();
    let (one, _one) = Fake::start(&bus, "one", "Playing", "Song One");
    let (two, _two) = Fake::start(&bus, "two", "Paused", "Song Two");
    let c = Compositor::start_with("952x1520", 0, &["--notifications"], &[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))]);
    wait_for("the players", || (c.state().media_player.as_deref() == Some("org.mpris.MediaPlayer2.one")).then_some(()));
    c.action(Action::Notifications);
    c.wait_still();
    c.tap(at(TABS[3], TAB_Y));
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
    assert!(call.starts_with("SetPosition /track/1 ") && (position - 50e6).abs() < 1e6, "{call}");
    // Dragged along, it goes where the finger lets go.
    c.replay_finger(&drag(at(300.0, bar_y), at(240.0 + 354.0, bar_y + 40.0), 300));
    wait_for("the second seek", || one.calls.lock().unwrap().iter().filter(|c| c.starts_with("SetPosition")).nth(1).cloned());
    assert!(c.state().notifications, "the bar keeps the finger from the panel");

    // The other player, listed below, becomes the one shown and commanded.
    c.tap(at(476.0, row_y));
    wait_for("two chosen", || (c.state().media_player.as_deref() == Some("org.mpris.MediaPlayer2.two")).then_some(()));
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
    let c = Compositor::start_with("952x1520", 0, &["--notifications"], &[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))]);
    wait_for("the players", || (c.state().media_player.as_deref() == Some("org.mpris.MediaPlayer2.one")).then_some(()));
    for (code, call) in [(164, "PlayPause"), (163, "Next"), (165, "Previous"), (166, "Stop"), (200, "Play"), (201, "Pause")] {
        c.send(Request::DeviceKey { code });
        one.wait(call);
    }
    assert!(two.calls.lock().unwrap().is_empty(), "only the active player hears them");
}

#[test]
fn many_players_at_once_are_all_read() {
    let bus = Bus::start();
    let _players: Vec<_> = (0..40).map(|i| Fake::start(&bus, Box::leak(format!("p{i}").into_boxed_str()), "Paused", "Song")).collect();
    let _last = Fake::start(&bus, "zz", "Playing", "Last");
    let c = Compositor::start_with("952x1520", 0, &["--notifications"], &[("DBUS_SESSION_BUS_ADDRESS", Path::new(&bus.address))]);
    wait_for("the players", || (c.state().media_player.as_deref() == Some("org.mpris.MediaPlayer2.zz")).then_some(()));
}

const PANEL_BG: [u8; 3] = [33, 36, 41];

/// Every pixel of the box from `from` to `to` that is not the panel's own color.
fn not_panel(shot: &common::Shot, from: (usize, usize), to: (usize, usize)) -> Vec<((usize, usize), [u8; 3])> {
    (from.1..to.1)
        .flat_map(|y| (from.0..to.0).map(move |x| (x, y)))
        .map(|p| (p, shot.pixel(p)))
        .filter(|(_, c)| c.iter().zip(PANEL_BG).any(|(a, b)| a.abs_diff(b) > 2))
        .collect()
}

#[test]
fn nothing_under_the_panel_shows_through_it() {
    let c = Compositor::start_with("952x1520", 0, &[], &[]);
    c.wait_still();
    let home = c.screenshot();
    // Home's clock stands in the panel's middle, under the gap between the tabs and 알림 없음,
    // and its date line beside that text.
    let clock = ((300, 88), (650, 112));
    let date = ((380, 120), (440, 140));
    assert!(!not_panel(&home, clock.0, clock.1).is_empty(), "home's clock is there");
    c.action(Action::Notifications);
    c.wait_still();
    let shot = c.screenshot();
    for (what, (from, to)) in [("clock", clock), ("date", date)] {
        let seen = not_panel(&shot, from, to);
        assert!(seen.is_empty(), "home's {what} shows through the panel: {:?}", &seen[..seen.len().min(5)]);
    }
    c.action(Action::Notifications);
    c.wait_still();

    let w = TestWindow::open(&c.wayland, "test.white", 0xffffffff);
    wait_for("the window drawn", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    c.wait_still();
    assert_eq!(c.screenshot().pixel((475, 100)), [255, 255, 255]);
    c.action(Action::Notifications);
    c.wait_still();
    let seen = not_panel(&c.screenshot(), (240, 88), (712, 112));
    assert!(seen.is_empty(), "the window shows through the panel: {:?}", &seen[..seen.len().min(5)]);
}
