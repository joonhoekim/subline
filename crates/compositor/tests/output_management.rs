//! A wlr-output-management client, as wlr-randr or kanshi would be.

mod common;

use std::{collections::HashMap, os::unix::net::UnixStream};

use common::Compositor;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::ObjectId,
    event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry,
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1,
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

#[derive(Default, Debug)]
struct Head {
    name: String,
    make: String,
    enabled: bool,
    modes: Vec<ZwlrOutputModeV1>,
    current: Option<ObjectId>,
    position: (i32, i32),
    scale: f64,
    finished: bool,
}

#[derive(Default)]
struct State {
    heads: Vec<(ZwlrOutputHeadV1, Head)>,
    /// Each mode's size and refresh.
    modes: HashMap<ObjectId, (i32, i32, i32)>,
    serial: Option<u32>,
    dones: u32,
    result: Option<&'static str>,
}

impl State {
    fn head(&self, name: &str) -> &Head {
        &self
            .heads
            .iter()
            .find(|(_, h)| h.name == name && !h.finished)
            .unwrap()
            .1
    }

    fn proxy(&self, name: &str) -> ZwlrOutputHeadV1 {
        self.heads
            .iter()
            .find(|(_, h)| h.name == name && !h.finished)
            .unwrap()
            .0
            .clone()
    }

    fn mode(&self, name: &str, size: (i32, i32), refresh: i32) -> ZwlrOutputModeV1 {
        self.head(name)
            .modes
            .iter()
            .find(|m| self.modes[&m.id()] == (size.0, size.1, refresh))
            .unwrap()
            .clone()
    }

    fn current(&self, name: &str) -> (i32, i32, i32) {
        self.modes[self.head(name).current.as_ref().unwrap()]
    }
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

impl Dispatch<ZwlrOutputManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrOutputManagerV1,
        event: zwlr_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => {
                state.heads.push((head, Head::default()))
            }
            zwlr_output_manager_v1::Event::Done { serial } => {
                state.serial = Some(serial);
                state.dones += 1;
            }
            _ => {}
        }
    }

    event_created_child!(State, ZwlrOutputManagerV1, [zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ())]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &ZwlrOutputHeadV1,
        event: zwlr_output_head_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, head)) = state.heads.iter_mut().find(|(p, _)| p == proxy) else {
            return;
        };
        match event {
            zwlr_output_head_v1::Event::Name { name } => head.name = name,
            zwlr_output_head_v1::Event::Make { make } => head.make = make,
            zwlr_output_head_v1::Event::Mode { mode } => head.modes.push(mode),
            zwlr_output_head_v1::Event::Enabled { enabled } => head.enabled = enabled != 0,
            zwlr_output_head_v1::Event::CurrentMode { mode } => head.current = Some(mode.id()),
            zwlr_output_head_v1::Event::Position { x, y } => head.position = (x, y),
            zwlr_output_head_v1::Event::Scale { scale } => head.scale = scale,
            zwlr_output_head_v1::Event::Finished => head.finished = true,
            _ => {}
        }
    }

    event_created_child!(State, ZwlrOutputHeadV1, [zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ())]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &ZwlrOutputModeV1,
        event: zwlr_output_mode_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let entry = state.modes.entry(proxy.id()).or_default();
        match event {
            zwlr_output_mode_v1::Event::Size { width, height } => {
                (entry.0, entry.1) = (width, height)
            }
            zwlr_output_mode_v1::Event::Refresh { refresh } => entry.2 = refresh,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrOutputConfigurationV1,
        event: zwlr_output_configuration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.result = Some(match event {
            zwlr_output_configuration_v1::Event::Succeeded => "succeeded",
            zwlr_output_configuration_v1::Event::Failed => "failed",
            _ => "cancelled",
        });
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrOutputConfigurationHeadV1,
        _: <ZwlrOutputConfigurationHeadV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

struct Client {
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    manager: ZwlrOutputManagerV1,
    state: State,
}

impl Client {
    fn connect(compositor: &Compositor) -> Self {
        let conn =
            Connection::from_socket(UnixStream::connect(&compositor.wayland).unwrap()).unwrap();
        let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
        let qh = queue.handle();
        let manager: ZwlrOutputManagerV1 = globals.bind(&qh, 1..=4, ()).unwrap();
        let mut state = State::default();
        queue.roundtrip(&mut state).unwrap();
        Self {
            queue,
            qh,
            manager,
            state,
        }
    }

    fn until(&mut self, what: &str, f: impl Fn(&State) -> bool) {
        for _ in 0..200 {
            self.queue.roundtrip(&mut self.state).unwrap();
            if f(&self.state) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    }

    /// Sets heads up through a configuration, `serial` being the one it is made for.
    fn apply(
        &mut self,
        serial: u32,
        set: impl FnOnce(&State, &ZwlrOutputConfigurationV1, &QueueHandle<State>),
    ) -> &'static str {
        self.state.result = None;
        let conf = self.manager.create_configuration(serial, &self.qh, ());
        set(&self.state, &conf, &self.qh);
        conf.apply();
        self.until("the outcome", |s| s.result.is_some());
        conf.destroy();
        self.state.result.unwrap()
    }
}

#[test]
fn a_client_reads_and_arranges_the_displays() {
    let compositor = Compositor::start("1520x952,1920x1080");
    let mut client = Client::connect(&compositor);
    let s = &client.state;
    assert_eq!(
        s.heads
            .iter()
            .map(|(_, h)| h.name.as_str())
            .collect::<Vec<_>>(),
        ["headless", "headless-2"]
    );
    let monitor = s.head("headless-2");
    assert!(monitor.enabled && monitor.make == "subline");
    assert_eq!(
        (monitor.modes.len(), monitor.position, monitor.scale),
        (4, (1520, 0), 1.0)
    );
    assert_eq!(s.current("headless-2"), (1920, 1080, 60000));

    let serial = s.serial.unwrap();
    let outcome = client.apply(serial, |s, conf, qh| {
        conf.enable_head(&s.proxy("headless"), qh, ());
        let head = conf.enable_head(&s.proxy("headless-2"), qh, ());
        head.set_mode(&s.mode("headless-2", (1280, 720), 60000));
        head.set_scale(2.0);
        head.set_position(-640, 0);
    });
    assert_eq!(outcome, "succeeded");
    let monitor = compositor
        .outputs()
        .outputs
        .into_iter()
        .find(|o| o.name == "headless-2")
        .unwrap();
    assert_eq!(
        (monitor.mode, monitor.logical),
        ([1280, 720], [0, 0, 640, 360])
    );
    let file = std::fs::read_to_string(compositor.dir().join("subline/displays.toml")).unwrap();
    assert!(
        file.contains("scale = 2.0") && file.contains("mode = \"1280x720@60.000\""),
        "remembered: {file}"
    );

    client.until("the new state", |s| {
        s.serial != Some(serial) && s.head("headless-2").scale == 2.0
    });
    assert_eq!(client.state.head("headless").position, (640, 0));
    assert_eq!(client.state.current("headless-2"), (1280, 720, 60000));

    let outcome = client.apply(serial, |s, conf, qh| {
        conf.enable_head(&s.proxy("headless"), qh, ());
    });
    assert_eq!(outcome, "cancelled", "made for a state gone by");

    let serial = client.state.serial.unwrap();
    let outcome = client.apply(serial, |s, conf, _| {
        conf.disable_head(&s.proxy("headless"));
        conf.disable_head(&s.proxy("headless-2"));
    });
    assert_eq!(outcome, "failed", "one display stays on");

    let outcome = client.apply(serial, |s, conf, qh| {
        conf.enable_head(&s.proxy("headless"), qh, ());
        conf.disable_head(&s.proxy("headless-2"));
    });
    assert_eq!(outcome, "succeeded");
    client.until("the monitor off", |s| !s.head("headless-2").enabled);
    assert!(!compositor.outputs().outputs[1].enabled);
}

#[test]
fn a_mirror_is_an_enabled_head_where_its_source_is() {
    let compositor = Compositor::start("1520x952,1920x1080");
    let mirror = subline_ipc::OutputChange {
        name: "headless-2".into(),
        mirror: Some("headless".into()),
        ..Default::default()
    };
    compositor.send(subline_ipc::Request::OutputSet(vec![mirror]));
    let mut client = Client::connect(&compositor);
    let monitor = client.state.head("headless-2");
    assert!(monitor.enabled);
    assert_eq!(monitor.position, (0, 0), "at the panel's place");
    assert_eq!(client.state.current("headless-2"), (1920, 1080, 60000));

    let serial = client.state.serial.unwrap();
    let outcome = client.apply(serial, |s, conf, qh| {
        conf.enable_head(&s.proxy("headless"), qh, ());
        let head = conf.enable_head(&s.proxy("headless-2"), qh, ());
        head.set_mode(&s.mode("headless-2", (1280, 720), 60000));
        head.set_position(1520, 0);
    });
    assert_eq!(outcome, "succeeded");
    let monitor = compositor
        .outputs()
        .outputs
        .into_iter()
        .find(|o| o.name == "headless-2")
        .unwrap();
    assert_eq!(
        (monitor.mirror.as_deref(), monitor.mode),
        (Some("headless"), [1280, 720]),
        "still a mirror, in the new mode"
    );
}
