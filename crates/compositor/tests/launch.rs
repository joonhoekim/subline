//! An app opened by its icon has a tile at once, where its window will be: the other tiles stay
//! at hand, the tile moves and closes as one with a window, and the window that comes takes it.

mod common;

use common::{Compositor, wait_for};
use subline_ipc::{Action, Request, Response, TileState, View};

fn icon(c: &Compositor, id: &str) -> (f64, f64) {
    let r = wait_for(id, || match c.send(Request::HomeApps) {
        Response::HomeApps(apps) => apps.into_iter().find(|a| a.id == id).map(|a| a.rect),
        _ => None,
    });
    c.at_px((
        r[0] as f64 + r[2] as f64 / 2.0,
        r[1] as f64 + r[3] as f64 / 2.0,
    ))
}

fn tiles(c: &Compositor) -> Vec<TileState> {
    let state = c.state();
    state.cells[state.current_cell].tiles.clone()
}

fn apps(c: &Compositor) -> Vec<(Option<String>, bool)> {
    tiles(c)
        .into_iter()
        .map(|col| (col.window.app_id, col.coming))
        .collect()
}

#[test]
fn an_app_opened_from_home_has_its_tile_at_once_and_its_window_comes_into_it() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", 0xff336699);
    c.wait_still();
    c.action(Action::Home);
    wait_for("home", || (c.state().view == View::Home).then_some(()));

    c.tap(icon(&c, "app-00"));
    wait_for("the tile, on the cell view", || {
        (c.state().view == View::Cell
            && apps(&c)
                == [
                    (Some("test.a".into()), false),
                    (Some("app-00".into()), true),
                ])
        .then_some(())
    });
    let tile = tiles(&c)[1].clone();
    assert_eq!(tile.window.title.as_deref(), Some("App 00"));
    let state = c.state();
    assert_eq!(
        (
            state.cells[state.current_cell].active_tile,
            state.focused_window
        ),
        (1, None),
        "the tile has the focus, and no window the keyboard"
    );
    c.wait_still();
    let shot = c.screenshot();
    let [x, _, w, _] = tile.tile.unwrap();
    let (card, beside) = (
        shot.pixel(((x + w / 4) as usize, 476)),
        shot.pixel(((x - w / 2) as usize, 476)),
    );
    assert_eq!(beside, [0x33, 0x66, 0x99], "the window beside it shows");
    assert_ne!(card, beside, "the tile shows its card");

    // The window beside it is at hand while the app loads, and the tile moves as a window does.
    c.action(Action::FocusLeft);
    wait_for("the window beside it", || {
        (c.focused_app().as_deref() == Some("test.a")).then_some(())
    });
    c.action(Action::FocusRight);
    c.action(Action::MoveTileLeft);
    wait_for("the tile moved", || {
        (apps(&c)
            == [
                (Some("app-00".into()), true),
                (Some("test.a".into()), false),
            ])
        .then_some(())
    });

    let _b = c.open("test.b", 0xff993366);
    wait_for("the window in the tile", || {
        (apps(&c)
            == [
                (Some("test.b".into()), false),
                (Some("test.a".into()), false),
            ])
        .then_some(())
    });
    assert_eq!(
        tiles(&c)[0].window.id,
        tile.window.id,
        "the window is known by the tile's id"
    );
    assert_eq!(c.focused_app().as_deref(), Some("test.b"));

    // Once the window has drawn, its card fades off it.
    c.wait_still();
    let [x, y, w, h] = tiles(&c)[0].tile.unwrap();
    assert_eq!(
        c.screenshot()
            .pixel(((x + w / 4) as usize, (y + h / 2) as usize)),
        [0x99, 0x33, 0x66],
        "the window shows where its card was"
    );
}

#[test]
fn a_tile_closed_before_its_window_came_goes_and_a_window_after_is_a_window_of_its_own() {
    let c = Compositor::start("1520x952");
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    c.tap(icon(&c, "app-00"));
    wait_for("the tile", || {
        (c.state().view == View::Cell && apps(&c) == [(Some("app-00".into()), true)]).then_some(())
    });

    c.action(Action::CloseWindow);
    wait_for("home again", || {
        (c.state().view == View::Home && apps(&c).is_empty()).then_some(())
    });

    let _b = c.open("test.b", 0xff993366);
    wait_for("a window of its own, on the cell view once it drew", || {
        (apps(&c) == [(Some("test.b".into()), false)] && c.state().view == View::Cell).then_some(())
    });
}

#[test]
fn an_app_of_one_window_opened_again_while_it_loads_goes_to_its_tile() {
    let c = Compositor::start("1520x952");
    let apps_dir = c.data_home().join("applications");
    std::fs::create_dir_all(&apps_dir).unwrap();
    std::fs::write(
        apps_dir.join("test.one.desktop"),
        "[Desktop Entry]\nType=Application\nName=AAA One\nExec=true\nSingleMainWindow=true\n",
    )
    .unwrap();
    let _a = c.open("test.a", 0xff336699);
    c.wait_still();
    c.action(Action::Home);
    wait_for("home", || (c.state().view == View::Home).then_some(()));
    c.tap(icon(&c, "test.one"));
    wait_for("the tile", || {
        (c.state().view == View::Cell
            && apps(&c)
                == [
                    (Some("test.a".into()), false),
                    (Some("test.one".into()), true),
                ])
        .then_some(())
    });
    c.action(Action::FocusLeft);
    c.action(Action::Home);
    wait_for("home", || (c.state().view == View::Home).then_some(()));

    c.tap(icon(&c, "test.one"));
    wait_for("its tile again", || {
        (c.state().view == View::Cell).then_some(())
    });
    assert_eq!(
        apps(&c),
        [
            (Some("test.a".into()), false),
            (Some("test.one".into()), true)
        ],
        "no second tile"
    );
    let state = c.state();
    assert_eq!(
        state.cells[state.current_cell].active_tile, 1,
        "the tile has the focus"
    );

    // Closed by its id as a window is.
    c.send(Request::CloseWindow(tiles(&c)[1].window.id));
    wait_for("the tile gone", || {
        (apps(&c) == [(Some("test.a".into()), false)]).then_some(())
    });
}

#[test]
fn the_terminal_opened_by_its_shortcut_has_a_tile_at_once_as_the_app_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", 0xff336699);
    c.wait_still();
    for (program, name) in [("app-01", "App 01"), ("my-term", "my-term")] {
        let term = c.dir().join(program);
        std::fs::write(&term, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&term, std::fs::Permissions::from_mode(0o755)).unwrap();
        c.configure(&format!("[launch]\nterminal = \"{}\"\n", term.display()));
        c.action(Action::Home);
        wait_for("home", || (c.state().view == View::Home).then_some(()));

        c.action(Action::Terminal);
        let tile = wait_for("the terminal's tile, on the cell view", || {
            let tile = tiles(&c).into_iter().find(|t| t.coming)?;
            (c.state().view == View::Cell).then_some(tile)
        });
        assert_eq!(
            (tile.window.app_id.as_deref(), tile.window.title.as_deref()),
            (Some(program), Some(name))
        );
        let w = c.open(&format!("test.{program}"), 0xff993366);
        wait_for("the window in the tile", || {
            tiles(&c).iter().all(|t| !t.coming).then_some(())
        });
        assert!(
            tiles(&c).iter().any(|t| t.window.id == tile.window.id),
            "the window is known by the tile's id"
        );
        drop(w);
        wait_for("the window closed", || (tiles(&c).len() == 1).then_some(()));
    }
}
