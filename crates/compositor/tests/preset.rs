//! Grid presets: a grid's arrangement saved by name and its apps brought back into their cells.

mod common;

use std::{fs, sync::atomic::Ordering};

use common::{Compositor, client::TestWindow, wait_for};
use subline_ipc::{PresetCommand, Request, Response};

/// The cell each app is in, by the grid at hand's cells.
fn cells(c: &Compositor) -> Vec<(String, usize)> {
    let mut found: Vec<(String, usize)> = c
        .state()
        .cells
        .iter()
        .enumerate()
        .flat_map(|(i, w)| {
            w.tiles
                .iter()
                .map(move |col| (col.window.app_id.clone().unwrap_or_default(), i))
        })
        .collect();
    found.sort();
    found
}

fn preset(c: &Compositor, command: PresetCommand) -> Vec<String> {
    match c.send(Request::Preset(command)) {
        Response::Presets(names) => names,
        other => panic!("{other:?}"),
    }
}

fn open(c: &Compositor, app: &str) -> TestWindow {
    let w = TestWindow::open(&c.wayland, app, 0xff303030);
    wait_for("drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    w
}

#[test]
fn a_saved_grid_comes_back_in_its_cells() {
    let dir = std::env::temp_dir().join(format!("subline-preset-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("applications")).unwrap();
    for app in ["a", "b"] {
        fs::write(
            dir.join(format!("applications/test.{app}.desktop")),
            "[Desktop Entry]\nType=Application\nName=T\nExec=true\n",
        )
        .unwrap();
    }
    let c = Compositor::new("1520x952")
        .envs(&[("XDG_DATA_HOME", &dir), ("XDG_CONFIG_HOME", &dir)])
        .start();
    let a = open(&c, "test.a");
    c.send(Request::cell(1, 0));
    let b = open(&c, "test.b");
    let before = cells(&c);
    assert_eq!(before.len(), 2);

    assert_eq!(
        preset(
            &c,
            PresetCommand::Save {
                name: Some("work".into()),
                grid: None
            }
        ),
        ["work"]
    );
    let text = fs::read_to_string(dir.join("subline/presets/work.toml")).unwrap();
    assert!(
        text.contains("app_id = \"test.a\"") && text.contains("cwd = "),
        "{text}"
    );
    let doc = subline_ipc::Arrangement::read(&text).unwrap();
    let places: Vec<subline_ipc::CellAt> = doc.grids[0].cells.iter().map(|c| c.at).collect();
    assert_eq!(
        places,
        [common::at(0, 0), common::at(1, 0)],
        "an arrangement document, its cells where they are"
    );
    assert!(
        doc.grids[0].cells[0].windows.iter().all(|w| w.id.is_none()),
        "{text}"
    );
    assert_eq!(preset(&c, PresetCommand::List), ["work"]);

    drop((a, b));
    wait_for("the windows gone", || cells(&c).is_empty().then_some(()));
    assert_eq!(
        preset(
            &c,
            PresetCommand::Load {
                name: "work".into(),
                grid: None
            }
        ),
        ["1"],
        "into the grid at hand, which is empty"
    );
    let (_a, _b) = (open(&c, "test.b"), open(&c, "test.a"));
    wait_for("back in their cells", || {
        (cells(&c) == before).then_some(())
    });

    assert_eq!(
        preset(
            &c,
            PresetCommand::Load {
                name: "work".into(),
                grid: None
            }
        ),
        ["2"],
        "the grid at hand has windows: a new grid"
    );
    assert_eq!(
        preset(
            &c,
            PresetCommand::Rename {
                from: "work".into(),
                to: "desk".into()
            }
        ),
        ["desk"]
    );
    assert_eq!(preset(&c, PresetCommand::List), ["desk"]);
    preset(
        &c,
        PresetCommand::Remove {
            name: "desk".into(),
        },
    );
    assert!(preset(&c, PresetCommand::List).is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_grids_menu_in_the_overview_saves_and_brings_back() {
    let dir = std::env::temp_dir().join(format!("subline-preset-menu-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("applications")).unwrap();
    fs::write(
        dir.join("applications/test.a.desktop"),
        "[Desktop Entry]\nType=Application\nName=T\nExec=true\n",
    )
    .unwrap();
    let c = Compositor::new("1520x952")
        .envs(&[("XDG_DATA_HOME", &dir), ("XDG_CONFIG_HOME", &dir)])
        .start();
    let _a = open(&c, "test.a");
    c.action(subline_ipc::Action::Overview);
    let hits = || c.state().overview_hits;
    let middle = |name: &str| {
        let r = wait_for(name, || hits().into_iter().find(|h| h.name == name)).rect;
        c.at_px((
            r[0] as f64 + r[2] as f64 / 2.0,
            r[1] as f64 + r[3] as f64 / 2.0,
        ))
    };
    let rows = || {
        hits()
            .into_iter()
            .filter(|h| h.name.starts_with("menu:"))
            .map(|h| h.name)
            .collect::<Vec<_>>()
    };
    c.wait_still();

    let chip = middle("grid:1");
    c.replay_events(&[(0, 0, "down", chip)]);
    c.wait_held();
    c.replay_events(&[(700_000, 0, "up", chip)]);
    wait_for("the menu", || (!rows().is_empty()).then_some(()));
    assert_eq!(rows(), ["menu:이 배치를 프리셋으로 저장"]);
    assert_eq!(
        c.state().grids.len(),
        1,
        "holding the button does not go to its grid"
    );
    c.tap(middle("menu:이 배치를 프리셋으로 저장"));
    // Written off the event loop: the save is told once it is there.
    wait_for("saved, numbered", || {
        (preset(&c, PresetCommand::List) == ["1"]).then_some(())
    });
    assert!(rows().is_empty(), "the menu closed");

    c.pointer_to(middle("grid:1"));
    c.click_secondary();
    wait_for("the menu by a right click", || {
        (rows().len() == 2).then_some(())
    });
    c.tap(middle("menu:1"));
    wait_for("a new grid for it", || {
        (c.state().grids.len() == 2).then_some(())
    });
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn going_home_from_the_overview_closes_a_grids_menu() {
    let c = Compositor::start("1520x952");
    let _a = open(&c, "test.a");
    let rows = || {
        c.state()
            .overview_hits
            .into_iter()
            .filter(|h| h.name.starts_with("menu:"))
            .count()
    };
    c.action(subline_ipc::Action::Overview);
    c.wait_still();
    let r = wait_for("grid:1", || {
        c.state()
            .overview_hits
            .into_iter()
            .find(|h| h.name == "grid:1")
    })
    .rect;
    c.pointer_to(c.at_px((
        r[0] as f64 + r[2] as f64 / 2.0,
        r[1] as f64 + r[3] as f64 / 2.0,
    )));
    c.click_secondary();
    wait_for("the menu", || (rows() > 0).then_some(()));
    c.action(subline_ipc::Action::Home);
    wait_for("home", || {
        (c.level().0 == subline_ipc::View::Home).then_some(())
    });
    c.action(subline_ipc::Action::Overview);
    wait_for("the overview again", || {
        (c.level().0 == subline_ipc::View::Overview).then_some(())
    });
    c.wait_still();
    assert_eq!(rows(), 0, "home closed the menu");
}
