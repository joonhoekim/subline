//! Drawers: a tile is put into one and taken out again, it comes out over the windows from an
//! edge and goes away without its app ending, its bar's buttons act, an empty one out takes the
//! next window, and an edge zone pulls its drawer out with the finger.

mod common;

use std::sync::atomic::Ordering;

use common::{Compositor, client::TestWindow, near, wait_for};
use subline_ipc::{Action, DrawerState, Request, View};

const RED: (u32, [u8; 3]) = (0xffc02020, [0xc0, 0x20, 0x20]);
const BLUE: (u32, [u8; 3]) = (0xff2040c0, [0x20, 0x40, 0xc0]);
const GREEN: (u32, [u8; 3]) = (0xff20a040, [0x20, 0xa0, 0x40]);

fn tiled(c: &Compositor) -> Vec<String> {
    c.state()
        .cells
        .iter()
        .flat_map(|w| &w.tiles)
        .filter_map(|c| c.window.app_id.clone())
        .collect()
}

/// Drawers of nobody's come from the right edge in these tests, as most of them measure one there.
const RIGHT: &str = "version = 1\n[drawer]\nside = \"right\"\n";

fn start() -> Compositor {
    Compositor::new("1520x952").config(RIGHT).start()
}

/// What a key bound to `binding` does.
fn perform(c: &Compositor, binding: &str) {
    assert_eq!(
        c.send(Request::Perform(binding.into())),
        subline_ipc::Response::Handled,
        "{binding}"
    );
}

/// The focused tile is put away; the drawer it went into, as the state calls it.
fn put(c: &Compositor) -> usize {
    let tile = c.focused_app().expect("a focused tile");
    c.action(Action::SendToDrawer);
    let d = wait_for("the tile in a drawer", || {
        c.state()
            .drawers
            .into_iter()
            .find(|d| app(d) == Some(tile.as_str()))
    });
    c.wait_still();
    d.drawer
}

/// The focused tile into the drawer of edge zone `zone`, which is left away.
fn into_zone(c: &Compositor, zone: &str) {
    perform(c, &format!("drawer:{zone}"));
    let n = wait_for("the zone's drawer out", || {
        c.state()
            .drawers
            .into_iter()
            .find(|d| d.zone.as_deref() == Some(zone) && d.open)
    })
    .drawer;
    assert_eq!(put(c), n, "into the empty drawer that is out");
    c.send(Request::DrawerButton {
        drawer: n,
        button: "hide".into(),
    });
    c.wait_still();
}

fn drawer(c: &Compositor, n: usize) -> Option<DrawerState> {
    c.state().drawers.into_iter().find(|d| d.drawer == n)
}

/// Drawer `n` at rest.
fn settled(c: &Compositor, n: usize) -> DrawerState {
    c.wait_still();
    drawer(c, n).unwrap_or_else(|| panic!("no drawer {n}: {:?}", c.state().drawers))
}

fn button(d: &DrawerState, name: &str) -> [i32; 4] {
    d.buttons
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no button {name}: {:?}", d.buttons))
        .rect
}

fn app(d: &DrawerState) -> Option<&str> {
    d.window.as_ref().and_then(|w| w.app_id.as_deref())
}

/// The bar's height: what the drawer is taller than the window it asks for.
fn bar(d: &DrawerState) -> i32 {
    d.rest[3] - d.size[1]
}

#[test]
fn a_tile_goes_into_a_drawer_comes_out_over_the_windows_and_back_to_a_tile() {
    let c = start();
    let a = c.open("test.a", RED.0);
    let b = c.open("test.b", BLUE.0);
    assert_eq!(tiled(&c), ["test.a", "test.b"]);

    put(&c);
    let d = settled(&c, 1);
    assert_eq!(
        (app(&d), d.open, d.paused, d.rect),
        (Some("test.b"), false, true, [0; 4]),
        "put away, not shown"
    );
    assert_eq!(tiled(&c), ["test.a"], "out of the grid");
    assert_eq!(c.focused_app().as_deref(), Some("test.a"));
    wait_for("the window told it is suspended", || {
        b.suspended.load(Ordering::Relaxed).then_some(())
    });
    a.caught_up();
    let area = c.state().work_area;
    assert_eq!(a.drawn().0 as i32, area[2], "the tile left has the cell");

    c.send(Request::Drawer(1));
    let d = settled(&c, 1);
    b.caught_up();
    assert_eq!(
        (d.open, d.paused, d.keys, d.edge.as_str()),
        (true, false, true, "right")
    );
    assert_eq!(d.rect, d.rest);
    let gap = area[0] + area[2] - d.rest[0] - d.rest[2];
    assert!(
        gap > 0 && gap < 40,
        "a small gap sets it apart from the tiles: {gap}"
    );
    assert_eq!(
        d.rest,
        [
            area[0] + area[2] - 760 - gap,
            area[1] + gap,
            760,
            area[3] - 2 * gap
        ],
        "half of the work area, by its right edge with the gap around it"
    );
    assert!(bar(&d) > 40, "a bar a finger can press: {}", bar(&d));
    assert_eq!(
        (b.drawn().0 as i32, b.drawn().1 as i32),
        (d.size[0], d.size[1]),
        "the window fills the drawer under its bar"
    );
    assert!(!b.suspended.load(Ordering::Relaxed));
    assert_eq!(
        a.drawn().0 as i32,
        area[2],
        "the tile under it keeps its size"
    );
    let shot = c.screenshot();
    let inside = (
        (d.rect[0] + d.rect[2] / 2) as usize,
        (d.rect[1] + bar(&d) + 100) as usize,
    );
    assert!(
        near(shot.pixel(inside), BLUE.1, 4),
        "the drawer's window over the tile: {:?}",
        shot.pixel(inside)
    );
    assert!(near(shot.pixel((200, 500)), RED.1, 4), "the tile beside it");
    assert!(
        !near(
            shot.pixel((
                (d.rect[0] + 200) as usize,
                (d.rect[1] + bar(&d) / 2) as usize
            )),
            RED.1,
            40
        ),
        "its bar is drawn over the tile"
    );

    assert_eq!(
        c.send(Request::DrawerButton {
            drawer: 1,
            button: "hide".into()
        }),
        subline_ipc::Response::Handled
    );
    let d = settled(&c, 1);
    assert_eq!(
        (app(&d), d.open, d.rect),
        (Some("test.b"), false, [0; 4]),
        "away, its window still in it"
    );
    wait_for("suspended again", || {
        b.suspended.load(Ordering::Relaxed).then_some(())
    });
    assert!(!b.closed.load(Ordering::Relaxed), "hiding is not closing");
    assert!(near(c.screenshot().pixel(inside), RED.1, 4));

    c.send(Request::Drawer(1));
    settled(&c, 1);
    c.send(Request::DrawerButton {
        drawer: 1,
        button: "take-out".into(),
    });
    c.wait_still();
    assert_eq!(tiled(&c), ["test.a", "test.b"], "a tile again");
    assert!(
        drawer(&c, 1).is_none(),
        "the drawer is empty and away: {:?}",
        c.state().drawers
    );
    assert_eq!(c.focused_app().as_deref(), Some("test.b"));
    wait_for("drawing again", || {
        (!b.suspended.load(Ordering::Relaxed)).then_some(())
    });
}

#[test]
fn the_bars_buttons_take_a_finger() {
    let c = start();
    let _a = c.open("test.a", RED.0);
    let b = c.open("test.b", BLUE.0);
    put(&c);
    c.send(Request::Drawer(1));
    let d = settled(&c, 1);
    let names: Vec<&str> = d.buttons.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(
        names,
        ["close", "take-out", "maximize", "hide"],
        "left to right"
    );
    for pair in d.buttons.windows(2) {
        let gap = pair[1].rect[0] - (pair[0].rect[0] + pair[0].rect[2]);
        assert!(
            gap >= 12 && pair[0].rect[2] >= 64,
            "buttons a finger wide with room between: {pair:?}"
        );
    }
    let [close, take_out, hide] = ["close", "take-out", "hide"].map(|name| button(&d, name));
    assert_eq!(close[0], d.rect[0], "closing the app is at the bar's start");
    assert!(
        take_out[0] - (close[0] + close[2]) > 200,
        "apart from the buttons that handle the drawer: {close:?} {take_out:?}"
    );
    assert_eq!(
        hide[0] + hide[2],
        d.rect[0] + d.rect[2],
        "hiding, done most, is in the corner"
    );
    let area = c.state().work_area;

    c.tap_rect(button(&d, "maximize"));
    let d = wait_for("maximized", || drawer(&c, 1).filter(|d| d.maximized));
    let d = settled(&c, d.drawer);
    b.caught_up();
    let gap = d.rest[0] - area[0];
    assert!(gap > 0 && gap < 40, "a small gap: {gap}");
    assert_eq!(
        d.rest,
        [
            area[0] + gap,
            area[1] + gap,
            area[2] - 2 * gap,
            area[3] - 2 * gap
        ],
        "all of the work area but the gap"
    );
    assert_eq!(
        (b.drawn().0 as i32, b.drawn().1 as i32),
        (d.rest[2], d.rest[3] - bar(&d))
    );
    assert_eq!(tiled(&c), ["test.a"], "still a drawer, not a tile");

    c.tap_rect(button(&d, "maximize"));
    let d = wait_for("its own size again", || {
        drawer(&c, 1).filter(|d| !d.maximized)
    });
    let d = settled(&c, d.drawer);
    assert_eq!(d.rest[2], 760);

    c.tap_rect(button(&d, "hide"));
    wait_for("away", || drawer(&c, 1).filter(|d| !d.open));
    let d = settled(&c, 1);
    assert_eq!(app(&d), Some("test.b"));

    c.send(Request::Drawer(1));
    let d = settled(&c, 1);
    c.tap_rect(button(&d, "close"));
    wait_for("asked to close", || {
        b.closed.load(Ordering::Relaxed).then_some(())
    });
    drop(b);
    wait_for("the drawer empty and away", || {
        drawer(&c, 1).is_none().then_some(())
    });
    assert_eq!(tiled(&c), ["test.a"]);
}

#[test]
fn a_press_outside_leaves_the_drawer_out_and_the_window_under_it_is_used() {
    let c = start();
    let a = c.open("test.a", RED.0);
    let b = c.open("test.b", BLUE.0);
    put(&c);
    c.send(Request::Drawer(1));
    let d = settled(&c, 1);
    assert!(d.keys);

    c.tap(c.at_px((200.0, 500.0)));
    wait_for("the tile's touch", || {
        (a.touch.downs.load(Ordering::Relaxed) == 1).then_some(())
    });
    let d = settled(&c, 1);
    assert_eq!(
        (d.open, d.keys),
        (true, false),
        "still out; the keys went to the tile"
    );
    assert_eq!(b.touch.downs.load(Ordering::Relaxed), 0);

    c.tap(c.at_px((
        (d.rect[0] + d.rect[2] / 2) as f64,
        (d.rect[1] + bar(&d) + 200) as f64,
    )));
    wait_for("the drawer window's touch", || {
        (b.touch.downs.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert!(settled(&c, 1).keys, "a press on it gives it the keys");
    assert_eq!(
        a.touch.downs.load(Ordering::Relaxed),
        1,
        "not the tile under it"
    );

    c.tap(c.at_px(((d.rect[0] + 200) as f64, (d.rect[1] + bar(&d) / 2) as f64)));
    c.wait_still();
    assert_eq!(
        (
            b.touch.downs.load(Ordering::Relaxed),
            a.touch.downs.load(Ordering::Relaxed)
        ),
        (1, 1),
        "the bar is the shell's"
    );

    c.action(Action::Overview);
    c.wait_still();
    assert_eq!(c.state().view, View::Overview);
    assert!(!settled(&c, 1).open, "no drawer out in the overview");
}

#[test]
fn an_empty_drawer_out_takes_the_next_window() {
    let c = start();
    let _a = c.open("test.a", RED.0);
    perform(&c, "drawer");
    let d = settled(&c, 1);
    assert_eq!(
        (d.open, app(&d), d.keys),
        (true, None, true),
        "out and empty, its search with the keys"
    );
    assert_eq!(c.focused_app().as_deref(), Some("test.a"));

    let g = TestWindow::open(&c.wayland, "test.g", GREEN.0);
    let d = wait_for("the window in the drawer", || {
        drawer(&c, 1).filter(|d| app(d) == Some("test.g") && d.size != [0, 0])
    });
    g.caught_up();
    c.wait_still();
    assert_eq!(tiled(&c), ["test.a"], "not a tile");
    assert_eq!(
        (g.drawn().0 as i32, g.drawn().1 as i32),
        (d.size[0], d.size[1])
    );
    assert!(settled(&c, 1).keys);

    let _r = c.open("test.r", BLUE.0);
    assert_eq!(
        tiled(&c),
        ["test.a", "test.r"],
        "the next one is a tile: the drawer is full"
    );
}

#[test]
fn the_keys_without_a_number_use_the_first_free_drawer_and_the_one_opened_last() {
    let c = start();
    let _a = c.open("test.a", RED.0);
    let _b = c.open("test.b", BLUE.0);
    c.action(Action::SendToDrawer);
    let d = settled(&c, 1);
    assert_eq!(
        (app(&d), d.open, d.recent),
        (Some("test.b"), false, true),
        "into the first free drawer"
    );
    c.action(Action::ToggleDrawer);
    assert!(settled(&c, 1).open);
    c.action(Action::ToggleDrawer);
    assert!(!settled(&c, 1).open);
    c.action(Action::ToggleDrawer);
    assert!(settled(&c, 1).keys);
    c.action(Action::SendToDrawer);
    c.wait_still();
    assert_eq!(
        tiled(&c),
        ["test.a", "test.b"],
        "with the keys in a drawer, its window comes out"
    );
    assert!(c.state().drawers.is_empty());
}

#[test]
fn an_edge_zone_pulls_its_drawer_out_with_the_finger() {
    let config = "version = 1\n[drawer]\nside = \"right\"\n[edges]\nleft.center = \"drawer\"\n";
    let c = Compositor::new("1520x952").config(config).start();
    let _a = c.open("test.a", RED.0);
    let b = c.open("test.b", BLUE.0);
    into_zone(&c, "left.center");
    let d = settled(&c, 1);
    assert!(d.bound, "a zone opens it");

    // 1520 px are 189 mm across: 0.01 a frame is 1.9 mm.
    let pull = |to: f64| -> Vec<(u64, u32, &'static str, (f64, f64))> {
        let mut events = vec![(0, 0, "down", (0.002, 0.5))];
        let steps = (to / 0.01).round() as u64;
        events
            .extend((1..=steps).map(|i| (i * 16_000, 0, "motion", (0.002 + 0.01 * i as f64, 0.5))));
        events.extend((1..=10).map(|i| ((steps + i) * 16_000, 0, "motion", (0.002 + to, 0.5))));
        events
    };
    let lift = |c: &Compositor, events: &[(u64, u32, &'static str, (f64, f64))]| {
        c.replay_events(&[(events.last().unwrap().0 + 16_000, 0, "up", (0.0, 0.0))])
    };

    let held = pull(0.2);
    c.replay_events(&held);
    let d = drawer(&c, 1).unwrap();
    assert_eq!((d.edge.as_str(), d.moving), ("left", true));
    let out = d.rect[0] + d.rect[2];
    assert!(
        (out - 304).abs() <= 24,
        "it has come as far as the finger, 0.2 of 1520: {:?}",
        d.rect
    );
    wait_for("drawing again as it comes", || {
        (!b.suspended.load(Ordering::Relaxed)).then_some(())
    });
    lift(&c, &held);
    let d = settled(&c, 1);
    assert_eq!(
        (d.open, d.keys),
        (true, true),
        "let go of far enough in, it comes out"
    );
    assert_eq!(
        d.rect[0] - c.state().work_area[0],
        d.rect[1] - c.state().work_area[1],
        "by the left edge, the gap from it as from the top"
    );

    c.send(Request::DrawerButton {
        drawer: 1,
        button: "hide".into(),
    });
    settled(&c, 1);
    let short = pull(0.03);
    c.replay_events(&short);
    lift(&c, &short);
    assert!(
        !settled(&c, 1).open,
        "let go of short of the stop, it goes back"
    );
}

/// The apps the last session had are started again with no token: one used to activate its
/// window brought the drawer it came back into out.
#[test]
fn a_drawers_window_is_saved_with_the_session_and_comes_back_into_its_drawer() {
    let dir = std::env::temp_dir().join(format!("subline-drawer-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("subline")).unwrap();
    std::fs::create_dir_all(dir.join("applications")).unwrap();
    let env = |app: &str| dir.join(format!("{app}.env"));
    for app in ["a", "b"] {
        std::fs::write(
            dir.join(format!("applications/test.{app}.desktop")),
            format!(
                "[Desktop Entry]\nType=Application\nName=T\nExec=sh -c \"env > {0}.part && mv {0}.part {0}\"\n",
                env(app).display()
            ),
        )
        .unwrap();
    }
    let envs = [
        ("XDG_STATE_HOME", dir.as_path()),
        ("XDG_DATA_HOME", dir.as_path()),
        ("XDG_CONFIG_HOME", dir.as_path()),
    ];
    let saved = || std::fs::read_to_string(dir.join("subline/session.json")).unwrap_or_default();
    {
        let c = Compositor::new("1520x952")
            .args(&["--session"])
            .envs(&envs)
            .start();
        let _a = c.open("test.a", RED.0);
        let _b = c.open("test.b", BLUE.0);
        put(&c);
        c.send(Request::Drawer(1));
        let d = settled(&c, 1);
        c.send(Request::DrawerButton {
            drawer: 1,
            button: "maximize".into(),
        });
        wait_for("saved in its drawer", || {
            let text: serde_json::Value = serde_json::from_str(&saved()).ok()?;
            let drawers = text.get("drawers")?.as_array()?;
            (drawers.len() == 1
                && drawers[0].get("whose").is_none()
                && drawers[0]["app_id"] == "test.b"
                && drawers[0]["maximized"] == true)
                .then_some(())
        });
        assert!(d.open);
        let text: serde_json::Value = serde_json::from_str(&saved()).unwrap();
        assert!(
            !text["arrangement"].to_string().contains("test.b"),
            "not among the grids' windows: {}",
            text["arrangement"]
        );
        assert!(text["arrangement"].to_string().contains("test.a"));
        c.send(Request::Power(subline_ipc::PowerHook::PrepareForShutdown(
            true,
        )));
    }
    let c = Compositor::new("1520x952")
        .args(&["--session"])
        .envs(&envs)
        .start();
    let _b = TestWindow::open(&c.wayland, "test.b", BLUE.0);
    let _a = TestWindow::open(&c.wayland, "test.a", RED.0);
    let d = wait_for("back in its drawer", || {
        drawer(&c, 1).filter(|d| app(d) == Some("test.b"))
    });
    assert_eq!(
        (d.open, d.maximized),
        (false, true),
        "away, as large as it was"
    );
    wait_for("the tile back", || (tiled(&c) == ["test.a"]).then_some(()));
    for app in ["a", "b"] {
        let started = wait_for("started again", || std::fs::read_to_string(env(app)).ok());
        assert!(
            !started
                .lines()
                .any(|l| l.starts_with("XDG_ACTIVATION_TOKEN=")
                    || l.starts_with("DESKTOP_STARTUP_ID=")),
            "test.{app} started again with no token to come forward with"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mouse_presses_the_drawers_window_and_its_bars_buttons() {
    let c = start();
    let a = c.open("test.a", RED.0);
    let b = c.open("test.b", BLUE.0);
    put(&c);
    c.send(Request::Drawer(1));
    let d = settled(&c, 1);
    c.tap(c.at_px((200.0, 500.0)));
    wait_for("the keys with the tile", || {
        (!drawer(&c, 1)?.keys).then_some(())
    });

    c.pointer_to(c.at_px((
        (d.rect[0] + d.rect[2] / 2) as f64,
        (d.rect[1] + bar(&d) + 200) as f64,
    )));
    c.click();
    wait_for("the click in the drawer's window", || {
        (b.pointer.buttons.load(Ordering::Relaxed) == 1).then_some(())
    });
    assert!(settled(&c, 1).keys, "a click gives it the keys");
    assert_eq!(
        a.pointer.buttons.load(Ordering::Relaxed),
        0,
        "not the tile under it"
    );

    c.pointer_to(c.at_px(((d.rect[0] + 200) as f64, (d.rect[1] + bar(&d) / 2) as f64)));
    c.click();
    c.wait_still();
    assert_eq!(
        (
            a.pointer.buttons.load(Ordering::Relaxed),
            b.pointer.buttons.load(Ordering::Relaxed)
        ),
        (0, 1),
        "the bar is the shell's: no window hears the click"
    );

    let [x, y, w, h] = button(&d, "hide");
    c.pointer_to(c.at_px(((x + w / 2) as f64, (y + h / 2) as f64)));
    c.click();
    wait_for("hidden by a click", || (!drawer(&c, 1)?.open).then_some(()));
}

#[test]
fn a_dialog_of_the_drawers_window_shows_in_the_drawers_middle() {
    let c = start();
    let _a = c.open("test.a", RED.0);
    perform(&c, "drawer");
    settled(&c, 1);
    let p = TestWindow::open_with_dialog(&c.wayland, "test.parent", BLUE.0);
    let d = wait_for("the parent in the drawer", || {
        drawer(&c, 1).filter(|d| app(d) == Some("test.parent") && d.size != [0, 0])
    });
    p.caught_up();
    c.wait_still();
    assert_eq!(
        tiled(&c),
        ["test.a"],
        "neither the window nor its dialog is a tile"
    );
    let middle = (
        (d.rect[0] + d.rect[2] / 2) as usize,
        (d.rect[1] + bar(&d) + d.size[1] / 2) as usize,
    );
    wait_for("the white dialog over the drawer's middle", || {
        (c.screenshot().pixel(middle) == [255, 255, 255]).then_some(())
    });
    assert!(
        near(
            c.screenshot()
                .pixel((middle.0, (d.rect[1] + bar(&d) + 40) as usize)),
            BLUE.1,
            4
        ),
        "the window around it"
    );

    c.send(Request::DrawerButton {
        drawer: 1,
        button: "hide".into(),
    });
    settled(&c, 1);
    assert!(
        near(c.screenshot().pixel(middle), RED.1, 4),
        "the dialog goes away with its drawer"
    );
}

#[test]
fn the_keyboard_coming_up_makes_the_drawer_smaller() {
    let c = start();
    let _a = c.open("test.a", RED.0);
    let b = c.open("test.b", BLUE.0);
    put(&c);
    c.send(Request::Drawer(1));
    let before = settled(&c, 1);
    c.action(Action::ToggleKeyboard);
    wait_for("the keyboard up", || c.state().osk.then_some(()));
    c.wait_still();
    let area = c.state().work_area;
    let after = settled(&c, 1);
    assert!(area[3] < before.rest[3], "the keyboard took room: {area:?}");
    assert_eq!(
        after.rest[1] + after.rest[3],
        area[1] + area[3] - (after.rest[1] - area[1]),
        "the drawer ends its gap above the keyboard"
    );
    b.caught_up();
    assert_eq!(
        b.drawn().1 as i32,
        after.size[1],
        "its window is asked for the smaller size"
    );
}

/// The dock's icon of drawer `n`, once the dock is still.
fn docked(c: &Compositor, n: usize) -> [i32; 4] {
    let d = settled(c, n);
    d.dock
        .unwrap_or_else(|| panic!("drawer {n} is not in the dock: {d:?}"))
}

fn middle(c: &Compositor, [x, y, w, h]: [i32; 4]) -> (f64, f64) {
    c.at_px(((x + w / 2) as f64, (y + h / 2) as f64))
}

#[test]
fn the_dock_lists_the_drawers_no_edge_opens_and_a_tap_opens_and_closes_one() {
    let config = "version = 1\n[drawer]\nside = \"right\"\n[edges]\nleft.center = \"drawer\"\n";
    let c = Compositor::new("1520x952").config(config).start();
    let _a = c.open("test.a", RED.0);
    let _b = c.open("test.b", BLUE.0);
    let _g = c.open("test.g", GREEN.0);
    into_zone(&c, "left.center");
    assert_eq!(put(&c), 2);
    c.wait_still();
    assert_eq!(tiled(&c), ["test.a"]);
    assert_eq!(settled(&c, 2).dock, None, "no dock up yet");

    c.action(Action::ToggleDock);
    let bound = settled(&c, 1);
    assert_eq!(
        (app(&bound), bound.bound, bound.dock),
        (Some("test.g"), true, None),
        "an edge opens it: not in the dock"
    );
    let icon = docked(&c, 2);
    // One running app, a line, the drawer: 52 px icons 12 apart, 14 for the line, 12 inside the panel.
    let left = (1520 - (2 * 52 + 12 + 14 + 24)) / 2 + 12;
    assert_eq!(
        (icon[0], icon[2], icon[3]),
        (left + 64 + 14, 52, 52),
        "after the one running app: the windows in drawers are not running apps"
    );
    assert_eq!(c.state().drawer_drop, None);

    c.tap(middle(&c, icon));
    wait_for("the drawer out", || drawer(&c, 2).filter(|d| d.open));
    let d = settled(&c, 2);
    assert_eq!(
        (app(&d), d.keys, d.edge.as_str()),
        (Some("test.b"), true, "right")
    );
    assert!(!c.state().dock, "the dock goes down");
    assert_eq!(tiled(&c), ["test.a"]);

    c.action(Action::ToggleDock);
    c.tap(middle(&c, docked(&c, 2)));
    wait_for("the drawer away", || drawer(&c, 2).filter(|d| !d.open));
    assert_eq!(
        app(&settled(&c, 2)),
        Some("test.b"),
        "its window still in it"
    );
}

#[test]
fn the_docks_menu_takes_a_drawers_window_out_or_closes_it_and_a_drag_does_not_pin_it() {
    let c = start();
    let _a = c.open("test.a", RED.0);
    let _b = c.open("test.b", BLUE.0);
    let g = c.open("test.g", GREEN.0);
    assert_eq!((put(&c), put(&c)), (1, 2));
    c.wait_still();
    assert_eq!(tiled(&c), ["test.a"]);
    c.action(Action::ToggleDock);
    // The menu's rows over an icon, as the dock tests have them: the last 42 above the panel, 56 apart.
    let row = |icon: [i32; 4], from_bottom: i32| {
        c.at_px((
            (icon[0] + icon[2] / 2) as f64,
            (icon[1] - 12 - 42 - 56 * from_bottom) as f64,
        ))
    };
    let hold = |at: (f64, f64)| {
        c.replay_events(&[(0, 0, "down", at)]);
        c.wait_held();
    };

    let icon = docked(&c, 1);
    hold(middle(&c, icon));
    c.replay_events(&[(700_000, 0, "up", middle(&c, icon))]);
    c.tap(row(icon, 0));
    wait_for("asked to close", || {
        g.closed.load(Ordering::Relaxed).then_some(())
    });
    drop(g);
    wait_for("the drawer empty", || drawer(&c, 1).is_none().then_some(()));

    let icon = docked(&c, 2);
    let at = middle(&c, icon);
    hold(at);
    let up = common::drag(at, (at.0, 0.4), 160);
    let moves: Vec<_> = up
        .iter()
        .skip(1)
        .map(|&(t, x, y)| (700_000 + t, 0, "motion", (x, y)))
        .collect();
    c.replay_events(&moves);
    c.replay_events(&[(moves.last().unwrap().0 + 8_000, 0, "up", (at.0, 0.4))]);
    c.wait_still();
    assert!(
        !c.config_text().contains("pinned"),
        "a drawer is not pinned: {}",
        c.config_text()
    );
    assert_eq!(docked(&c, 2), icon, "it stays where it was");

    c.tap(row(icon, 1));
    wait_for("a tile again", || {
        (tiled(&c) == ["test.a", "test.b"]).then_some(())
    });
    c.wait_still();
    assert!(c.state().drawers.is_empty(), "{:?}", c.state().drawers);
    assert_eq!(c.focused_app().as_deref(), Some("test.b"));
}

/// The middle of a tile's half in the overview of the middle cell at the default zoom.
const LEFT_HALF: (f64, f64) = (570.0 / 1520.0, 0.509);
const RIGHT_HALF: (f64, f64) = (950.0 / 1520.0, 0.509);

/// Holds the tile at `from` up in the overview, moves it to `to` and lets go there.
fn lift_and_drop(c: &Compositor, from: (f64, f64), to: impl FnOnce() -> (f64, f64)) {
    // Held still it opens the tile's menu; past the move threshold it is lifted.
    let past = (from.0, from.1 + 0.06);
    c.replay_events(&[(0, 0, "down", from)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "motion", past)]);
    let to = to();
    let moves: Vec<_> = common::drag(past, to, 160)
        .into_iter()
        .skip(1)
        .map(|(t, x, y)| (716_000 + t, 0, "motion", (x, y)))
        .collect();
    c.replay_events(&moves);
    c.replay_events(&[(moves.last().unwrap().0 + 8_000, 0, "up", to)]);
}

#[test]
fn in_the_overview_a_tile_dropped_on_the_docks_place_goes_into_the_first_free_drawer() {
    let c = Compositor::new("1520x952")
        .config(&format!("{}list = true\n", common::TWO_STAGES))
        .start();
    let _a = c.open("test.a", RED.0);
    let _b = c.open("test.b", BLUE.0);
    c.action(Action::Overview);
    c.wait_still();
    assert_eq!(
        c.state().drawer_drop,
        None,
        "no place to drop while nothing is lifted"
    );

    lift_and_drop(&c, LEFT_HALF, || RIGHT_HALF);
    c.wait_still();
    assert_eq!(
        tiled(&c),
        ["test.b", "test.a"],
        "dropped on a tile it trades places as before"
    );
    assert!(c.state().drawers.is_empty());

    lift_and_drop(&c, LEFT_HALF, || {
        let place = wait_for("the place to drop", || c.state().drawer_drop);
        // Two running apps, a line, the place.
        let left = (1520 - (3 * 52 + 2 * 12 + 14 + 24)) / 2 + 12;
        assert_eq!(
            (place[0], place[2], place[3]),
            (left + 2 * 64 + 14, 52, 52),
            "at the end of the dock"
        );
        middle(&c, place)
    });
    let d = wait_for("the window in the first free drawer", || drawer(&c, 1));
    c.wait_still();
    assert_eq!(
        (app(&d), d.open),
        (Some("test.b"), false),
        "put away, not shown"
    );
    assert_eq!(tiled(&c), ["test.a"], "out of the grid");
    let state = c.state();
    assert_eq!((state.view, state.drawer_drop), (View::Overview, None));
    let left = (1520 - (2 * 52 + 12 + 14 + 24)) / 2 + 12;
    assert_eq!(
        docked(&c, 1)[0],
        left + 64 + 14,
        "the dock lists it after the app left running"
    );
}

/// Drops the second of two tiles on the dock's place in the overview with `settings` under
/// `[drawer]` (and what follows it), and waits for the shell to be still: the window is in a
/// drawer and nothing of it is left on screen.
fn dropped_on_the_dock(settings: &str) {
    let c = Compositor::new("1520x952")
        .config(&format!(
            "{}list = true\n[drawer]\n{settings}",
            common::TWO_STAGES
        ))
        .start();
    let _a = c.open("test.a", RED.0);
    let _b = c.open("test.b", BLUE.0);
    c.action(Action::Overview);
    c.wait_still();
    assert!(c.screenshot().bounds(BLUE.1).is_some(), "the tile shows");
    lift_and_drop(&c, RIGHT_HALF, || {
        middle(&c, wait_for("the place to drop", || c.state().drawer_drop))
    });
    let d = wait_for("the window in a drawer", || drawer(&c, 1));
    assert_eq!((app(&d), d.open), (Some("test.b"), false), "{settings}");
    c.wait_still();
    assert_eq!(tiled(&c), ["test.a"], "{settings}");
    assert_eq!(
        c.screenshot().bounds(BLUE.1),
        None,
        "its tile is gone: {settings}"
    );
}

#[test]
fn a_tile_dropped_on_the_dock_is_gone_at_once_with_no_effect() {
    dropped_on_the_dock("drop_effect = \"none\"\n");
}

#[test]
fn a_tile_dropped_on_the_dock_shrinks_into_its_place_unless_told_otherwise() {
    dropped_on_the_dock("");
    dropped_on_the_dock("drop_effect = \"shrink\"\n");
}

#[test]
fn a_tile_dropped_on_the_dock_fades_out() {
    dropped_on_the_dock("drop_effect = \"fade\"\n");
}

#[test]
fn a_tile_dropped_on_the_dock_is_gone_at_once_with_motion_off_or_fades_with_it_reduced() {
    dropped_on_the_dock("drop_effect = \"shrink\"\n[appearance]\nmotion = \"off\"\n");
    dropped_on_the_dock("drop_effect = \"shrink\"\n[appearance]\nmotion = \"reduced\"\n");
}

fn pressed(w: &TestWindow, code: u32) -> bool {
    w.text.keys.lock().unwrap().contains(&(code, true))
}

#[test]
fn typing_into_a_drawers_window_calls_the_keyboard_and_over_home_the_keys_are_its() {
    let c = Compositor::new("952x1520").config(RIGHT).start();
    let t = TestWindow::open_typing(&c.wayland, "test.typing", BLUE.0);
    wait_for("the keyboard up for the tile", || {
        c.state().osk.then_some(())
    });
    put(&c);
    wait_for("the keyboard down: nothing is typed into", || {
        (!c.state().osk).then_some(())
    });
    c.wait_still();
    assert_eq!(
        c.state().view,
        View::Home,
        "the only tile went into the drawer"
    );

    c.send(Request::Drawer(1));
    wait_for("the keyboard up for the drawer's window, over home", || {
        c.state().osk.then_some(())
    });
    let d = settled(&c, 1);
    assert!(d.keys);
    let area = c.state().work_area;
    assert_eq!(
        d.rest[1] + d.rest[3],
        area[1] + area[3] - (d.rest[1] - area[1]),
        "the drawer ends its gap above the keyboard"
    );

    c.key(30);
    wait_for("the key in the drawer's window", || {
        (pressed(&t, 30)
            || !t.text.committed.lock().unwrap().is_empty()
            || !t.text.preedit.lock().unwrap().is_empty())
        .then_some(())
    });
    assert_eq!(c.state().view, View::Home);
    assert!(settled(&c, 1).open, "home's search did not take the letter");

    c.send(Request::DrawerButton {
        drawer: 1,
        button: "hide".into(),
    });
    wait_for("the keyboard down with the drawer", || {
        (!c.state().osk).then_some(())
    });
}

#[test]
fn the_overview_and_a_short_pull_give_the_keys_back_to_the_tile() {
    let config = "version = 1\n[drawer]\nside = \"right\"\n[edges]\nleft.center = \"drawer\"\n";
    let c = Compositor::new("1520x952").config(config).start();
    let a = c.open("test.a", RED.0);
    let b = c.open("test.b", BLUE.0);
    into_zone(&c, "left.center");
    c.send(Request::Drawer(1));
    assert!(settled(&c, 1).keys);
    c.key(30);
    wait_for("typed into the drawer's window", || {
        pressed(&b, 30).then_some(())
    });

    c.action(Action::Overview);
    c.wait_still();
    let d = settled(&c, 1);
    assert_eq!((d.open, d.keys), (false, false));
    c.action(Action::Overview);
    c.wait_still();
    c.key(31);
    wait_for("typed into the tile after the overview", || {
        pressed(&a, 31).then_some(())
    });
    assert!(!pressed(&b, 31), "the hidden window hears no key");

    let short: Vec<(u64, u32, &'static str, (f64, f64))> =
        std::iter::once((0, 0, "down", (0.002, 0.5)))
            .chain((1..=3).map(|i| (i * 16_000, 0, "motion", (0.002 + 0.01 * i as f64, 0.5))))
            .chain((4..=14).map(|i| (i * 16_000, 0, "motion", (0.032, 0.5))))
            .chain([(15 * 16_000, 0, "up", (0.0, 0.0))])
            .collect();
    c.replay_events(&short);
    let d = settled(&c, 1);
    assert_eq!(
        (d.open, d.keys),
        (false, false),
        "a pull let go of short gives no keys"
    );
    c.key(32);
    wait_for("typed into the tile after the short pull", || {
        pressed(&a, 32).then_some(())
    });
}

#[test]
fn a_tile_put_away_while_an_empty_drawer_is_out_goes_into_that_one() {
    let c = start();
    let _a = c.open("test.a", RED.0);
    let _b = c.open("test.b", BLUE.0);
    perform(&c, "drawer");
    let d = settled(&c, 1);
    assert_eq!(
        (d.open, app(&d)),
        (true, None),
        "a binding's own drawer, out and empty"
    );
    perform(&c, "drawer");
    wait_for("the same binding again sends the same drawer away", || {
        c.state().drawers.is_empty().then_some(())
    });
    perform(&c, "drawer");
    assert_eq!(c.state().drawers.len(), 1, "and brings that one out again");
    settled(&c, 1);

    assert_eq!(put(&c), 1, "into the drawer that is out, not a new one");
    let d = settled(&c, 1);
    assert_eq!(
        (app(&d), d.open, d.keys),
        (Some("test.b"), true, true),
        "shown at once, with the keys"
    );
    assert_eq!(tiled(&c), ["test.a"]);

    c.action(Action::SendToDrawer);
    c.wait_still();
    assert_eq!(
        tiled(&c),
        ["test.a", "test.b"],
        "with the keys in a drawer, its window comes out"
    );
    c.tap(c.at_px((200.0, 500.0)));
    let _g = c.open("test.g", GREEN.0);
    let n = put(&c);
    let d = settled(&c, n);
    assert_eq!(
        (n, d.open, d.bound),
        (2, false, false),
        "with none out, into one of nobody's, away"
    );
}

/// The index of the display at hand.
fn at_hand(c: &Compositor) -> usize {
    c.state().displays.iter().position(|d| d.focused).unwrap()
}

#[test]
fn on_two_displays_a_drawer_comes_out_where_it_is_asked_and_its_window_out_where_the_dock_is() {
    let c = Compositor::start("1520x952,1280x720");
    let _a = c.open("test.a", RED.0);
    let _b = c.open("test.b", BLUE.0);
    put(&c);
    c.send(Request::Drawer(1));
    let d = settled(&c, 1);
    assert_eq!(d.display.as_deref(), Some("headless"));
    c.send(Request::DrawerButton {
        drawer: 1,
        button: "hide".into(),
    });
    settled(&c, 1);

    c.action(Action::FocusDisplayRight);
    wait_for("the monitor at hand", || (at_hand(&c) == 1).then_some(()));
    c.send(Request::Drawer(1));
    let d = settled(&c, 1);
    assert_eq!(
        (d.open, d.display.as_deref()),
        (true, Some("headless-2")),
        "out on the display at hand"
    );
    assert!(
        d.rest[0] + d.rest[2] <= 1280 && d.rest[1] + d.rest[3] <= 720,
        "sized to that display: {:?}",
        d.rest
    );
    c.send(Request::DrawerButton {
        drawer: 1,
        button: "hide".into(),
    });
    settled(&c, 1);

    // Away, it was last out on the monitor; the panel's dock takes its window out onto the panel.
    c.action(Action::FocusDisplayLeft);
    wait_for("the panel at hand", || (at_hand(&c) == 0).then_some(()));
    c.action(Action::ToggleDock);
    let icon = docked(&c, 1);
    let at = middle(&c, icon);
    c.replay_events(&[(0, 0, "down", at)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "up", at)]);
    c.tap(c.at_px((
        (icon[0] + icon[2] / 2) as f64,
        (icon[1] - 12 - 42 - 56) as f64,
    )));
    wait_for("a tile again, on the panel", || {
        (tiled(&c) == ["test.a", "test.b"]).then_some(())
    });
    c.wait_still();
    assert_eq!(
        at_hand(&c),
        0,
        "the keyboard stays on the display whose dock was used"
    );
    let grids = c.state().grids;
    assert_eq!(
        grids
            .iter()
            .find(|g| g.display.as_deref() == Some("headless"))
            .map(|g| g.windows.len()),
        Some(2),
        "both windows on the panel's grid: {grids:?}"
    );
}

#[test]
fn a_drawers_window_with_a_shadow_hears_the_pointer_where_it_is_drawn() {
    let c = start();
    let _a = c.open("test.a", RED.0);
    // Its buffer reaches 40 px past its geometry on every side, as an app's own shadow does.
    let w = TestWindow::open_spec(
        &c.wayland,
        "test.shadow",
        BLUE.0,
        common::client::Spec {
            shadow: 40,
            ..Default::default()
        },
    );
    wait_for("the shadowed window focused", || {
        (c.focused_app().as_deref() == Some("test.shadow")).then_some(())
    });
    put(&c);
    c.send(Request::Drawer(1));
    let d = settled(&c, 1);
    w.caught_up();
    let body = (d.rect[0], d.rect[1] + bar(&d));
    c.pointer_to(c.at_px(((body.0 + 100) as f64, (body.1 + 30) as f64)));
    wait_for("the pointer on the window", || {
        (*w.pointer.at.lock().unwrap() != (0.0, 0.0)).then_some(())
    });
    c.wait_still();
    let (x, y) = *w.pointer.at.lock().unwrap();
    assert_eq!(
        (x.round() as i32, y.round() as i32),
        (40 + 100, 40 + 30),
        "100, 30 into the window's content, which begins 40 px into its surface"
    );
    c.click();
    wait_for("the click", || {
        (w.pointer.buttons.load(Ordering::Relaxed) == 1).then_some(())
    });
}

#[test]
fn a_drawer_of_nobodys_comes_from_the_top_and_a_binding_opens_what_it_says() {
    let dir = std::env::temp_dir().join(format!("subline-drawer-opens-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("ran");
    let script = dir.join("term");
    std::fs::write(
        &script,
        format!("#!/bin/sh\necho \"$@\" >> {}\n", log.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let config = format!(
        "version = 1\n[launch]\nterminal = \"{}\"\n[edges]\nleft.center = \"drawer:terminal:htop -d 5\"\n",
        script.display()
    );
    let c = Compositor::new("1520x952").config(&config).start();
    let _a = c.open("test.a", RED.0);
    let n = put(&c);
    c.send(Request::Drawer(n));
    let d = settled(&c, n);
    let area = c.state().work_area;
    assert_eq!(
        (d.edge.as_str(), d.zone.as_deref(), d.bound),
        ("top", None, false)
    );
    assert_eq!(
        d.rest[1] - area[1],
        d.rest[0] - area[0],
        "under the top bar, the gap around it"
    );
    assert_eq!(
        d.rest[2],
        area[2] - 2 * (d.rest[0] - area[0]),
        "across the display"
    );
    c.send(Request::DrawerButton {
        drawer: n,
        button: "hide".into(),
    });
    settled(&c, n);

    perform(&c, "drawer:left.center");
    let z = wait_for("the zone's drawer out", || {
        c.state()
            .drawers
            .into_iter()
            .find(|d| d.zone.as_deref() == Some("left.center") && d.open)
    });
    assert_eq!((z.edge.as_str(), z.bound, app(&z)), ("left", true, None));
    let ran = wait_for("the terminal run with the command", || {
        std::fs::read_to_string(&log).ok().filter(|t| !t.is_empty())
    });
    assert!(
        ran.trim().ends_with("htop -d 5"),
        "the chosen terminal, running what the binding says: {ran}"
    );
    let g = TestWindow::open(&c.wayland, "test.g", GREEN.0);
    wait_for("the window that comes goes into it", || {
        drawer(&c, z.drawer).filter(|d| app(d) == Some("test.g"))
    });
    drop(g);

    perform(&c, "terminal:uptime");
    wait_for("a terminal as a window, with its command", || {
        std::fs::read_to_string(&log)
            .ok()
            .filter(|t| t.contains("uptime"))
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_drawer_whose_zone_is_bound_to_something_else_shows_in_the_dock() {
    let bound = "version = 1\n[drawer]\nside = \"right\"\n[edges]\nleft.center = \"drawer\"\n[keys.bind]\n\"Mod+T\" = \"drawer:terminal\"\n";
    let c = Compositor::new("1520x952").config(bound).start();
    let _a = c.open("test.a", RED.0);
    let _b = c.open("test.b", BLUE.0);
    into_zone(&c, "left.center");
    c.action(Action::ToggleDock);
    let d = settled(&c, 1);
    assert_eq!(
        (app(&d), d.bound, d.dock),
        (Some("test.b"), true, None),
        "its zone opens it: the dock leaves it out"
    );
    c.action(Action::ToggleDock);

    c.configure("version = 1\n[drawer]\nside = \"right\"\n[edges]\nleft.center = \"none\"\n");
    wait_for("nothing opens it any more", || {
        drawer(&c, 1).filter(|d| !d.bound)
    });
    c.action(Action::ToggleDock);
    let icon = docked(&c, 1);
    c.tap(middle(&c, icon));
    let d = wait_for("out from the dock", || drawer(&c, 1).filter(|d| d.open));
    assert_eq!(
        app(&d),
        Some("test.b"),
        "the window is not left where nothing reaches it"
    );
}
