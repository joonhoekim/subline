mod common;

use std::time::{Duration, Instant};

use common::Compositor;
use subline_ipc::{CellAt, Event, Request, Response, Socket};

#[test]
fn a_subscriber_that_never_reads_holds_nobody_up() {
    let compositor = Compositor::start("1280x800");
    let subscribe = || {
        let mut socket = Socket::connect_to(&compositor.ipc).unwrap();
        assert_eq!(
            socket.send(&Request::EventStream).unwrap(),
            Ok(Response::Handled)
        );
        socket
    };
    let _stalled = subscribe();
    let mut reader = subscribe();
    let start = Instant::now();
    for i in 0..60 {
        compositor.send(Request::cell(i % 2 - 1, 1));
    }
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
    let mut focus = 0;
    while focus < 30 {
        if let Event::FocusChanged { .. } = reader.read_event().unwrap() {
            focus += 1;
        }
    }
    compositor.state();
}

/// A client that asks for the events twice still hears each once.
#[test]
fn a_second_subscription_does_not_double_the_events() {
    let compositor = Compositor::start("1280x800");
    let mut socket = Socket::connect_to(&compositor.ipc).unwrap();
    for _ in 0..2 {
        assert_eq!(
            socket.send(&Request::EventStream).unwrap(),
            Ok(Response::Handled)
        );
    }
    for x in [0, -1, 0] {
        compositor.send(Request::cell(x, 1));
    }
    let mut cells = Vec::new();
    while cells.len() < 3 {
        if let Event::FocusChanged { cell, .. } = socket.read_event().unwrap() {
            cells.push(cell);
        }
    }
    assert_eq!(
        cells,
        [CellAt::new(0, 1), CellAt::new(-1, 1), CellAt::new(0, 1)],
        "where they are"
    );
}

/// A window is told with its place when it opens, and again when its place or title changes; a
/// tile waiting for a window is told when it stops without one.
#[test]
fn a_windows_place_and_title_and_a_launch_that_ends_are_told() {
    use subline_ipc::{LaunchOutcome, Place};
    let compositor = Compositor::start("1280x800");
    let mut socket = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(
        socket.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );
    let mut next = |want: &dyn Fn(&Event) -> bool| loop {
        let event = socket.read_event().unwrap();
        if want(&event) {
            return event;
        }
    };
    let a = compositor.open("test.a", 0xff303030);
    let Event::WindowOpened { window, place } = next(&|e| matches!(e, Event::WindowOpened { .. }))
    else {
        unreachable!()
    };
    let id = window.id;
    assert_eq!(
        place,
        Some(Place::Cell {
            grid: 1,
            cell: Some(CellAt::MIDDLE)
        })
    );
    compositor.send(Request::MoveWindow {
        id,
        place: Place::Cell {
            grid: 1,
            cell: Some(CellAt::new(0, 1)),
        },
    });
    let changed = next(&|e| matches!(e, Event::WindowChanged { .. }));
    assert_eq!(
        changed,
        Event::WindowChanged {
            window: window.clone(),
            place: Some(Place::Cell {
                grid: 1,
                cell: Some(CellAt::new(0, 1))
            }),
        }
    );
    a.ask(common::client::Ask::Title("renamed".into()));
    let Event::WindowChanged { window, .. } = next(&|e| matches!(e, Event::WindowChanged { .. }))
    else {
        unreachable!()
    };
    assert_eq!(window.title.as_deref(), Some("renamed"));

    let Response::Opened(tile) = compositor.send(Request::Open {
        opens: "spawn:false".into(),
        place: None,
    }) else {
        unreachable!()
    };
    assert_eq!(
        next(&|e| matches!(e, Event::LaunchEnded { .. })),
        Event::LaunchEnded {
            id: tile,
            outcome: LaunchOutcome::Failed
        }
    );
}

/// A window there before the events were asked for is told when it moves, as one that opened
/// after.
#[test]
fn a_window_from_before_the_subscription_is_told_when_it_moves() {
    use subline_ipc::Place;
    let compositor = Compositor::start("1280x800");
    let _a = compositor.open("test.a", 0xff303030);
    let id = compositor.window_id("test.a");
    let mut socket = Socket::connect_to(&compositor.ipc).unwrap();
    assert_eq!(
        socket.send(&Request::EventStream).unwrap(),
        Ok(Response::Handled)
    );
    compositor.send(Request::MoveWindow {
        id,
        place: Place::Cell {
            grid: 1,
            cell: Some(CellAt::new(-1, 1)),
        },
    });
    loop {
        if let Event::WindowChanged { window, place } = socket.read_event().unwrap() {
            assert_eq!(window.id, id);
            assert_eq!(
                place,
                Some(Place::Cell {
                    grid: 1,
                    cell: Some(CellAt::new(-1, 1))
                })
            );
            break;
        }
    }
    assert!(
        compositor.reply(Request::Perform("none".into())).is_err(),
        "none unbinds a key; it does nothing to perform"
    );
}
