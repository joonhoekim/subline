mod common;

use std::{fs, sync::atomic::Ordering};

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::ColumnWidth;

fn columns(compositor: &Compositor) -> Vec<Vec<(String, ColumnWidth)>> {
    compositor
        .state()
        .workspaces
        .iter()
        .map(|w| w.columns.iter().map(|c| (c.window.app_id.clone().unwrap_or_default(), c.width)).collect())
        .filter(|w: &Vec<_>| !w.is_empty())
        .collect()
}

#[test]
fn the_last_sessions_windows_come_back_to_their_places() {
    let dir = std::env::temp_dir().join(format!("subline-session-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    fs::write(
        dir.join("subline/session.json"),
        r#"{"active":0,"workspaces":[
            {"active":1,"columns":[{"app_id":"test.b","width":"half"},{"app_id":"test.a","width":"third"}]},
            {"active":0,"columns":[{"app_id":"test.c","width":"full"}]}],
           "widths":{"test.d":"two-thirds"}}"#,
    )
    .unwrap();
    for app in ["a", "b", "c"] {
        fs::write(dir.join(format!("applications/test.{app}.desktop")), "[Desktop Entry]\nType=Application\nName=T\nExec=true\n").unwrap();
    }
    fs::write(dir.join("subline/config.toml"), common::DYNAMIC).unwrap();
    let compositor = Compositor::start_with("952x1520", 0, &["--session"], &[("XDG_STATE_HOME", &dir), ("XDG_DATA_HOME", &dir), ("XDG_CONFIG_HOME", &dir)]);

    // The windows come back in any order and still land in theirs.
    let mut windows = Vec::new();
    for app in ["c", "a", "b"] {
        let w = TestWindow::open(&compositor.wayland, &format!("test.{app}"), 0xff303030);
        wait_for("drawn", || (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(()));
        windows.push(w);
    }
    let expected = vec![
        vec![("test.b".to_owned(), ColumnWidth::Half), ("test.a".to_owned(), ColumnWidth::Third)],
        vec![("test.c".to_owned(), ColumnWidth::Full)],
    ];
    wait_for("the arrangement", || (columns(&compositor) == expected).then_some(()));
    assert_eq!(compositor.focused_app().as_deref(), Some("test.a"), "the column focused then");

    // An app not in it opens at the width it last had.
    let d = TestWindow::open(&compositor.wayland, "test.d", 0xff303030);
    wait_for("d", || (compositor.focused_app()? == "test.d").then_some(()));
    let width = columns(&compositor).into_iter().flatten().find(|(a, _)| a == "test.d").map(|(_, w)| w);
    assert_eq!(width, Some(ColumnWidth::TwoThirds));

    wait_for("saved", || fs::read_to_string(dir.join("subline/session.json")).ok()?.contains("\"app_id\": \"test.d\"").then_some(()));
    drop(d);
    let _ = fs::remove_dir_all(&dir);
}
