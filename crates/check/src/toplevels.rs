//! The windows a taskbar sees, through wlr-foreign-toplevel-management.

use serde::Serialize;
use wayland_client::{
    Connection, Dispatch, QueueHandle, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct Toplevel {
    pub app_id: String,
    pub title: String,
    pub activated: bool,
    pub fullscreen: bool,
}

#[derive(Default)]
struct Listing {
    handles: Vec<(ZwlrForeignToplevelHandleV1, Toplevel, bool)>,
}

/// The toplevels the compositor lists, once each has said all about itself.
pub fn list() -> Result<Vec<Toplevel>, Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Listing>(&conn)?;
    let qh = queue.handle();
    let _manager: ZwlrForeignToplevelManagerV1 = globals.bind(&qh, 1..=3, ())?;
    let mut listing = Listing::default();
    for _ in 0..3 {
        queue.roundtrip(&mut listing)?;
    }
    Ok(listing
        .handles
        .into_iter()
        .filter(|(_, _, done)| *done)
        .map(|(_, t, _)| t)
        .collect())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Listing {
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

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for Listing {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } = event {
            state.handles.push((toplevel, Toplevel::default(), false));
        }
    }

    event_created_child!(Listing, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for Listing {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_foreign_toplevel_handle_v1::{Event, State};
        let Some(i) = state.handles.iter().position(|(h, _, _)| h == handle) else {
            return;
        };
        let entry = &mut state.handles[i];
        match event {
            Event::AppId { app_id } => entry.1.app_id = app_id,
            Event::Title { title } => entry.1.title = title,
            Event::State { state: bytes } => {
                let states: Vec<u32> = bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                entry.1.activated = states.contains(&(State::Activated as u32));
                entry.1.fullscreen = states.contains(&(State::Fullscreen as u32));
            }
            Event::Done => entry.2 = true,
            Event::Closed => {
                state.handles.remove(i);
            }
            _ => {}
        }
    }
}
