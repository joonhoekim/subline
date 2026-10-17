mod common;

use std::{fs, sync::atomic::Ordering};

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{Action, Request, View};

fn open(compositor: &Compositor, app: &str) -> TestWindow {
    let w = TestWindow::open(&compositor.wayland, app, 0xff808080);
    wait_for(app, || (compositor.focused_app()? == app).then_some(()));
    wait_for("first buffer", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
    w
}

fn go(compositor: &Compositor, n: usize) {
    compositor.send(Request::Workspace(n));
}

fn apps(compositor: &Compositor) -> Vec<Vec<String>> {
    compositor.state().workspaces.iter().map(|w| w.columns.iter().filter_map(|c| c.window.app_id.clone()).collect()).collect()
}

/// Where it is once the workspaces rest: an empty one turns home only then.
fn at(compositor: &Compositor) -> (usize, View) {
    compositor.wait_still();
    let state = compositor.state();
    (state.active_workspace, state.view)
}

/// A dock of one tile on a 1520x952 output: a point inside the tile clear of its letter.
const DOCK_TILE: (usize, usize) = ((1520 - 76) / 2 + 12 + 8, 952 - 80 + 8);

/// The tile of an app with no icon is its color, far from the greys around it.
fn colorful([r, g, b]: [u8; 3]) -> bool {
    r.max(g).max(b) - r.min(g).min(b) > 60
}

#[test]
fn a_login_opens_the_default_workspace_and_numbers_go_straight_there() {
    let compositor = Compositor::start_fixed("1520x952", 0);
    assert_eq!(compositor.state().workspaces.len(), 3);
    assert_eq!(at(&compositor), (1, View::Home), "the second of three, empty: home");

    let _a = open(&compositor, "test.a");
    wait_for("the ribbon", || (compositor.state().view == View::Ribbon).then_some(()));
    assert_eq!(apps(&compositor), [vec![], vec!["test.a".to_owned()], vec![]], "a new window lands on the current workspace");

    go(&compositor, 1);
    assert_eq!(at(&compositor), (0, View::Home), "an empty workspace shows home");
    go(&compositor, 3);
    assert_eq!(at(&compositor), (2, View::Home));
    go(&compositor, 2);
    assert_eq!(at(&compositor), (1, View::Ribbon));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));

    compositor.action(Action::FocusWorkspaceDown);
    compositor.action(Action::FocusWorkspaceDown);
    assert_eq!(at(&compositor), (2, View::Home), "nothing past the last");
    compositor.action(Action::Home);
    assert_eq!(at(&compositor), (2, View::Home), "an empty workspace stays home");

    // From an empty workspace's home a new window comes in on it.
    let _b = open(&compositor, "test.b");
    wait_for("the ribbon", || (compositor.state().view == View::Ribbon).then_some(()));
    assert_eq!(apps(&compositor)[2], ["test.b"]);
    assert_eq!(compositor.state().workspaces.len(), 3, "no empty one is added below");

    compositor.action(Action::MoveColumnToWorkspaceDown);
    assert_eq!(apps(&compositor)[2], ["test.b"], "moving past the last does nothing");
    drop(_b);
    wait_for("home again", || (at(&compositor) == (2, View::Home)).then_some(()));
    assert_eq!(compositor.state().workspaces.len(), 3, "an emptied workspace stays");
}

#[test]
fn the_default_workspace_action_goes_back_to_it() {
    let config = format!("{}count = 4\ndefault = 3\n", common::FIXED);
    let compositor = Compositor::start_configured("1520x952", 0, &config);
    let _a = open(&compositor, "test.a");
    go(&compositor, 1);
    assert_eq!(at(&compositor), (0, View::Home));
    compositor.action(Action::FocusDefaultWorkspace);
    assert_eq!(at(&compositor), (2, View::Ribbon), "the third, with its window");
    compositor.action(Action::FocusDefaultWorkspace);
    assert_eq!(at(&compositor), (2, View::Ribbon), "already there");
}

#[test]
fn three_finger_swipes_stop_at_the_first_and_last_workspaces() {
    // The traces were held with the bottom port up.
    let compositor = Compositor::start_fixed("1520x952", 90);
    let _a = open(&compositor, "test.a");
    compositor.wait_still();

    compositor.replay("three-finger-up.jsonl");
    assert_eq!(at(&compositor), (2, View::Home), "the empty workspace below: its home");
    compositor.wait_still();
    compositor.replay("three-finger-up.jsonl");
    assert_eq!(compositor.active_workspace(), 2, "nothing below the last: rubber band");
    compositor.wait_still();
    assert_eq!(at(&compositor), (2, View::Home));

    compositor.replay("three-finger-down.jsonl");
    assert_eq!(at(&compositor), (1, View::Ribbon), "from home, back to the ribbon above");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
    compositor.wait_still();
    compositor.replay("three-finger-down.jsonl");
    assert_eq!(at(&compositor), (0, View::Home));
    compositor.wait_still();
    compositor.replay("three-finger-down.jsonl");
    assert_eq!(at(&compositor), (0, View::Home), "nothing above the first");
    compositor.wait_still();

    compositor.replay("peek-up-hold.jsonl");
    assert_eq!(at(&compositor), (0, View::Home), "a peek from home springs back to it");
    compositor.wait_still();
    compositor.replay("three-finger-up.jsonl");
    assert_eq!(at(&compositor), (1, View::Ribbon));
}

#[test]
fn home_has_the_dock_until_the_keyboard_comes_up() {
    let config = "version = 1\n[workspaces]\nmode = \"fixed\"\n[dock]\npinned = [\"test.p\"]\n";
    let compositor = Compositor::start_configured("1520x952", 0, config);
    compositor.wait_still();
    assert!(colorful(compositor.screenshot().pixel(DOCK_TILE)), "the dock is on home");

    let _a = open(&compositor, "test.a");
    wait_for("the ribbon", || (compositor.state().view == View::Ribbon).then_some(()));
    compositor.wait_still();
    assert_eq!(compositor.screenshot().pixel(DOCK_TILE), [0x80; 3], "not over the ribbon");

    go(&compositor, 1);
    compositor.wait_still();
    assert!(colorful(compositor.screenshot().pixel(DOCK_TILE)), "an empty workspace's home has it too");

    // Home search brings the keyboard up over it.
    compositor.tap((0.5, 176.0 / 952.0));
    wait_for("the keyboard", || compositor.state().osk.then_some(()));
    compositor.wait_still();
    assert!(!colorful(compositor.screenshot().pixel(DOCK_TILE)), "the dock is behind the keyboard");
}

#[test]
fn the_dock_on_home_goes_to_a_running_apps_workspace() {
    let compositor = Compositor::start_fixed("1520x952", 0);
    let _a = open(&compositor, "test.a");
    go(&compositor, 3);
    compositor.wait_still();
    assert_eq!(at(&compositor), (2, View::Home));

    let tile = (((1520 - 76) / 2 + 12 + 26) as f64 / 1520.0, (952.0 - 54.0) / 952.0);
    compositor.tap(tile);
    assert_eq!(at(&compositor), (1, View::Ribbon));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"));
}

#[test]
fn fewer_workspaces_hand_their_windows_to_the_last_and_stacking_comes_back() {
    let compositor = Compositor::start_fixed("1520x952", 0);
    let _a = open(&compositor, "test.a");
    go(&compositor, 3);
    let _b = open(&compositor, "test.b");
    let _c = open(&compositor, "test.c");
    let config = compositor.dir().join("subline/config.toml");
    fs::create_dir_all(config.parent().unwrap()).unwrap();

    fs::write(&config, "version = 1\n[workspaces]\nmode = \"fixed\"\ncount = 1\n").unwrap();
    wait_for("one workspace", || (compositor.state().workspaces.len() == 1).then_some(()));
    assert_eq!(apps(&compositor), [["test.a", "test.b", "test.c"]], "in order, appended");
    assert_eq!(compositor.focused_app().as_deref(), Some("test.c"));

    fs::write(&config, "version = 1\n[workspaces]\nmode = \"fixed\"\ncount = 3\n").unwrap();
    wait_for("three", || (compositor.state().workspaces.len() == 3).then_some(()));
    assert_eq!(at(&compositor), (0, View::Ribbon));

    fs::write(&config, "version = 1\n[workspaces]\nmode = \"dynamic\"\n").unwrap();
    wait_for("stacking", || (compositor.state().workspaces.len() == 2).then_some(()));
    assert_eq!(apps(&compositor)[1], Vec::<String>::new(), "an empty one kept at the bottom");
    compositor.action(Action::FocusWorkspaceDown);
    compositor.action(Action::FocusWorkspaceDown);
    assert_eq!(compositor.active_workspace(), 1);
    assert_eq!(compositor.state().view, View::Ribbon, "stacking keeps the empty ribbon");
}

/// A session saved with windows on the first and third workspaces and on a fourth, the third
/// current; restored into three fixed ones with `start`.
fn restore(start: &str) -> (Compositor, Vec<TestWindow>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("subline-fixed-session-{start}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    fs::write(
        dir.join("subline/session.json"),
        r#"{"active":2,"workspaces":[
            {"active":0,"columns":[{"app_id":"test.a","width":"full"}]},
            {"active":0,"columns":[]},
            {"active":0,"columns":[{"app_id":"test.b","width":"half"}]},
            {"active":0,"columns":[{"app_id":"test.c","width":"half"}]}],
           "widths":{}}"#,
    )
    .unwrap();
    for app in ["a", "b", "c"] {
        fs::write(dir.join(format!("applications/test.{app}.desktop")), "[Desktop Entry]\nType=Application\nName=T\nExec=true\n").unwrap();
    }
    fs::write(dir.join("subline/config.toml"), format!("version = 1\n[workspaces]\nmode = \"fixed\"\nstart = \"{start}\"\n")).unwrap();
    let compositor = Compositor::start_with("1520x952", 0, &["--session"], &[("XDG_STATE_HOME", &dir), ("XDG_DATA_HOME", &dir), ("XDG_CONFIG_HOME", &dir)]);
    let windows = ["c", "a", "b"]
        .iter()
        .map(|app| {
            let w = TestWindow::open(&compositor.wayland, &format!("test.{app}"), 0xff303030);
            wait_for("drawn", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
            w
        })
        .collect();
    let expected = [vec!["test.a".to_owned()], vec![], vec!["test.b".to_owned(), "test.c".to_owned()]];
    wait_for("the arrangement", || (apps(&compositor) == expected).then_some(()));
    (compositor, windows, dir)
}

#[test]
fn a_restored_session_starts_on_the_default_workspace() {
    let (compositor, _windows, dir) = restore("default");
    wait_for("home on the second", || (at(&compositor) == (1, View::Home)).then_some(()));
    compositor.wait_still();
    assert_eq!(at(&compositor), (1, View::Home), "the windows came back elsewhere");
    let saved = || fs::read_to_string(dir.join("subline/session.json")).ok();
    wait_for("saved", || saved()?.contains("\"active\": 1").then_some(()));
    let text = saved().unwrap();
    assert_eq!(text.matches("\"columns\"").count(), 3, "empty fixed workspaces are saved too: {text}");
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_restored_session_starts_where_it_was_left() {
    let (compositor, _windows, dir) = restore("last");
    wait_for("the third", || (compositor.focused_app()? == "test.b").then_some(()));
    compositor.wait_still();
    assert_eq!(at(&compositor), (2, View::Ribbon));
    drop(compositor);
    let _ = fs::remove_dir_all(&dir);
}
