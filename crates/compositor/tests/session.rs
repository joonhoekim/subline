mod common;

use std::{fs, sync::atomic::Ordering};

use common::{Compositor, SavedGrid, client::TestWindow, session_json, wait_for};
use subline_ipc::{PowerHook, Request};

/// Each cell's apps, the empty cells left out.
fn tiles(compositor: &Compositor) -> Vec<Vec<String>> {
    compositor
        .state()
        .cells
        .iter()
        .map(|w| {
            w.tiles
                .iter()
                .map(|c| c.window.app_id.clone().unwrap_or_default())
                .collect()
        })
        .filter(|w: &Vec<_>| !w.is_empty())
        .collect()
}

#[test]
fn grids_their_displays_and_what_those_showed_come_back() {
    let dir = std::env::temp_dir().join(format!("subline-session-grids-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    let grid = |number, app: Option<&'static str>, display| SavedGrid {
        number,
        display,
        size: [3, 3],
        current: common::at(0, 0),
        cells: app
            .map(|a| (common::at(0, 0), 1, vec![(a, None)]))
            .into_iter()
            .collect(),
    };
    let text = session_json(
        &[
            grid(1, Some("test.a"), "subline|headless|1"),
            grid(2, Some("test.b"), "subline|headless|0"),
            grid(4, None, "Dell|U2720Q|9"),
        ],
        &[
            ("subline|headless|0", 2),
            ("subline|headless|1", 1),
            ("Dell|U2720Q|9", 4),
        ],
    );
    fs::write(dir.join("subline/session.json"), text).unwrap();
    for app in ["a", "b"] {
        fs::write(
            dir.join(format!("applications/test.{app}.desktop")),
            "[Desktop Entry]\nType=Application\nName=T\nExec=true\n",
        )
        .unwrap();
    }
    fs::write(
        dir.join("subline/config.toml"),
        "version = 1\n[grid]\nstart = \"last\"\n",
    )
    .unwrap();
    let compositor = Compositor::new("1520x952,1280x720")
        .args(&["--session"])
        .envs(&[
            ("XDG_STATE_HOME", &dir),
            ("XDG_DATA_HOME", &dir),
            ("XDG_CONFIG_HOME", &dir),
        ])
        .start();

    let mut windows = Vec::new();
    for app in ["b", "a"] {
        let w = TestWindow::open(&compositor.wayland, &format!("test.{app}"), 0xff303030);
        wait_for("drawn", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
        windows.push(w);
    }
    let grids = |c: &Compositor| {
        c.state()
            .grids
            .iter()
            .map(|g| {
                (
                    g.number,
                    g.display.clone().unwrap_or_default(),
                    g.shown,
                    g.windows.len(),
                )
            })
            .collect::<Vec<_>>()
    };
    let expected = vec![
        (1, "headless-2".to_owned(), true, 1),
        (2, "headless".to_owned(), true, 1),
    ];
    wait_for("the grids", || {
        (grids(&compositor) == expected).then_some(())
    });
    assert_eq!(
        compositor.focused_app().as_deref(),
        Some("test.b"),
        "the panel shows grid 2 again; the Dell's empty grid is not kept"
    );

    compositor.send(subline_ipc::Request::OutputAdd {
        size: [1920, 1080],
        scale: None,
    });
    assert_eq!(
        grids(&compositor)[2],
        (3, "headless-3".to_owned(), true, 0),
        "the new monitor has a grid of its own, the lowest number free"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_apps_closing_on_a_shutdown_do_not_empty_the_saved_session() {
    let dir = std::env::temp_dir().join(format!("subline-session-shutdown-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    let compositor = Compositor::new("952x1520")
        .args(&["--session"])
        .envs(&[
            ("XDG_STATE_HOME", &dir),
            ("XDG_DATA_HOME", &dir),
            ("XDG_CONFIG_HOME", &dir),
        ])
        .start();
    let saved = |app: &str| {
        fs::read_to_string(dir.join("subline/session.json"))
            .unwrap_or_default()
            .contains(&format!("\"app_id\": \"{app}\""))
    };
    let a = TestWindow::open(&compositor.wayland, "test.a", 0xff303030);
    let b = TestWindow::open(&compositor.wayland, "test.b", 0xff303030);
    wait_for("saved", || {
        (saved("test.a") && saved("test.b")).then_some(())
    });

    compositor.send(Request::Power(PowerHook::PrepareForShutdown(true)));
    drop(a);
    wait_for("a gone", || {
        (!tiles(&compositor)
            .into_iter()
            .flatten()
            .any(|app| app == "test.a"))
        .then_some(())
    });
    compositor.send(Request::Power(PowerHook::PrepareForShutdown(true)));
    assert!(saved("test.a"), "kept as it was when the shutdown began");

    compositor.send(Request::Power(PowerHook::PrepareForShutdown(false)));
    let c = TestWindow::open(&compositor.wayland, "test.c", 0xff303030);
    wait_for("saved again once called off", || {
        (saved("test.c") && !saved("test.a")).then_some(())
    });
    drop((b, c));
    let _ = fs::remove_dir_all(&dir);
}

/// GTK asks for a window maximized before its first commit when it last saw it so (Nautilus
/// does). That asks for no configure of its own: the window comes back to its cell on the other
/// display all the same, not to the display at hand.
#[test]
fn a_window_asking_to_be_maximized_comes_back_to_its_cell_on_the_other_display() {
    let dir =
        std::env::temp_dir().join(format!("subline-session-maximized-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    let grid = |number, apps: &[&'static str], display| SavedGrid {
        number,
        display,
        size: [3, 3],
        current: common::at(0, 0),
        cells: vec![(
            common::at(0, 0),
            1,
            apps.iter().map(|a| (*a, None)).collect(),
        )],
    };
    let text = session_json(
        &[
            grid(1, &["test.code"], "subline|headless|0"),
            grid(2, &["test.web", "test.files"], "subline|headless|1"),
        ],
        &[("subline|headless|0", 1), ("subline|headless|1", 2)],
    );
    fs::write(dir.join("subline/session.json"), text).unwrap();
    for app in ["code", "web", "files"] {
        fs::write(
            dir.join(format!("applications/test.{app}.desktop")),
            "[Desktop Entry]\nType=Application\nName=T\nExec=true\n",
        )
        .unwrap();
    }
    let compositor = Compositor::new("1920x1080,1920x1080")
        .args(&["--session"])
        .envs(&[
            ("XDG_STATE_HOME", &dir),
            ("XDG_DATA_HOME", &dir),
            ("XDG_CONFIG_HOME", &dir),
        ])
        .start();

    let mut windows = Vec::new();
    for app in ["code", "files", "web"] {
        let pip = common::client::Spec {
            maximized: app == "files",
            ..Default::default()
        };
        let w = TestWindow::open_spec(&compositor.wayland, &format!("test.{app}"), 0xff303030, pip);
        wait_for("drawn", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
        windows.push(w);
    }
    let counts = |c: &Compositor| {
        c.state()
            .grids
            .iter()
            .map(|g| g.windows.len())
            .collect::<Vec<_>>()
    };
    wait_for("both back", || {
        (counts(&compositor).iter().sum::<usize>() == 3).then_some(())
    });
    assert_eq!(
        counts(&compositor),
        vec![1, 2],
        "the file manager in the other display's grid"
    );
    compositor.send(Request::grid(2));
    let cell: Vec<(String, i32)> = compositor.state().cells[4]
        .tiles
        .iter()
        .map(|c| {
            (
                c.window.app_id.clone().unwrap_or_default(),
                c.tile.map_or(-1, |t| t[0]),
            )
        })
        .collect();
    assert_eq!(
        cell,
        vec![("test.web".to_owned(), 0), ("test.files".to_owned(), 960)],
        "side by side as they were"
    );
    drop(windows);
    let _ = fs::remove_dir_all(&dir);
}

/// An editor brings back its windows itself, all under its own name at first and each under its
/// folder's a moment later, in whatever order: each goes back to the cell its folder was in.
#[test]
fn an_editors_windows_go_back_to_their_folders_cells() {
    let dir = std::env::temp_dir().join(format!("subline-session-titles-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    let folders = ["subline", "nixos-config", "evcp"];
    let titles = folders.map(|f| format!("main.rs - {f} - Code"));
    let text = session_json(
        &[SavedGrid {
            number: 1,
            display: "subline|headless|0",
            size: [3, 3],
            current: common::at(0, 0),
            cells: titles
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    (
                        common::at(i as i32 - 1, 0),
                        1,
                        vec![("test.code", Some(t.as_str()))],
                    )
                })
                .collect(),
        }],
        &[],
    );
    fs::write(dir.join("subline/session.json"), text).unwrap();
    fs::write(
        dir.join("applications/test.code.desktop"),
        "[Desktop Entry]\nType=Application\nName=T\nExec=true\n",
    )
    .unwrap();
    let compositor = Compositor::new("1920x1080")
        .args(&["--session"])
        .envs(&[
            ("XDG_STATE_HOME", &dir),
            ("XDG_DATA_HOME", &dir),
            ("XDG_CONFIG_HOME", &dir),
        ])
        .start();

    let mut windows = Vec::new();
    for _ in folders {
        let pip = common::client::Spec {
            title: Some("Code".into()),
            ..Default::default()
        };
        let w = TestWindow::open_spec(&compositor.wayland, "test.code", 0xff303030, pip);
        wait_for("drawn", || {
            (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
        });
        windows.push(w);
    }
    for (w, folder) in windows.iter().zip(["evcp", "subline", "nixos-config"]) {
        w.ask_now(common::client::Ask::Title(format!(
            "Welcome - {folder} - Code"
        )));
    }
    let cells = |c: &Compositor| {
        c.state()
            .cells
            .iter()
            .map(|w| {
                w.tiles
                    .iter()
                    .map(|c| c.window.title.clone().unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
    };
    let expected: Vec<String> = [
        "",
        "",
        "",
        "Welcome - subline - Code",
        "Welcome - nixos-config - Code",
        "Welcome - evcp - Code",
        "",
        "",
        "",
    ]
    .map(str::to_owned)
    .to_vec();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while cells(&compositor) != expected && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        cells(&compositor),
        expected,
        "each window in its folder's cell"
    );
    drop(windows);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn windows_coming_back_into_a_cell_take_their_places_without_sliding() {
    let dir = std::env::temp_dir().join(format!("subline-session-still-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::create_dir_all(dir.join("applications")).unwrap();
    let text = session_json(
        &[SavedGrid {
            number: 1,
            display: "subline|headless|0",
            size: [3, 3],
            current: common::at(0, 0),
            cells: vec![(
                common::at(0, 0),
                1,
                vec![("test.a", None), ("test.b", None)],
            )],
        }],
        &[],
    );
    fs::write(dir.join("subline/session.json"), text).unwrap();
    for app in ["a", "b"] {
        fs::write(
            dir.join(format!("applications/test.{app}.desktop")),
            "[Desktop Entry]\nType=Application\nName=T\nExec=true\n",
        )
        .unwrap();
    }
    fs::write(
        dir.join("subline/config.toml"),
        "version = 1\n[gesture]\nspring_omega = 8\n",
    )
    .unwrap();
    let compositor = Compositor::new("1520x952")
        .args(&["--session"])
        .envs(&[
            ("XDG_STATE_HOME", &dir),
            ("XDG_DATA_HOME", &dir),
            ("XDG_CONFIG_HOME", &dir),
        ])
        .start();

    // Both tiles wait from the start, so b, coming first, goes straight into the right half.
    let springing = |c: &Compositor| !c.state().displays[0].settling.is_empty();
    let mut windows = Vec::new();
    for (n, app) in ["test.b", "test.a"].into_iter().enumerate() {
        windows.push(TestWindow::open(&compositor.wayland, app, 0xff303030));
        wait_for(app, || {
            assert!(!springing(&compositor), "{app} comes and nothing slides");
            let state = compositor.state();
            let back = state.cells[4].tiles.iter().filter(|t| !t.coming).count();
            (back == n + 1 && !state.animating).then_some(())
        });
    }
    assert_eq!(tiles(&compositor), [["test.a", "test.b"]]);

    drop(windows.pop());
    wait_for(
        "once all are back, a window going makes the other slide",
        || springing(&compositor).then_some(()),
    );
    drop(windows);
    let _ = fs::remove_dir_all(&dir);
}

/// Do not disturb and the rotation lock are the person's, not the session's: a new session has
/// them as they were left.
#[test]
fn do_not_disturb_and_the_rotation_lock_are_kept() {
    let dir = std::env::temp_dir().join(format!("subline-session-kept-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("subline")).unwrap();
    fs::write(dir.join("subline/config.toml"), "version = 1\n").unwrap();
    let start = || {
        Compositor::new("952x1520")
            .args(&["--session"])
            .envs(&[
                ("XDG_STATE_HOME", &dir),
                ("XDG_DATA_HOME", &dir),
                ("XDG_CONFIG_HOME", &dir),
            ])
            .start()
    };
    let saved = || {
        fs::read_to_string(dir.join("subline/session.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    };
    {
        let c = start();
        assert!(!c.state().status.iter().any(|s| s == "quiet") && !c.state().rotation_lock);
        c.action(subline_ipc::Action::ControlCenter);
        c.wait_still();
        c.cc_tap("tile:do_not_disturb");
        c.cc_tap("tile:rotation_lock");
        wait_for("its mark in the top bar", || {
            c.state().status.iter().any(|s| s == "quiet").then_some(())
        });
        wait_for("saved", || {
            (saved()?["quiet"] == true && saved()?["rotation_lock"] == 0).then_some(())
        });
    }
    let c = start();
    let state = c.state();
    assert!(
        state.status.iter().any(|s| s == "quiet") && state.rotation_lock,
        "{:?} {}",
        state.status,
        state.rotation_lock
    );
}
