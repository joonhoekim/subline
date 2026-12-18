//! A window at a place: `open` lays its tile at once, by the id its window will have;
//! `move-window` puts a window or a waiting tile in a grid's cell or a drawer. Neither moves a
//! display's view or the keyboard.

mod common;

use common::{Compositor, at, client::TestWindow, wait_for};
use subline_ipc::{CellAt, Place, Request, Response, View};

fn open(c: &Compositor, opens: &str, place: Option<Place>) -> Result<u64, String> {
    match c.reply(Request::Open {
        opens: opens.into(),
        place,
    })? {
        Response::Opened(id) => Ok(id),
        other => panic!("{other:?}"),
    }
}

fn cell(grid: usize, x: i32, y: i32) -> Place {
    Place::Cell {
        grid,
        cell: Some(at(x, y)),
    }
}

fn drawer(zone: &str) -> Place {
    Place::Drawer { zone: zone.into() }
}

/// Grid `grid`'s cells with windows and their windows' ids.
fn places(c: &Compositor, grid: usize) -> Vec<(CellAt, Vec<u64>)> {
    match c.send(Request::Layout { grid: Some(grid) }) {
        Response::Layout(doc) => doc.grids[0]
            .cells
            .iter()
            .filter(|cell| !cell.windows.is_empty())
            .map(|cell| (cell.at, cell.windows.iter().filter_map(|w| w.id).collect()))
            .collect(),
        other => panic!("{other:?}"),
    }
}

fn held(c: &Compositor) -> Vec<u64> {
    c.state()
        .drawers
        .iter()
        .filter_map(|d| d.window.as_ref().map(|w| w.id))
        .collect()
}

/// The view and the keyboard: the grid and cell shown, and the focused app.
fn view(c: &Compositor) -> (usize, CellAt, Option<String>) {
    let state = c.state();
    (state.grid, state.cell, c.focused_app())
}

#[test]
fn an_app_opened_in_the_empty_cell_shown_puts_home_away() {
    let c = Compositor::start("1520x952");
    assert_eq!(c.state().view, View::Home, "an empty cell is home");
    let before = view(&c);

    open(&c, "spawn:true", Some(cell(2, 1, 1))).unwrap();
    assert_eq!(c.state().view, View::Home, "a tile out of sight leaves it");

    let (grid, shown) = (before.0, before.1);
    open(&c, "spawn:true", Some(cell(grid, shown.x, shown.y))).unwrap();
    assert_eq!(c.state().view, View::Cell, "its tile is in the cell shown");
    assert_eq!(view(&c), before, "no place or keyboard moved");
}

#[test]
fn an_app_opened_at_a_place_comes_there_by_the_id_it_was_given() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", 0xff303030);
    let a = c.window_id("test.a");
    c.wait_still();
    let before = view(&c);

    let id = open(&c, "spawn:true", Some(cell(2, 1, 1))).unwrap();
    assert_eq!(places(&c, 2), [(at(1, 1), vec![id])], "its tile, at once");
    assert_eq!(view(&c), before);
    let _b = TestWindow::open(&c.wayland, "test.b", 0xff606060);
    wait_for("b in its tile", || {
        let Response::Layout(doc) = c.send(Request::Layout { grid: Some(2) }) else {
            return None;
        };
        let w = &doc.grids[0].cells[0].windows[0];
        (!w.coming && w.app_id.as_deref() == Some("test.b") && w.id == Some(id)).then_some(())
    });
    assert_eq!(places(&c, 2), [(at(1, 1), vec![id])]);
    assert_eq!(view(&c), before, "no view or keyboard moved");

    let d = open(&c, "spawn:true", Some(drawer("left.bottom"))).unwrap();
    let _d = TestWindow::open(&c.wayland, "test.d", 0xff909090);
    wait_for("d in the drawer", || held(&c).contains(&d).then_some(()));
    assert!(
        c.state().drawers.iter().all(|d| !d.open),
        "the drawer does not come out"
    );
    assert_eq!(view(&c), before);
    let err = open(&c, "spawn:true", Some(drawer("left.bottom"))).unwrap_err();
    assert!(err.contains("holds a window"), "{err}");
    assert!(open(&c, "nothing", None).is_err());
    assert!(
        open(&c, "files", Some(cell(1, 2, 0))).is_err(),
        "no cell 2,0"
    );
    assert!(
        open(&c, "spawn:true", Some(cell(12, -1, 1))).is_err(),
        "no grid 12"
    );
    let _ = a;
}

#[test]
fn a_window_moves_between_cells_and_drawers_and_the_view_stays() {
    let c = Compositor::start("1520x952");
    let _a = c.open("test.a", 0xff303030);
    c.send(Request::cell(1, 0));
    let _b = c.open("test.b", 0xff606060);
    c.send(Request::cell(0, 0));
    c.wait_still();
    let (a, b) = (c.window_id("test.a"), c.window_id("test.b"));
    let before = view(&c);
    assert_eq!(before.2.as_deref(), Some("test.a"));

    let moved = |id, place| c.reply(Request::MoveWindow { id, place }).map(drop);
    moved(b, cell(1, -1, 1)).unwrap();
    assert_eq!(places(&c, 1), [(at(-1, 1), vec![b]), (at(0, 0), vec![a])]);
    moved(
        b,
        Place::Cell {
            grid: 3,
            cell: None,
        },
    )
    .unwrap();
    assert_eq!(
        places(&c, 3),
        [(at(0, 0), vec![b])],
        "the cell grid 3 is on"
    );
    assert_eq!(view(&c), before);

    moved(b, drawer("right.top")).unwrap();
    assert_eq!(held(&c), [b]);
    assert!(
        !c.state().grids.iter().any(|g| g.number == 3),
        "grid 3 went empty"
    );
    moved(b, drawer("left.top")).unwrap();
    assert_eq!(held(&c), [b], "from drawer to drawer");
    moved(b, cell(1, 0, 0)).unwrap();
    assert!(held(&c).is_empty());
    assert_eq!(places(&c, 1), [(at(0, 0), vec![a, b])]);
    assert_eq!(view(&c), before, "a keeps the keyboard");

    // The window with the keyboard leaves: the keyboard stays with the cell.
    moved(a, cell(1, -1, 1)).unwrap();
    let after = view(&c);
    assert_eq!((after.0, after.1), (before.0, before.1));
    assert_eq!(after.2.as_deref(), Some("test.b"));

    assert!(
        moved(99, cell(1, -1, 1))
            .unwrap_err()
            .contains("no window 99")
    );
    assert!(moved(99, cell(5, -1, 1)).is_err());
    assert!(
        !c.state().grids.iter().any(|g| g.number == 5),
        "a refused request makes no grid"
    );
    assert!(moved(a, cell(1, 2, 0)).is_err());

    c.send(Request::Attention(a));
    assert_eq!(c.state().attention, [a]);
}

/// A window that names itself before its first commit, while someone listens to the events,
/// still comes into the tile kept for it.
#[test]
fn a_window_titled_before_it_is_placed_comes_to_its_place_while_events_are_heard() {
    let c = Compositor::start("1520x952");
    let mut events = subline_ipc::Socket::connect_to(&c.ipc).unwrap();
    assert_eq!(
        events.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );
    let id = open(&c, "spawn:true", Some(cell(1, 0, 1))).unwrap();
    let spec = common::client::Spec {
        title: Some("named early".into()),
        ..Default::default()
    };
    let _b = TestWindow::open_spec(&c.wayland, "test.b", 0xff606060, spec);
    wait_for("b in its tile", || {
        let Response::Layout(doc) = c.send(Request::Layout { grid: Some(1) }) else {
            return None;
        };
        let cell = doc.grids[0].cells.iter().find(|cell| cell.at == at(0, 1))?;
        let w = cell.windows.first()?;
        (!w.coming && w.app_id.as_deref() == Some("test.b") && w.id == Some(id)).then_some(())
    });
}
