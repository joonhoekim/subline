mod common;

use std::time::{Duration, Instant};

use common::Compositor;
use subline_ipc::{Event, Request, Response, Socket};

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
        compositor.send(Request::Cell(1 + i % 2));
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
    for cell in [2, 1, 2] {
        compositor.send(Request::Cell(cell));
    }
    let mut cells = Vec::new();
    while cells.len() < 3 {
        if let Event::FocusChanged { cell, .. } = socket.read_event().unwrap() {
            cells.push(cell);
        }
    }
    assert_eq!(cells, [1, 0, 1], "counted from 0");
}
