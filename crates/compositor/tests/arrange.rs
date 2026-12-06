//! The arrangement document: `layout` tells the grids, `arrange` lays them out as a document
//! says, all at once or not at all, leaving every display's view and the keyboard where they are.

mod common;

use std::{fs, sync::atomic::Ordering};

use common::{Compositor, at, client::TestWindow, wait_for};
use subline_ipc::{
    ArrangedCell, ArrangedGrid, ArrangedWindow, Arrangement, CellAt, Request, Response,
};

fn layout(c: &Compositor) -> Arrangement {
    match c.send(Request::Layout { grid: None }) {
        Response::Layout(doc) => doc,
        other => panic!("{other:?}"),
    }
}

fn arrange(c: &Compositor, doc: Arrangement) -> Result<Arrangement, String> {
    match c.reply(Request::Arrange(doc))? {
        Response::Layout(doc) => Ok(doc),
        other => panic!("{other:?}"),
    }
}

fn by_id(id: u64) -> ArrangedWindow {
    ArrangedWindow {
        id: Some(id),
        ..ArrangedWindow::default()
    }
}

fn cell(at: CellAt, windows: Vec<ArrangedWindow>) -> ArrangedCell {
    ArrangedCell {
        at,
        windows,
        ..ArrangedCell::default()
    }
}

fn grid(number: usize, cells: Vec<ArrangedCell>) -> ArrangedGrid {
    ArrangedGrid {
        number,
        cells,
        ..ArrangedGrid::default()
    }
}

/// Each grid's cells with their windows' ids, as `layout` tells them.
fn places(doc: &Arrangement) -> Vec<(usize, CellAt, Vec<u64>)> {
    doc.grids
        .iter()
        .flat_map(|g| {
            g.cells.iter().filter(|c| !c.windows.is_empty()).map(|c| {
                (
                    g.number,
                    c.at,
                    c.windows.iter().filter_map(|w| w.id).collect(),
                )
            })
        })
        .collect()
}

/// Two windows: a in the middle cell, b right of it, the view back on the middle with a.
fn two(c: &Compositor) -> (Vec<TestWindow>, u64, u64) {
    let a = c.open("test.a", 0xff303030);
    c.send(Request::cell(1, 0));
    let b = c.open("test.b", 0xff606060);
    c.send(Request::cell(0, 0));
    c.wait_still();
    (vec![a, b], c.window_id("test.a"), c.window_id("test.b"))
}

#[test]
fn layout_tells_each_grid_and_where_its_cells_are() {
    let c = Compositor::start("1520x952");
    let (_w, a, b) = two(&c);
    let doc = layout(&c);
    assert!(doc.revision.is_some());
    assert_eq!(
        places(&doc),
        [(1, at(0, 0), vec![a]), (1, at(1, 0), vec![b])]
    );
    let g = &doc.grids[0];
    assert_eq!((g.size, g.current), (Some([3, 3]), Some(at(0, 0))));
    let window = &g.cells[0].windows[0];
    assert_eq!(window.app_id.as_deref(), Some("test.a"));
    assert!(window.pid.is_some());
    assert!(
        c.reply(Request::Layout { grid: Some(2) }).is_err(),
        "no grid 2"
    );
}

#[test]
fn arrange_moves_windows_and_leaves_the_view_and_the_keyboard() {
    let c = Compositor::start("1520x952");
    let (_w, a, b) = two(&c);
    let revision = layout(&c).revision;
    let done = arrange(
        &c,
        Arrangement {
            revision,
            grids: vec![
                grid(1, vec![cell(at(0, 0), vec![by_id(a)])]),
                grid(2, vec![cell(at(-1, 1), vec![by_id(b)])]),
            ],
        },
    )
    .unwrap();
    assert_eq!(
        places(&done),
        [(1, at(0, 0), vec![a]), (2, at(-1, 1), vec![b])]
    );
    assert_eq!(places(&layout(&c)), places(&done));
    let state = c.state();
    assert_eq!((state.grid, state.cell), (1, at(0, 0)), "the view stays");
    assert_eq!(
        c.focused_app().as_deref(),
        Some("test.a"),
        "and the keyboard"
    );
    assert!(
        !state.grids.iter().find(|g| g.number == 2).unwrap().shown,
        "grid 2 is made, not shown"
    );

    // Two windows in one cell, split as the document says.
    let shape: subline_ipc::Arrangement = Arrangement::read(&format!(
        r#"
        [[grids]]
        number = 1
        [[grids.cells]]
        at = [0, 0]
        tiles = {{ split = {{ ratio = 0.25, first = "leaf", second = "leaf" }} }}
        [[grids.cells.windows]]
        id = {b}
        [[grids.cells.windows]]
        id = {a}

        [[grids]]
        number = 2
        "#
    ))
    .unwrap();
    arrange(&c, shape).unwrap();
    c.wait_still();
    let tiles: Vec<(u64, i32)> = c.state().cells[4]
        .tiles
        .iter()
        .map(|t| (t.window.id, t.tile.unwrap()[2]))
        .collect();
    assert_eq!(tiles[0].0, b);
    assert_eq!(tiles[1].0, a);
    assert!(
        tiles[0].1 * 2 < tiles[1].1,
        "a quarter and the rest: {tiles:?}"
    );
    assert_eq!(c.focused_app().as_deref(), Some("test.a"));

    // A grid of another size stays on the cell it was on, where that cell is now: the middle.
    let mut bigger = layout(&c);
    bigger.grids.retain(|g| g.number == 1);
    bigger.grids[0].size = Some([5, 5]);
    bigger.grids[0].cells[0].at = at(0, 0);
    arrange(&c, bigger).unwrap();
    c.wait_still();
    let state = c.state();
    assert_eq!((state.cells.len(), state.cell), (25, at(0, 0)));
    assert_eq!(c.focused_app().as_deref(), Some("test.a"));
}

#[test]
fn a_document_that_does_not_fit_changes_nothing() {
    let c = Compositor::start("1520x952");
    let (_w, a, b) = two(&c);
    let before = layout(&c);
    let refused = |doc: Arrangement, why: &str| {
        let err = arrange(&c, doc).unwrap_err();
        assert!(err.contains(why), "{err}");
        assert_eq!(layout(&c), before);
    };
    refused(
        Arrangement {
            revision: None,
            grids: vec![grid(1, vec![cell(at(0, 0), vec![by_id(a)])])],
        },
        &format!("window {b} is in grid 1"),
    );
    refused(
        Arrangement {
            revision: None,
            grids: vec![grid(1, vec![cell(at(2, 0), vec![by_id(a), by_id(b)])])],
        },
        "the grid is 3 by 3",
    );
    refused(
        Arrangement {
            revision: None,
            grids: vec![grid(
                1,
                vec![cell(at(-1, 1), vec![by_id(a), by_id(a), by_id(b)])],
            )],
        },
        "twice",
    );
    refused(
        Arrangement {
            revision: None,
            grids: vec![grid(
                1,
                vec![cell(at(-1, 1), vec![by_id(a), by_id(b), by_id(99)])],
            )],
        },
        "no window 99",
    );

    let sized = |size| Arrangement {
        revision: None,
        grids: vec![ArrangedGrid {
            size: Some(size),
            ..grid(1, vec![cell(at(0, 0), vec![by_id(a), by_id(b)])])
        }],
    };
    refused(sized([2, 2]), "a side is odd");
    refused(sized([3, 11]), "a side is odd");
    let shaped = |tiles: &str, active: usize| {
        let mut doc = Arrangement::read(&format!(
            "[[grids]]\nnumber = 1\n[[grids.cells]]\nat = [0, 0]\nactive = {active}\ntiles = {tiles}\n\
             [[grids.cells.windows]]\nid = {a}\n[[grids.cells.windows]]\nid = {b}\n"
        ))
        .unwrap();
        doc.revision = None;
        doc
    };
    refused(
        shaped(
            r#"{ split = { ratio = 1.5, first = "leaf", second = "leaf" } }"#,
            1,
        ),
        "not from 0 to 1",
    );
    refused(
        shaped(
            r#"{ split = { ratio = 0.5, first = "leaf", second = "leaf" } }"#,
            0,
        ),
        "count from 1",
    );

    // Once the arrangement changed, a document from before is refused.
    c.send(Request::action(subline_ipc::Action::MoveTileRight));
    c.wait_still();
    refused_after_change(&c, before.revision, a, b);
}

fn refused_after_change(c: &Compositor, revision: Option<u64>, a: u64, b: u64) {
    let now = layout(c);
    let err = arrange(
        c,
        Arrangement {
            revision,
            grids: vec![grid(1, vec![cell(at(-1, 1), vec![by_id(a), by_id(b)])])],
        },
    )
    .unwrap_err();
    assert!(err.contains("changed"), "{err}");
    assert_eq!(layout(c), now);
}

#[test]
fn a_window_to_open_has_its_tile_at_once_by_the_id_it_will_have() {
    let dir = std::env::temp_dir().join(format!("subline-arrange-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let c = Compositor::new("1520x952")
        .envs(&[("XDG_DATA_HOME", &dir)])
        .start();
    let a = c.open("test.a", 0xff303030);
    let id = c.window_id("test.a");
    let done = arrange(
        &c,
        Arrangement {
            revision: None,
            grids: vec![grid(
                1,
                vec![cell(
                    at(0, 0),
                    vec![
                        by_id(id),
                        ArrangedWindow {
                            app_id: Some("test.c".into()),
                            command: Some("true".into()),
                            ..ArrangedWindow::default()
                        },
                    ],
                )],
            )],
        },
    )
    .unwrap();
    let opened = &done.grids[0].cells[0].windows[1];
    assert!(opened.coming);
    let tile = opened.id.unwrap();
    assert!(
        arrange(
            &c,
            Arrangement {
                revision: None,
                grids: vec![grid(1, vec![cell(at(0, 0), vec![by_id(id)])])],
            },
        )
        .is_err(),
        "the waiting tile is in the grid, so it is named too"
    );

    let w = TestWindow::open(&c.wayland, "test.c", 0xff909090);
    wait_for("drawn", || {
        (w.drawn_width.load(Ordering::Relaxed) > 0).then_some(())
    });
    wait_for("the window in its tile", || {
        let doc = layout(&c);
        let windows = &doc.grids[0].cells[0].windows;
        (windows.len() == 2 && !windows[1].coming).then(|| windows[1].id)
    });
    assert_eq!(c.window_id("test.c"), tile, "it has the tile's id");
    assert_eq!(c.focused_app().as_deref(), Some("test.a"));
    drop((a, w));
    let _ = fs::remove_dir_all(&dir);
}

/// A program with several windows to open starts once; when one window has come and no other
/// follows for `session.reopen_wait`, it starts for all the rest at once, not one per wait.
#[test]
fn a_programs_other_windows_start_together_once_its_windows_stop_coming() {
    let dir = std::env::temp_dir().join(format!("subline-arrange-reopen-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let log = dir.join("started");
    let c = Compositor::new("1520x952")
        .config("version = 1\n[session]\nreopen_wait = 0.2\n")
        .start();
    let to_open = || ArrangedWindow {
        app_id: Some("test.t".into()),
        command: Some(format!("echo x >> '{}'", log.display())),
        ..ArrangedWindow::default()
    };
    arrange(
        &c,
        Arrangement {
            revision: None,
            grids: vec![grid(
                1,
                vec![cell(at(0, 0), vec![to_open(), to_open(), to_open()])],
            )],
        },
    )
    .unwrap();
    let started = || fs::read_to_string(&log).map_or(0, |s| s.lines().count());
    wait_for("the first start", || (started() == 1).then_some(()));
    let w = TestWindow::open(&c.wayland, "test.t", 0xff303030);
    wait_for("the other two started", || (started() == 3).then_some(()));
    drop(w);
    let _ = fs::remove_dir_all(&dir);
}
