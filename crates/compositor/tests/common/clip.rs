//! What the clipboard holds, as a clipboard manager (ext-data-control) reads it.

use std::{os::fd::AsFd, os::unix::net::UnixStream, path::Path};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
};

#[derive(Default)]
struct State {
    offered: Vec<(ExtDataControlOfferV1, String)>,
    selection: Option<Option<ExtDataControlOfferV1>>,
}

/// The selection's bytes as `mime`, or none when nothing on it offers that type.
pub fn read(wayland: &Path, mime: &str) -> Option<Vec<u8>> {
    let conn = Connection::from_socket(UnixStream::connect(wayland).unwrap()).unwrap();
    let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
    let qh = queue.handle();
    let manager: ExtDataControlManagerV1 = globals.bind(&qh, 1..=1, ()).unwrap();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).unwrap();
    let _device = manager.get_data_device(&seat, &qh, ());
    let mut state = State::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while state.selection.is_none() {
        assert!(std::time::Instant::now() < deadline, "no selection heard");
        queue.flush().unwrap();
        if let Some(guard) = queue.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: std::os::fd::AsRawFd::as_raw_fd(&guard.connection_fd()),
                events: libc::POLLIN,
                revents: 0,
            };
            // Safety: one valid pollfd for the duration of the call.
            if unsafe { libc::poll(&mut pfd, 1, 20) } > 0 {
                let _ = guard.read();
            }
        }
        queue.dispatch_pending(&mut state).unwrap();
    }
    let offer = state.selection.clone().flatten()?;
    if !state.offered.iter().any(|(o, m)| *o == offer && m == mime) {
        return None;
    }
    let (mut rx, tx) = std::io::pipe().unwrap();
    offer.receive(mime.into(), tx.as_fd());
    drop(tx);
    queue.roundtrip(&mut state).unwrap();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut rx, &mut bytes).unwrap();
    Some(bytes)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ExtDataControlManagerV1,
        _: <ExtDataControlManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlOfferV1, ()> for State {
    fn event(
        state: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            state.offered.push((offer.clone(), mime_type));
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_device_v1::Event::Selection { id } = event {
            state.selection = Some(id);
        }
    }

    event_created_child!(State, ExtDataControlDeviceV1, [ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ())]);
}
