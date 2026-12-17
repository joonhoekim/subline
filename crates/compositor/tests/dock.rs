mod common;

use std::{fs, sync::atomic::Ordering, time::Duration};

use common::{Compositor, client::TestWindow, drag, wait_for};
use subline_ipc::{Action, View};

/// Dock geometry on a `w`×`h` output, as dock.rs lays it out: 52 px tiles 12 apart, 12 inside
/// the panel, 16 from the sides, a 2 px separator with 12 more after the pinned ones; 16 from
/// the bottom or above the bottom edge's band of `edge_mm`, of a display without a size (118.4 mm
/// short side, 189.5 long).
struct Dock {
    w: i32,
    h: i32,
    tiles: i32,
    pinned: i32,
    edge_mm: f64,
}

impl Dock {
    fn content(&self) -> i32 {
        let separated = self.pinned > 0 && self.pinned < self.tiles;
        self.tiles * 52 + (self.tiles - 1) * 12 + if separated { 14 } else { 0 }
    }

    fn left(&self) -> i32 {
        let width = self.content().min(self.w - 32 - 24) + 24;
        (self.w - width) / 2 + 12
    }

    fn lift(&self) -> i32 {
        let tall = if self.w >= self.h { 118.4 } else { 189.5 };
        16.max((self.edge_mm * self.h as f64 / tall).ceil() as i32)
    }

    /// Center of the n-th tile, screen-normalized.
    fn tile(&self, n: i32) -> (f64, f64) {
        self.tile_up(n, 26)
    }

    /// The n-th tile, `px` above its bottom.
    fn tile_up(&self, n: i32, px: i32) -> (f64, f64) {
        let separated = self.pinned > 0 && self.pinned < self.tiles && n >= self.pinned;
        let x = self.left() + n * 64 + if separated { 14 } else { 0 } + 26;
        self.at(x, self.h - self.lift() - 12 - px)
    }

    /// From the bottom: pin or unpin, close all, then any window rows.
    fn menu_row(&self, n: i32, from_bottom: i32) -> (f64, f64) {
        let x = (self.tile(n).0 * self.w as f64) as i32;
        self.at(x, self.h - self.lift() - 76 - 8 - 6 - 28 - 56 * from_bottom)
    }

    fn at(&self, x: i32, y: i32) -> (f64, f64) {
        (x as f64 / self.w as f64, y as f64 / self.h as f64)
    }
}

fn open(compositor: &Compositor, apps: &[&str]) -> Vec<TestWindow> {
    apps.iter()
        .map(|app| compositor.open(app, 0xff808080))
        .collect()
}

fn long_press(compositor: &Compositor, at: (f64, f64)) {
    compositor.replay_events(&[(0, 0, "down", at)]);
    compositor.wait_held();
    compositor.replay_events(&[(700_000, 0, "up", at)]);
}

fn config(compositor: &Compositor) -> String {
    fs::read_to_string(compositor.dir().join("subline/config.toml")).unwrap_or_default()
}

#[test]
fn the_menu_pins_unpins_and_closes() {
    let compositor = Compositor::start("1520x952");
    let windows = open(&compositor, &["test.a", "test.b", "test.c"]);
    let mut dock = Dock {
        w: 1520,
        h: 952,
        tiles: 3,
        pinned: 0,
        edge_mm: 3.5,
    };
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    long_press(&compositor, dock.tile(2));
    compositor.tap((0.5, 0.3));
    assert!(
        compositor.state().dock,
        "a tap outside the menu only closes it"
    );
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));

    long_press(&compositor, dock.tile(2));
    compositor.tap(dock.menu_row(2, 0));
    assert!(
        config(&compositor).contains("[dock]\npinned = [\"test.c\"]\n"),
        "{}",
        config(&compositor)
    );
    assert!(compositor.state().dock, "choosing keeps the dock");
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.c"),
        "and does not tap the app under it"
    );

    // Past the settings file's next read, c is still first: c | a b.
    std::thread::sleep(Duration::from_millis(1500));
    dock.pinned = 1;
    compositor.tap(dock.tile(1));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.tap(dock.tile(0));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));
    compositor.wait_still();

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    long_press(&compositor, dock.tile(2));
    compositor.tap(dock.menu_row(2, 1));
    wait_for("b to close", || {
        windows[1].closed.load(Ordering::Relaxed).then_some(())
    });
    assert!(
        !windows[0].closed.load(Ordering::Relaxed) && !windows[2].closed.load(Ordering::Relaxed)
    );

    long_press(&compositor, dock.tile(0));
    compositor.tap(dock.menu_row(0, 0));
    assert!(
        !config(&compositor).contains("pinned"),
        "{}",
        config(&compositor)
    );
}

#[test]
fn the_right_click_menu_focuses_the_chosen_window_of_an_app() {
    let compositor = Compositor::start("1520x952");
    let open_named = |title: &str| {
        let window = compositor.open("test.a", 0xff808080);
        window.ask(common::client::Ask::Title(title.into()));
        let id = wait_for(title, || {
            let state = compositor.state();
            let id = state.focused_window?;
            state
                .cells
                .iter()
                .flat_map(|cell| &cell.tiles)
                .any(|tile| tile.window.id == id && tile.window.title.as_deref() == Some(title))
                .then_some(id)
        });
        (window, id)
    };
    let (_first, first) = open_named("First");
    let (_second, second) = open_named("Second");
    assert_ne!(first, second);
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 1,
        pinned: 0,
        edge_mm: 3.5,
    };
    compositor.wait_still();
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.pointer_to(dock.tile(0));
    compositor.click_secondary();
    compositor.wait_still();
    compositor.pointer_to(dock.menu_row(0, 3));
    compositor.click();
    wait_for("the first window to regain focus", || {
        (compositor.state().focused_window == Some(first)).then_some(())
    });
}

#[test]
fn a_long_press_lists_windows_across_pages_on_a_short_display() {
    let compositor = Compositor::start("952x448");
    let _first = compositor.open_still("test.a", 0xff808080);
    let _second = compositor.open_still("test.a", 0xff008080);
    let second = compositor.state().focused_window.unwrap();
    let _third = compositor.open_still("test.a", 0xff800080);
    assert_ne!(compositor.state().focused_window, Some(second));
    let dock = Dock {
        w: 952,
        h: 448,
        tiles: 1,
        pinned: 0,
        edge_mm: 3.5,
    };
    compositor.wait_still();
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    long_press(&compositor, dock.tile(0));
    compositor.wait_still();
    compositor.tap(dock.menu_row(0, 2));
    compositor.wait_still();
    compositor.tap(dock.menu_row(0, 3));
    wait_for("the second window on the next page", || {
        (compositor.state().focused_window == Some(second)).then_some(())
    });
}

#[test]
fn the_dock_stands_above_the_bottom_edge() {
    let compositor = Compositor::start("1520x952");
    compositor.configure("[gesture]\nedge_mm = 8.0\n");
    let _windows = open(&compositor, &["test.a", "test.b"]);
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 2,
        pinned: 0,
        edge_mm: 8.0,
    };
    assert_eq!(dock.lift(), 65);
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.tap(dock.tile_up(0, 3));
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "low on the icon is the icon's"
    );
    compositor.wait_still();

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.tap(dock.tile(1));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.b"));
}

#[test]
fn a_pinned_app_that_is_not_running_launches() {
    let data = std::env::temp_dir().join(format!("subline-dock-{}", std::process::id()));
    let _ = fs::remove_dir_all(&data);
    fs::create_dir_all(data.join("applications")).unwrap();
    let marker = data.join("launched");
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Launcher\nExec=touch {}\n",
        marker.display()
    );
    fs::write(data.join("applications/test.launcher.desktop"), entry).unwrap();
    let compositor = Compositor::new("1520x952")
        .envs(&[("XDG_DATA_HOME", &data)])
        .start();
    compositor.configure("[dock]\npinned = [\"test.launcher\"]\n");
    let _windows = open(&compositor, &["test.a"]);

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 2,
        pinned: 1,
        edge_mm: 3.5,
    };
    compositor.tap(dock.tile(0));
    wait_for("the launch", || marker.exists().then_some(()));
    let state = compositor.state();
    assert_eq!((state.view, state.dock), (View::Cell, false));
    let tiles: Vec<_> = state
        .current_cell()
        .tiles
        .iter()
        .map(|c| (c.window.app_id.as_deref(), c.coming))
        .collect();
    assert_eq!(
        tiles,
        [(Some("test.a"), false), (Some("test.launcher"), true)],
        "a tile for its window beside the one there"
    );
    let _ = fs::remove_dir_all(&data);
}

#[test]
fn an_overflowing_dock_scrolls_and_still_swipes_away() {
    let compositor = Compositor::start("400x700");
    let apps: Vec<String> = (0..8).map(|i| format!("test.{i}")).collect();
    let _windows = open(
        &compositor,
        &apps.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let dock = Dock {
        w: 400,
        h: 700,
        tiles: 8,
        pinned: 0,
        edge_mm: 3.5,
    };
    let right = dock.at(360, 646);

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.tap(right);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.5"),
        "the sixth tile is under x 360 at first"
    );
    compositor.wait_still();

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.replay_finger(&drag(dock.at(300, 646), dock.at(60, 646), 300));
    let state = compositor.state();
    assert_eq!(
        (state.view, state.dock),
        (View::Cell, true),
        "a sideways drag scrolls the dock"
    );
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.5"),
        "and taps nothing"
    );
    compositor.wait_still();
    compositor.tap(right);
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.7"),
        "scrolled to its end"
    );
    compositor.wait_still();

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.replay_finger(&drag(dock.tile(2), (dock.tile(2).0, 0.99), 100));
    assert!(!compositor.state().dock, "a swipe down puts it away");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.7"));
}

/// Holds `from` past the long press, then moves through each of `to` in turn and lets go.
fn hold_and_drag(compositor: &Compositor, from: (f64, f64), to: &[(f64, f64)]) {
    compositor.replay_events(&[(0, 0, "down", from)]);
    compositor.wait_held();
    let mut path = vec![from];
    for &next in to {
        let last = *path.last().unwrap();
        path.extend(
            drag(last, next, 160)
                .into_iter()
                .skip(1)
                .map(|(_, x, y)| (x, y)),
        );
    }
    let mut events: Vec<_> = path
        .iter()
        .skip(1)
        .zip(0..)
        .map(|(&p, i)| (700_000 + i * 16_000, 0, "motion", p))
        .collect();
    let end = events.last().map_or(700_000, |e| e.0) + 8000;
    events.push((end, 0, "up", *path.last().unwrap()));
    compositor.replay_events(&events);
}

fn with_pinned(apps: &[&str], running: &[&str]) -> (Compositor, Vec<TestWindow>) {
    let compositor = Compositor::start("1520x952");
    let windows = open(&compositor, running);
    let list: Vec<String> = apps.iter().map(|a| format!("\"{a}\"")).collect();
    compositor.configure(&format!("[dock]\npinned = [{}]\n", list.join(", ")));
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    (compositor, windows)
}

fn above(at: (f64, f64), px: f64) -> (f64, f64) {
    (at.0, at.1 - px / 952.0)
}

#[test]
fn dragging_a_pinned_app_reorders_the_pinned_ones() {
    let (compositor, _windows) = with_pinned(
        &["test.a", "test.b", "test.c"],
        &["test.a", "test.b", "test.c"],
    );
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 3,
        pinned: 3,
        edge_mm: 3.5,
    };
    hold_and_drag(&compositor, dock.tile(0), &[dock.tile(2)]);
    assert!(
        config(&compositor).contains("pinned = [\"test.b\", \"test.c\", \"test.a\"]"),
        "{}",
        config(&compositor)
    );
    assert!(compositor.state().dock, "the dock stays");
    compositor.wait_still();

    compositor.tap(dock.tile(2));
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "a is last now, and the drag left no menu open"
    );
}

#[test]
fn the_pinned_apps_follow_the_file_while_running() {
    let (compositor, _windows) =
        with_pinned(&["test.a", "test.b"], &["test.a", "test.b", "test.c"]);
    let path = compositor.dir().join("subline/config.toml");
    let text = fs::read_to_string(&path).unwrap();
    let list = [
        "test.c".to_owned(),
        "test.a".to_owned(),
        "test.b".to_owned(),
    ];
    compositor.configure(&subline_config::edit_dock_pinned(&text, &list).unwrap());
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 3,
        pinned: 3,
        edge_mm: 3.5,
    };
    compositor.tap(dock.tile(0));
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.c"),
        "c is pinned first now"
    );
}

#[test]
fn dropping_a_running_app_among_the_pinned_pins_it_there() {
    let (compositor, _windows) = with_pinned(&["test.a"], &["test.a", "test.b", "test.c"]);
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 3,
        pinned: 1,
        edge_mm: 3.5,
    };
    hold_and_drag(&compositor, dock.tile(2), &[dock.tile(0)]);
    assert!(
        config(&compositor).contains("pinned = [\"test.c\", \"test.a\"]"),
        "{}",
        config(&compositor)
    );
}

#[test]
fn dragging_a_pinned_app_off_the_dock_or_past_the_separator_unpins_it() {
    let (compositor, _windows) =
        with_pinned(&["test.a", "test.b"], &["test.a", "test.b", "test.c"]);
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 3,
        pinned: 2,
        edge_mm: 3.5,
    };
    hold_and_drag(&compositor, dock.tile(1), &[above(dock.tile(1), 150.0)]);
    assert!(
        config(&compositor).contains("pinned = [\"test.a\"]\n"),
        "{}",
        config(&compositor)
    );
    compositor.wait_still();

    let dock = Dock { pinned: 1, ..dock };
    hold_and_drag(&compositor, dock.tile(0), &[dock.tile(2)]);
    assert!(
        !config(&compositor).contains("pinned"),
        "{}",
        config(&compositor)
    );
}

#[test]
fn dragging_back_onto_the_dock_cancels_the_unpin() {
    let (compositor, _windows) = with_pinned(&["test.a", "test.b"], &["test.c"]);
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 3,
        pinned: 2,
        edge_mm: 3.5,
    };
    let before = config(&compositor);
    hold_and_drag(
        &compositor,
        dock.tile(1),
        &[above(dock.tile(1), 150.0), dock.tile(1)],
    );
    compositor.wait_still();
    assert_eq!(config(&compositor), before);

    // A long press that barely moves still leaves the menu up.
    hold_and_drag(
        &compositor,
        dock.tile(1),
        &[(dock.tile(1).0 + 1.0 / 1520.0, dock.tile(1).1)],
    );
    compositor.tap(dock.menu_row(1, 0));
    assert!(
        config(&compositor).contains("pinned = [\"test.a\"]\n"),
        "{}",
        config(&compositor)
    );
}

/// One finger up from the bottom edge of a 952 px tall display (118.4 mm) to `mm` above it, held.
fn bottom_pull(mm: f64) -> common::Events {
    let at = |mm: f64| (0.5, 1.0 - mm / 118.4);
    let mut events: common::Events = vec![(0, 0, "down", at(0.3))];
    events.extend((1..=20u64).map(|i| {
        (
            i * 16_000,
            0,
            "motion",
            at(0.3 + (mm - 0.3) * i as f64 / 20.0),
        )
    }));
    events.extend((21..=30u64).map(|i| (i * 16_000, 0, "motion", at(mm))));
    events
}

#[test]
fn the_dock_follows_the_bottom_edge_and_springs_out_or_back() {
    let compositor = Compositor::start("1520x952");
    let _windows = open(&compositor, &["test.a"]);
    let up = || compositor.state().dock_up;

    let pull = bottom_pull(12.5);
    compositor.replay_events(&pull);
    let state = compositor.state();
    assert!(
        !state.dock && (450..=550).contains(&state.dock_up),
        "half way to its threshold, half up: {}",
        state.dock_up
    );
    compositor.replay_events(&common::lift(&pull));
    compositor.wait_still();
    assert_eq!(
        (compositor.state().dock, up()),
        (true, 1000),
        "let go before the threshold, it comes the rest of the way"
    );

    compositor.action(Action::ToggleDock);
    assert!(!compositor.state().dock);
    compositor.wait_still();
    assert_eq!(up(), 0, "put away, it springs down");

    let mut pull = bottom_pull(12.5);
    let t = pull.last().unwrap().0;
    pull.extend((1..=3u64).map(|i| {
        (
            t + i * 8_000,
            0,
            "motion",
            (0.5, 1.0 - (12.5 - 4.0 * i as f64) / 118.4),
        )
    }));
    compositor.replay_events(&pull);
    assert!(up() < 500, "it follows the finger back down");
    compositor.replay_events(&common::lift(&pull));
    compositor.wait_still();
    assert_eq!(
        (compositor.state().dock, up()),
        (false, 0),
        "flicked back down, it goes away"
    );

    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    assert_eq!(up(), 1000, "called up, it springs out");
}

#[test]
fn the_menu_comes_and_goes_leaving_nothing() {
    let compositor = Compositor::start("1520x952");
    let _windows = open(&compositor, &["test.a", "test.b"]);
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 2,
        pinned: 0,
        edge_mm: 3.5,
    };
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    let before = compositor.screenshot();
    long_press(&compositor, dock.tile(1));
    compositor.wait_still();
    assert!(!compositor.screenshot().same(&before), "the menu shows");
    compositor.tap((0.5, 0.3));
    compositor.wait_still();
    assert!(compositor.state().dock);
    assert!(
        compositor.screenshot().same(&before),
        "faded out all the way, nothing of it is left"
    );
}

#[test]
fn a_swipe_that_begins_on_the_dock_leaves_it_working() {
    let compositor = Compositor::start("1520x952");
    let _windows = open(&compositor, &["test.a", "test.b", "test.c"]);
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 3,
        pinned: 0,
        edge_mm: 3.5,
    };
    compositor.action(Action::ToggleDock);
    compositor.wait_still();

    // The first of three fingers lands on the dock's first tile.
    let from = (dock.tile(0).0 + 0.15, dock.tile(0).1);
    common::swipe(
        &compositor,
        common::three_fingers(0, from, (from.0 - 0.3, from.1), 160),
    );
    compositor.wait_still();
    // A swipe to another column puts the dock away; it is called back.
    if !compositor.state().dock {
        compositor.action(Action::ToggleDock);
        compositor.wait_still();
    }
    compositor.tap(dock.tile(0));
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.a"),
        "the dock takes the next tap"
    );
}

/// A dock brought up over the cell view is the shell's for the mouse as for a finger: a click on it
/// goes where a tap does, the wheel and the right button never reach the window under it; a click
/// away from it puts it away and reaches the app.
#[test]
fn the_mouse_on_a_dock_over_the_cell_view_never_reaches_the_window_under_it() {
    let compositor = Compositor::start("1520x952");
    let windows = open(&compositor, &["test.a", "test.b"]);
    let dock = Dock {
        w: 1520,
        h: 952,
        tiles: 2,
        pinned: 0,
        edge_mm: 3.5,
    };
    compositor.wait_still();
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    assert!(compositor.state().dock);
    let reached = || {
        windows.iter().fold((0, 0), |(b, s), w| {
            (
                b + w.pointer.buttons.load(Ordering::Relaxed),
                s + w.pointer.scrolls.load(Ordering::Relaxed),
            )
        })
    };
    compositor.pointer_to(dock.tile(0));
    compositor.send(subline_ipc::Request::PointerAxis { dx: 0.0, dy: 30.0 });
    compositor.click_secondary();
    compositor.wait_still();
    assert_eq!(reached(), (0, 0), "neither the wheel nor the right button");
    // The right button opened the icon's menu; a click away from it closes it, as a tap does.
    compositor.click();
    compositor.wait_still();
    assert!(compositor.state().dock, "the dock stays for its menu");
    compositor.click();
    wait_for("a, as a tap on its icon", || {
        (compositor.focused_app()? == "test.a").then_some(())
    });
    assert_eq!(reached(), (0, 0), "nor the click");

    compositor.wait_still();
    compositor.action(Action::ToggleDock);
    compositor.wait_still();
    compositor.pointer_to((0.25, 0.4));
    compositor.click();
    wait_for("the dock put away", || {
        (!compositor.state().dock).then_some(())
    });
    wait_for("the click on an app", || (reached().0 == 1).then_some(()));
}

/// Pulled up from the bottom edge, home as a panel comes over the windows where they are; the
/// whole screen's home shrinks them as before.
#[test]
fn a_bottom_pull_to_a_panel_home_leaves_the_windows_at_their_size() {
    let compositor = Compositor::new("1520x952")
        .config("version = 1\n[home]\nstyle = \"window\"\n")
        .start();
    let _windows = open(&compositor, &["test.a"]);
    compositor.wait_still();
    let zoom = || compositor.state().displays[0].zoom;
    let pull = bottom_pull(60.0);
    compositor.replay_events(&pull);
    assert_eq!(zoom(), 1000, "held past home's threshold");
    compositor.replay_events(&common::lift(&pull));
    compositor.wait_still();
    assert_eq!((compositor.state().view, zoom()), (View::Home, 1000));

    compositor.action(Action::Home);
    compositor.configure("version = 1\n");
    compositor.wait_still();
    assert_eq!(compositor.state().view, View::Cell);
    compositor.replay_events(&pull);
    assert!(
        zoom() < 1000,
        "the whole screen's home shrinks them: {}",
        zoom()
    );
    compositor.replay_events(&common::lift(&pull));
}
