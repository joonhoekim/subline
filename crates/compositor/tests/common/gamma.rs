//! A minimal wlr-gamma-control client, as wlsunset is: one control per display, a ramp written
//! to a file handed over.

use std::{io::Write, os::unix::net::UnixStream, path::Path, time::Duration};

use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_output, wl_registry},
};
use wayland_protocols_wlr::gamma_control::v1::client::{
    zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1,
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};

#[derive(Default)]
struct State {
    outputs: Vec<(wl_output::WlOutput, String)>,
    /// Entries per channel, once told.
    size: Option<u32>,
    failed: bool,
}

pub struct Gamma {
    _conn: Connection,
    queue: EventQueue<State>,
    state: State,
    manager: ZwlrGammaControlManagerV1,
    control: Option<ZwlrGammaControlV1>,
}

impl Gamma {
    pub fn connect(wayland: &Path) -> Self {
        let conn = Connection::from_socket(UnixStream::connect(wayland).unwrap()).unwrap();
        let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
        let qh = queue.handle();
        let manager = globals
            .bind(&qh, 1..=1, ())
            .expect("zwlr_gamma_control_manager_v1");
        let mut state = State::default();
        let outputs = globals
            .contents()
            .clone_list()
            .into_iter()
            .filter(|g| g.interface == "wl_output");
        state.outputs = outputs
            .map(|g| {
                (
                    globals.registry().bind(g.name, g.version.min(4), &qh, ()),
                    String::new(),
                )
            })
            .collect();
        queue.roundtrip(&mut state).unwrap();
        Self {
            _conn: conn,
            queue,
            state,
            manager,
            control: None,
        }
    }

    /// Asks for `output`'s control: its size, or none if it failed.
    pub fn take(&mut self, output: &str) -> Option<u32> {
        let wl = self
            .state
            .outputs
            .iter()
            .find(|(_, n)| n == output)
            .unwrap_or_else(|| panic!("no output {output}"))
            .0
            .clone();
        self.state.size = None;
        self.state.failed = false;
        self.control = Some(
            self.manager
                .get_gamma_control(&wl, &self.queue.handle(), ()),
        );
        for _ in 0..50 {
            self.queue.roundtrip(&mut self.state).unwrap();
            if self.state.failed || self.state.size.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.state.failed {
            None
        } else {
            self.state.size
        }
    }

    /// Sets the ramp: red, then green, then blue, `size` each.
    pub fn set(&mut self, ramp: &[u16]) {
        let mut file = tempfile();
        let bytes: Vec<u8> = ramp.iter().flat_map(|v| v.to_ne_bytes()).collect();
        file.write_all(&bytes).unwrap();
        self.control
            .as_ref()
            .unwrap()
            .set_gamma(std::os::fd::AsFd::as_fd(&file));
        self.queue.roundtrip(&mut self.state).unwrap();
    }

    pub fn failed(&mut self) -> bool {
        self.queue.roundtrip(&mut self.state).unwrap();
        self.state.failed
    }

    pub fn release(&mut self) {
        if let Some(c) = self.control.take() {
            c.destroy();
        }
        self.queue.roundtrip(&mut self.state).unwrap();
    }
}

fn tempfile() -> std::fs::File {
    let path = std::env::temp_dir().join(format!(
        "subline-gamma-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    let _ = std::fs::remove_file(&path);
    file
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

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event
            && let Some(o) = state.outputs.iter_mut().find(|(o, _)| o == output)
        {
            o.1 = name;
        }
    }
}

impl Dispatch<ZwlrGammaControlManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrGammaControlManagerV1,
        _: <ZwlrGammaControlManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrGammaControlV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => state.size = Some(size),
            zwlr_gamma_control_v1::Event::Failed => state.failed = true,
            _ => {}
        }
    }
}
