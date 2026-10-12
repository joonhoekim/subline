use std::{
    io::{ErrorKind, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    time::Duration,
};

use smithay::{
    desktop::Window,
    reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic},
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};
use subline_ipc::{Event, Reply, Request, Response, SCHEMA_VERSION};

use crate::{
    ribbon::ColumnWidth,
    state::{Subline, window_id},
};

pub struct IpcServer {
    pub path: PathBuf,
    event_streams: Vec<UnixStream>,
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl IpcServer {
    pub fn start(handle: &LoopHandle<'static, Subline>, wayland_socket: &str) -> std::io::Result<Self> {
        let dir = subline_ipc::socket_dir();
        // Sockets left by sessions that were killed: the pid in the name is gone.
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let pid = name.strip_prefix("subline.").and_then(|n| n.strip_suffix(".sock")).and_then(|n| n.rsplit('.').next());
            if let Some(pid) = pid
                && pid.parse::<u32>().is_ok()
                && !std::path::Path::new("/proc").join(pid).exists()
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let path = dir.join(format!("subline.{wayland_socket}.{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;

        let client_handle = handle.clone();
        handle
            .insert_source(Generic::new(listener, Interest::READ, Mode::Level), move |_, listener, _| {
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => accept(&client_handle, stream),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => tracing::warn!(%e, "ipc accept"),
                    }
                }
                Ok(PostAction::Continue)
            })
            .map_err(|e| e.error)?;

        Ok(Self { path, event_streams: Vec::new() })
    }

    pub fn broadcast(&mut self, event: &Event) {
        let mut line = serde_json::to_string(event).unwrap();
        line.push('\n');
        self.event_streams.retain_mut(|s| s.write_all(line.as_bytes()).is_ok());
    }
}

fn accept(handle: &LoopHandle<'static, Subline>, stream: UnixStream) {
    // A client that stops reading must not stall the compositor.
    let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
    let mut buf = Vec::new();
    let result = handle.insert_source(Generic::new(stream, Interest::READ, Mode::Level), move |_, stream, state| {
        let mut chunk = [0; 4096];
        let n = match (&**stream).read(&mut chunk) {
            Ok(0) | Err(_) => return Ok(PostAction::Remove),
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        while let Some(end) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=end).collect();
            let reply: Reply = match serde_json::from_slice::<Request>(&line) {
                Ok(Request::EventStream) => match stream.try_clone() {
                    Ok(s) => {
                        if let Some(ipc) = &mut state.ipc {
                            ipc.event_streams.push(s);
                        }
                        Ok(Response::Handled)
                    }
                    Err(e) => Err(e.to_string()),
                },
                Ok(request) => state.handle_request(request),
                Err(e) => Err(format!("bad request: {e}")),
            };
            let mut out = serde_json::to_string(&reply).unwrap();
            out.push('\n');
            if (&**stream).write_all(out.as_bytes()).is_err() {
                return Ok(PostAction::Remove);
            }
        }
        Ok(PostAction::Continue)
    });
    if let Err(e) = result {
        tracing::warn!(error = %e.error, "ipc client source");
    }
}

impl Subline {
    fn handle_request(&mut self, request: Request) -> Reply {
        self.request_redraw();
        match request {
            Request::Version => Ok(Response::Version {
                schema: SCHEMA_VERSION,
                compositor: env!("CARGO_PKG_VERSION").into(),
            }),
            Request::State => Ok(Response::State(self.shell_state())),
            Request::Bindings => Ok(Response::Bindings(
                self.keys.bindings.iter().map(|b| subline_ipc::KeyBinding { combo: b.combo.clone(), action: b.action.clone() }).collect(),
            )),
            Request::Action(action) => {
                self.perform(action);
                Ok(Response::Handled)
            }
            Request::Workspace(0) => Err("workspaces count from 1".into()),
            Request::Workspace(n) => {
                self.perform_bound(crate::action::Bound::Workspace(n));
                Ok(Response::Handled)
            }
            Request::Grid(0) | Request::SendToGrid(0) => Err("grids count from 1".into()),
            Request::Grid(n) => {
                self.perform_bound(crate::action::Bound::Grid(n));
                Ok(Response::Handled)
            }
            Request::SendToGrid(n) => {
                self.perform_bound(crate::action::Bound::SendToGrid(n));
                Ok(Response::Handled)
            }
            Request::Screenshot { path, output } => self.screenshot(&path, output.as_deref()).map(|()| Response::Handled),
            Request::Outputs => Ok(Response::Outputs(self.outputs_state())),
            Request::OutputAdd { size, scale } => self.headless_add(size, scale).map(|()| Response::Outputs(self.outputs_state())),
            Request::OutputRemove { name } => self.headless_remove(&name).map(|()| Response::Outputs(self.outputs_state())),
            Request::OutputSet(changes) => self.outputs_set(&changes, false).map(|()| Response::Outputs(self.outputs_state())),
            Request::PointerMotion { dx, dy } => {
                let time = smithay::backend::input::InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
                self.pointer_by((dx, dy).into(), time);
                Ok(Response::Handled)
            }
            Request::PointerButton { pressed } => {
                let time = smithay::backend::input::InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
                let state = if pressed { smithay::backend::input::ButtonState::Pressed } else { smithay::backend::input::ButtonState::Released };
                self.pointer_button(0x110, state, time);
                Ok(Response::Handled)
            }
            Request::DeviceKey { code } => {
                if !self.device_key(code, true) {
                    return Err(format!("{code} is no device button"));
                }
                self.device_key(code, false);
                Ok(Response::Handled)
            }
            Request::Replay { path } => {
                let trace = subline_gesture::Trace::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                for timed in trace.events {
                    self.on_touch(timed.t_us, timed.event);
                }
                Ok(Response::Handled)
            }
            Request::Perf(command) => self.perf_request(command).map(Response::Perf),
            Request::EventStream => unreachable!("handled by the connection"),
        }
    }

    pub fn shell_state(&self) -> subline_ipc::ShellState {
        let (notification_list, banner) = self.notes_state();
        subline_ipc::ShellState {
            workspaces: self
                .ribbon
                .workspaces()
                .iter()
                .map(|ws| {
                    let tiles = self.ribbon.tile_rects(ws);
                    subline_ipc::Workspace {
                        columns: ws
                            .columns()
                            .iter()
                            .enumerate()
                            .map(|(i, c)| subline_ipc::Column {
                                window: ipc_window(&c.window),
                                width: c.width.into(),
                                tile: tiles.get(i).map(|t| [t.x, t.y, t.w, t.h]),
                            })
                            .collect(),
                        active_column: ws.active_column(),
                        maximized: ws.maximized(),
                    }
                })
                .collect(),
            active_workspace: self.ribbon.active_workspace(),
            grid: self.ribbon.grid().map(|(rows, columns)| [rows, columns]),
            focused_window: self.ribbon.active_window().map(window_id),
            animating: self.is_animating(),
            view: self.shell.view,
            whole: self.shell.whole,
            dock: self.shell.dock,
            dock_fade: (self.dock_fade(std::time::Instant::now()) * 1000.0).round() as u32,
            control_center: self.shell.panel.is_open(crate::shell::PanelKind::ControlCenter),
            notifications: self.shell.panel.is_open(crate::shell::PanelKind::Notifications),
            osk: self.osk.is_up(),
            notification_list,
            banner,
            home_bakes: self.home.bakes,
            empty: self.empty_state().map(str::to_owned),
            cover_bakes: self.empty.bakes,
            shape_bakes: self.paint.big_shape_bakes,
            grid_index: self.grid,
            grids: self.grids_state(),
            displays: self.displays_state(),
        }
    }

    pub fn emit(&mut self, event: Event) {
        if let Some(ipc) = &mut self.ipc {
            ipc.broadcast(&event);
        }
    }
}

pub fn ipc_window(window: &Window) -> subline_ipc::Window {
    let (app_id, title) = with_states(window.toplevel().unwrap().wl_surface(), |states| {
        let data = states.data_map.get::<XdgToplevelSurfaceData>().unwrap().lock().unwrap();
        (data.app_id.clone(), data.title.clone())
    });
    subline_ipc::Window { id: window_id(window), app_id, title }
}

impl From<ColumnWidth> for subline_ipc::ColumnWidth {
    fn from(width: ColumnWidth) -> Self {
        match width {
            ColumnWidth::Third => Self::Third,
            ColumnWidth::Half => Self::Half,
            ColumnWidth::TwoThirds => Self::TwoThirds,
            ColumnWidth::FiveSixths => Self::FiveSixths,
            ColumnWidth::Full => Self::Full,
        }
    }
}
