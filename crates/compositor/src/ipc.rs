use std::{
    cell::RefCell,
    collections::VecDeque,
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    rc::Rc,
};

use smithay::{
    desktop::Window,
    reexports::calloop::{Interest, LoopHandle, Mode, PostAction, RegistrationToken, generic::Generic},
};
use subline_ipc::{Action, Event, PerfCommand, Reply, Request, Response, SCHEMA_VERSION};

use crate::state::{State, Subline, window_id};

/// Lines a client may fall behind by, past what its socket holds, before it is let go.
const BEHIND: usize = 64;

pub struct IpcServer {
    pub path: PathBuf,
    handle: LoopHandle<'static, State>,
    subscribers: Vec<Rc<RefCell<Conn>>>,
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl IpcServer {
    pub fn start(handle: &LoopHandle<'static, State>, wayland_socket: &str) -> std::io::Result<Self> {
        let dir = subline_ipc::socket_dir();
        // Sockets left by sessions that were killed: the pid in the name is gone.
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if let Some(name) = subline_ipc::SocketName::parse(&entry.file_name().to_string_lossy())
                && !std::path::Path::new("/proc").join(name.pid.to_string()).exists()
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let name = subline_ipc::SocketName { wayland: wayland_socket.to_owned(), pid: std::process::id() }.file_name();
        let path = dir.join(&name);
        // Bound under another name and renamed once listening: whoever sees the name can connect.
        let bound = dir.join(format!(".{name}"));
        let _ = std::fs::remove_file(&bound);
        let listener = UnixListener::bind(&bound)?;
        std::fs::rename(&bound, &path)?;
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

        Ok(Self { path, handle: handle.clone(), subscribers: Vec::new() })
    }

    pub fn broadcast(&mut self, event: &Event) {
        let mut line = serde_json::to_vec(event).unwrap();
        line.push(b'\n');
        let handle = &self.handle;
        self.subscribers.retain(|conn| send(handle, conn, line.clone()));
    }
}

/// Lines waiting for a client to read them, written as its socket takes them.
#[derive(Default)]
struct Outbox {
    lines: VecDeque<Vec<u8>>,
    /// Of the first line.
    written: usize,
}

impl Outbox {
    /// Writes as much as the socket takes without waiting.
    fn flush(&mut self, mut to: impl Write) -> io::Result<()> {
        while let Some(line) = self.lines.front() {
            match to.write(&line[self.written..]) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.written += n;
                    if self.written == line.len() {
                        self.lines.pop_front();
                        self.written = 0;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Queues `line` and writes what it can; an error when the client is gone or too far behind.
    fn send(&mut self, to: impl Write, line: Vec<u8>) -> io::Result<()> {
        self.lines.push_back(line);
        self.flush(to)?;
        if self.lines.len() > BEHIND {
            return Err(io::Error::other("the client does not read"));
        }
        Ok(())
    }
}

struct Conn {
    stream: UnixStream,
    outbox: Outbox,
    /// Waiting for the socket to take more.
    writer: Option<RegistrationToken>,
    gone: bool,
}

impl Conn {
    fn new(stream: &UnixStream) -> io::Result<Rc<RefCell<Self>>> {
        Ok(Rc::new(RefCell::new(Self { stream: stream.try_clone()?, outbox: Outbox::default(), writer: None, gone: false })))
    }

    fn end(&mut self) {
        self.gone = true;
        self.outbox = Outbox::default();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Sends a line without waiting on the client; false once the client is let go.
fn send<D: 'static>(handle: &LoopHandle<'static, D>, conn: &Rc<RefCell<Conn>>, line: Vec<u8>) -> bool {
    let mut c = conn.borrow_mut();
    if c.gone {
        return false;
    }
    let Conn { stream, outbox, .. } = &mut *c;
    if let Err(err) = outbox.send(&*stream, line) {
        tracing::debug!(%err, "ipc client let go");
        if let Some(token) = c.writer.take() {
            handle.remove(token);
        }
        c.end();
        return false;
    }
    if !c.outbox.lines.is_empty() && c.writer.is_none() {
        let Ok(fd) = c.stream.try_clone() else {
            c.end();
            return false;
        };
        let weak = Rc::downgrade(conn);
        let token = handle.insert_source(Generic::new(fd, Interest::WRITE, Mode::Level), move |_, _, _| {
            let Some(conn) = weak.upgrade() else { return Ok(PostAction::Remove) };
            let mut c = conn.borrow_mut();
            let Conn { stream, outbox, .. } = &mut *c;
            let result = outbox.flush(&*stream);
            if result.is_ok() && !c.outbox.lines.is_empty() {
                return Ok(PostAction::Continue);
            }
            c.writer = None;
            if result.is_err() {
                c.end();
            }
            Ok(PostAction::Remove)
        });
        match token {
            Ok(token) => c.writer = Some(token),
            Err(_) => {
                c.end();
                return false;
            }
        }
    }
    true
}

fn accept(handle: &LoopHandle<'static, State>, stream: UnixStream) {
    let conn = match stream.set_nonblocking(true).and_then(|()| Conn::new(&stream)) {
        Ok(conn) => conn,
        Err(e) => return tracing::warn!(%e, "ipc client"),
    };
    let writer = handle.clone();
    let mut buf = Vec::new();
    let who = Rc::as_ptr(&conn) as usize;
    let result = handle.insert_source(Generic::new(stream, Interest::READ, Mode::Level), move |_, stream, state| {
        let mut chunk = [0; 4096];
        let n = match (&**stream).read(&mut chunk) {
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => return Ok(PostAction::Continue),
            Ok(0) | Err(_) => {
                state.chooser_gone(who);
                return Ok(PostAction::Remove);
            }
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        while let Some(end) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=end).collect();
            let reply: Reply = match serde_json::from_slice::<Request>(&line) {
                Ok(Request::EventStream) => {
                    if let Some(ipc) = &mut state.ipc {
                        ipc.subscribers.push(conn.clone());
                    }
                    Ok(Response::Handled)
                }
                // Answered once the person picks.
                Ok(Request::ChooseShare { displays, windows }) => {
                    let (writer, conn) = (writer.clone(), conn.clone());
                    let answer = Box::new(move |target| {
                        let mut out = serde_json::to_vec(&Reply::Ok(Response::Chosen(target))).unwrap();
                        out.push(b'\n');
                        send(&writer, &conn, out);
                    });
                    match state.chooser_open(displays, windows, answer, who) {
                        Ok(()) => continue,
                        Err(e) => Err(e),
                    }
                }
                Ok(Request::PickColor) => {
                    let (writer, conn) = (writer.clone(), conn.clone());
                    let answer = Box::new(move |color| {
                        let mut out = serde_json::to_vec(&Reply::Ok(Response::Color(color))).unwrap();
                        out.push(b'\n');
                        send(&writer, &conn, out);
                    });
                    match state.picker_open(Some(answer)) {
                        Ok(()) => continue,
                        Err(e) => Err(e),
                    }
                }
                Ok(request) => state.handle_request(request),
                Err(e) => Err(format!("bad request: {e}")),
            };
            let mut out = serde_json::to_vec(&reply).unwrap();
            out.push(b'\n');
            if !send(&writer, &conn, out) {
                return Ok(PostAction::Remove);
            }
        }
        Ok(PostAction::Continue)
    });
    if let Err(e) = result {
        tracing::warn!(error = %e.error, "ipc client source");
    }
}

impl State {
    /// Requests the backend carries out; the rest are the shell's.
    fn handle_request(&mut self, request: Request) -> Reply {
        match request {
            Request::OutputAdd { size, scale } => {
                self.request_redraw();
                self.headless_add(size, scale).map(|()| Response::Outputs(self.outputs_state()))
            }
            Request::OutputRemove { name } => {
                self.request_redraw();
                self.headless_remove(&name).map(|()| Response::Outputs(self.outputs_state()))
            }
            Request::OutputSet(changes) => {
                self.request_redraw();
                self.outputs_set(&changes, false).map(|()| Response::Outputs(self.outputs_state()))
            }
            // Drawn by the backend's renderer, as the screen is: windows' dmabufs show too.
            Request::Screenshot { path, output, shown } => {
                self.request_redraw();
                let output = match output {
                    Some(name) => self.displays.named(&name).ok_or_else(|| format!("no display {name}"))?,
                    None => self.main_output().ok_or("no output")?.clone(),
                };
                let State { backend, sub } = self;
                match shown {
                    true => backend.shown(&output, &path),
                    false => backend.shot(sub, &crate::screenshot::Shot::Display(output)).and_then(|(rgba, size)| crate::screenshot::save_png(&path, &rgba, size)),
                }
                .map(|()| Response::Handled)
            }
            Request::Shot { target, path } => {
                self.request_redraw();
                let shot = self.sub.shot_target(&target)?;
                let path = path.unwrap_or_else(crate::screenshot::screenshot_path);
                let State { backend, sub } = self;
                let (rgba, size) = backend.shot(sub, &shot)?;
                crate::screenshot::save_png(&path, &rgba, size)?;
                Ok(Response::Shot { path, size: [size.0, size.1] })
            }
            request => self.sub.handle_request(request),
        }
    }
}

/// What a request does: a question changes nothing on screen (a bar polling the state keeps
/// no display drawing); the shell is not worked from outside past a lock, its input goes to the
/// lock surfaces. Every request is named here, so a new one is sorted when it is added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Question,
    Shell,
    Other,
}

fn kind(request: &Request) -> Kind {
    match request {
        Request::Version { .. } | Request::State { .. } | Request::Bindings { .. } | Request::EventStream { .. }
        | Request::Outputs { .. } | Request::Inputs { .. } | Request::HomeApps { .. } | Request::HomeMenu { .. }
        | Request::HomeFound { .. } | Request::AppShortcuts { .. } | Request::Shaders { .. }
        | Request::ClipboardList { .. } => Kind::Question,
        Request::Perf(PerfCommand::Status | PerfCommand::Dump { .. }) => Kind::Question,
        Request::Action(Action::Lock | Action::Suspend) => Kind::Other,
        Request::Action(_) | Request::Workspace { .. } | Request::Grid { .. } | Request::SendToGrid { .. } => Kind::Shell,
        Request::Perf(_) | Request::Screenshot { .. } | Request::Shot { .. } | Request::Replay { .. }
        | Request::OutputAdd { .. } | Request::OutputRemove { .. } | Request::OutputSet { .. }
        | Request::InputPad { .. } | Request::PointerMotion { .. } | Request::PointerButton { .. }
        | Request::PointerAxis { .. } | Request::DeviceKey { .. } | Request::Key { .. } | Request::KeyTap { .. }
        | Request::Sensor { .. } | Request::Light { .. } | Request::Touchpad { .. } | Request::Switch { .. }
        | Request::ScreenPower { .. } | Request::Power { .. } | Request::CloseWindow { .. }
        | Request::FocusWindow { .. } | Request::Restart { .. } | Request::RestartInto { .. }
        | Request::ChooseShare { .. } | Request::PickColor { .. } | Request::Tutorial { .. }
        | Request::AppShortcutRemove { .. } | Request::ClipboardClear { .. } | Request::ClipboardPick { .. } => Kind::Other,
    }
}

impl Subline {
    fn handle_request(&mut self, request: Request) -> Reply {
        let kind = kind(&request);
        if kind != Kind::Question {
            self.request_redraw();
        }
        if self.lock.locked && kind == Kind::Shell {
            return Err("the session is locked".into());
        }
        match request {
            Request::Version => Ok(Response::Version {
                schema: SCHEMA_VERSION,
                compositor: env!("CARGO_PKG_VERSION").into(),
                protocols: crate::protocols::GLOBALS.iter().copied().chain(self.caps.dmabuf.then_some("zwp_linux_dmabuf_v1")).map(str::to_owned).collect(),
            }),
            Request::State => {
                let mut state = self.shell_state();
                // Out on the input pad, control center is told from there: the keyboard is elsewhere.
                state.control = match self.input_pad_display() {
                    Some(pad) if self.displays.list[pad].desk.shell.panel.is_open(crate::panel::PanelKind::ControlCenter) => self.with_display_at(pad, |s| s.cc_state()),
                    _ => self.cc_state(),
                };
                state.tutorial = self.tour_state();
                state.tray = self.tray_state();
                state.panel_tabs = self.panel_tabs_state();
                state.clipboard = self.clipboard_state();
                Ok(Response::State(state))
            }
            Request::Bindings => Ok(Response::Bindings(
                self.keys.bindings.iter().map(|b| subline_ipc::KeyBinding { combo: b.combo.clone(), action: b.action.clone() }).collect(),
            )),
            Request::Action(action) => {
                self.perform(action);
                Ok(Response::Handled)
            }
            Request::Workspace(0) => Err("workspaces count from 1".into()),
            Request::Workspace(n) => {
                self.perform_bound(crate::action::Bound::Cell(n));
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
            Request::Outputs => Ok(Response::Outputs(self.outputs_state())),
            Request::AppShortcuts => Ok(Response::AppShortcuts(self.app_shortcuts_state())),
            Request::Shaders => Ok(Response::Shaders(self.shader_states())),
            Request::AppShortcutRemove { app_id, id } => self.app_shortcut_remove(&app_id, &id).map(|()| Response::Handled),
            Request::ClipboardList => Ok(Response::Clipboard(self.clipboard_list())),
            Request::ClipboardClear => {
                self.clipboard_clear();
                Ok(Response::Handled)
            }
            Request::ClipboardPick(n) => self.clipboard_pick(n).map(|()| Response::Handled),
            Request::OutputAdd { .. } | Request::OutputRemove { .. } | Request::OutputSet(_) | Request::Screenshot { .. } | Request::Shot { .. } => unreachable!("the backend's"),
            Request::ChooseShare { .. } | Request::PickColor => unreachable!("answered later"),
            Request::Tutorial(command) => {
                match command {
                    subline_ipc::TutorialCommand::Start(None) => self.tour_start(),
                    subline_ipc::TutorialCommand::Start(Some(id)) => {
                        let (chapter, step) = subline_tutorial::place(&id).ok_or_else(|| format!("no chapter or step {id}"))?;
                        self.tour_start_at(chapter, step);
                    }
                    subline_ipc::TutorialCommand::Next => self.tour_next(),
                    subline_ipc::TutorialCommand::Stop => self.tour_stop(),
                }
                Ok(Response::Handled)
            }
            Request::InputPad(on) => {
                self.input_pad_set(on);
                Ok(Response::Handled)
            }
            Request::PointerMotion { dx, dy } => {
                let time = smithay::backend::input::InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
                self.power_input();
                self.pointer_by((dx, dy).into(), (dx, dy).into(), time);
                Ok(Response::Handled)
            }
            Request::PointerButton { pressed, secondary } => {
                let time = smithay::backend::input::InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
                let state = if pressed { smithay::backend::input::ButtonState::Pressed } else { smithay::backend::input::ButtonState::Released };
                self.pointer_button(if secondary { 0x111 } else { 0x110 }, state, time);
                Ok(Response::Handled)
            }
            Request::PointerAxis { dx, dy } => {
                use smithay::backend::input::{Axis, AxisSource};
                let time = smithay::backend::input::InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
                let mut frame = smithay::input::pointer::AxisFrame::new(time).source(AxisSource::Wheel);
                let factor = crate::input::scroll_factor(&self.settings, AxisSource::Wheel);
                let (dx, dy) = (dx * factor, dy * factor);
                for (axis, amount) in [(Axis::Horizontal, dx), (Axis::Vertical, dy)] {
                    if amount != 0.0 {
                        frame = frame.value(axis, amount);
                    }
                }
                self.pointer_axis(frame, (dx, dy).into());
                Ok(Response::Handled)
            }
            Request::DeviceKey { code } => {
                if !self.device_key(code, true) {
                    return Err(format!("{code} is no device button"));
                }
                self.device_key(code, false);
                Ok(Response::Handled)
            }
            Request::Key { code, .. } | Request::KeyTap { code } => {
                use smithay::backend::input::KeyState;
                let time = smithay::backend::input::InputTime::from_micros(self.start_time.elapsed().as_micros() as u64);
                let states: &[KeyState] = match request {
                    Request::Key { pressed: true, .. } => &[KeyState::Pressed],
                    Request::Key { .. } => &[KeyState::Released],
                    _ => &[KeyState::Pressed, KeyState::Released],
                };
                for &state in states {
                    self.key_input((code + 8).into(), state, time, true);
                }
                Ok(Response::Handled)
            }
            Request::Sensor(name) => {
                let rotation = crate::rotation::Rotation::from_sensor(&name).ok_or_else(|| format!("{name} is no orientation: normal, left-up, bottom-up or right-up"))?;
                self.sensor_rotation(rotation);
                Ok(Response::Handled)
            }
            Request::Light(lux) => {
                self.brightness_light(lux);
                Ok(Response::Handled)
            }
            Request::Touchpad { gesture, time_us } => {
                let time = time_us.unwrap_or_else(|| self.start_time.elapsed().as_micros() as u64);
                self.power_input();
                self.pad_gesture(smithay::backend::input::InputTime::from_micros(time), gesture);
                Ok(Response::Handled)
            }
            Request::Switch { switch, on } => {
                self.switch_set(switch, on);
                Ok(Response::Handled)
            }
            Request::ScreenPower(on) => {
                self.power_event(subline_power::Event::Screen(on));
                Ok(Response::Handled)
            }
            Request::Power(_) if !self.caps.simulated => Err("power hooks are headless only".into()),
            Request::Power(hook) => {
                self.power_hook(hook);
                Ok(Response::Handled)
            }
            Request::Inputs => Ok(Response::Inputs(self.inputs_state())),
            Request::HomeApps => Ok(Response::HomeApps(self.home_targets())),
            Request::HomeMenu => Ok(Response::HomeMenu(self.home_menu_targets())),
            Request::HomeFound => Ok(Response::HomeFound(self.home_found_targets())),
            Request::CloseWindow(id) => {
                let window = self.grids.windows().chain(self.pip.windows()).find(|w| window_id(w) == id).cloned().ok_or_else(|| format!("no window {id}"))?;
                window.toplevel().unwrap().send_close();
                Ok(Response::Handled)
            }
            Request::FocusWindow(id) => {
                let window = self.grids.windows().find(|w| window_id(w) == id).cloned().ok_or_else(|| format!("no window {id}"))?;
                self.go_to_window(&window);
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
            Request::Restart => {
                self.restart();
                Ok(Response::Handled)
            }
            Request::RestartInto { binary } => self.restart_into(&binary).map(|()| Response::Handled),
            Request::EventStream => unreachable!("handled by the connection"),
        }
    }

    pub fn shell_state(&self) -> subline_ipc::ShellState {
        let (notification_list, banner) = self.notes_state();
        subline_ipc::ShellState {
            workspaces: self
                .layout()
                .cells()
                .iter()
                .map(|ws| {
                    let tiles = self.layout().tile_rects(ws);
                    subline_ipc::Workspace {
                        columns: ws
                            .windows()
                            .iter()
                            .enumerate()
                            .map(|(i, w)| subline_ipc::Column {
                                window: ipc_window(w),
                                tile: tiles.get(i).map(|t| [t.x, t.y, t.w, t.h]),
                                fullscreen: self.is_fullscreen(w),
                            })
                            .collect(),
                        active_column: ws.active_tile(),
                        maximized: ws.maximized(),
                    }
                })
                .collect(),
            active_workspace: self.layout().active_cell(),
            grid: Some(self.layout().grid().into()),
            focused_window: self.layout().active_window().map(window_id),
            animating: self.is_animating(),
            view: self.desk().shell.view,
            whole: self.desk().shell.whole,
            dock: self.desk().shell.dock,
            dock_fade: (self.dock_fade(std::time::Instant::now()) * 1000.0).round() as u32,
            dock_up: (self.dock_up(std::time::Instant::now()) * 1000.0).round() as u32,
            control_center: self.desk().shell.panel.is_open(crate::panel::PanelKind::ControlCenter),
            notifications: self.desk().shell.panel.is_open(crate::panel::PanelKind::Notifications),
            osk: self.osk.is_up(),
            osk_hangul: self.osk_hangul(),
            osk_reveal: (self.osk.reveal(std::time::Instant::now()) * 1000.0).round() as u32,
            osk_menu: self.osk_menu_targets(),
            text_input: self.text_input_state(),
            notification_list,
            banner,
            home_bakes: self.home.bakes,
            empty: self.empty_state().map(str::to_owned),
            cover_bakes: self.desk().empty.bakes,
            osk_bakes: self.osk.baked.bakes,
            shape_bakes: self.paint.big_shape_bakes,
            grid_index: self.grid_at_hand(),
            grids: self.grids_state(),
            displays: self.displays_state(),
            panel_tab: self.desk().shell.panel.tab.name().to_owned(),
            panel_tabs: Vec::new(),
            monitor_watchers: self.providers.watching(crate::providers::Consumer::Monitor),
            media_player: self.providers.active_player().map(|p| p.player.clone()),
            calendar_month: self.desk().shell.panel.calendar_month(),
            calendar_day: self.desk().shell.panel.calendar_day(),
            calendar_events: self.providers.calendar.occurrences.len(),
            work_area: self.viewport().map_or([0; 4], |v| {
                let a = self.insets().area(v.size.w, v.size.h);
                [a.x, a.y, a.w, a.h]
            }),
            locked: self.lock.locked,
            power: self.power_state(),
            idle_ms: self.untouched_for().as_millis() as u64,
            screen_off: self.power.display_off,
            rotation_lock: self.rotation.lock,
            long_presses_waiting: crate::touch::LONG_PRESSES_WAITING.load(std::sync::atomic::Ordering::Relaxed),
            settings_reads: self.settings_reads,
            status: crate::status::Status::new(&self.providers, String::new(), (self.screencast.since().is_some(), !self.remote_pointers.is_empty()), Vec::new(), self.strip_clipboard()).names(),
            input_pad: self.input_pad_state(),
            strip_monitor: self.strip_readings().into_iter().map(|r| r.text).collect(),
            saving: self.saving(),
            glyph_bakes: self.paint.glyph_bakes,
            figure_bakes: self.paint.figure_bakes,
            switcher: self.switcher.state(std::time::Instant::now()).map(|(windows, picked, shown, pick)| subline_ipc::Switcher {
                windows: windows.into_iter().map(window_id).collect(),
                picked,
                shown: (shown * 1000.0).round() as u32,
                pick: (pick * 1000.0).round() as u32,
            }),
            osd: self.osd.showing(std::time::Instant::now()).map(|k| k.name().to_owned()),
            osd_shown: (self.osd.shown(std::time::Instant::now()) * 1000.0).round() as u32,
            osd_level: self.osd.level(std::time::Instant::now()).map(|l| (l * 1000.0).round() as u32),
            brightness: self.providers.brightness().map(|b| (b * 1000.0).round() as u32),
            color: self.color_state(),
            auto_brightness: self.brightness_state(),
            control: None,
            chooser: self.chooser_state(),
            capture: self.capture_mode_state(),
            picker: self.picker_state(),
            tutorial: None,
            tray: None,
            clipboard: None,
            attention: self.attention.iter().map(window_id).collect(),
            pip: self.pip_state(),
        }
    }

    pub fn emit(&mut self, event: Event) {
        if let Some(ipc) = &mut self.ipc {
            ipc.broadcast(&event);
        }
    }
}

pub fn ipc_window(window: &Window) -> subline_ipc::Window {
    subline_ipc::Window { id: window_id(window), app_id: crate::state::window_app_id(window), title: crate::state::window_title(window) }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use smithay::reexports::calloop::EventLoop;

    use super::*;

    #[test]
    fn a_client_that_never_reads_is_let_go_without_waiting() {
        let mut event_loop: EventLoop<()> = EventLoop::try_new().unwrap();
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let conn = Conn::new(&ours).unwrap();
        let line = vec![b'x'; 200];
        let start = Instant::now();
        let mut sent = 0;
        while send(&event_loop.handle(), &conn, line.clone()) {
            sent += 1;
            assert!(sent < 1_000_000, "never let go");
        }
        assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
        assert!(sent > BEHIND, "the socket holds some");
        assert!(!send(&event_loop.handle(), &conn, line.clone()), "stays gone");
        event_loop.dispatch(Some(Duration::ZERO), &mut ()).unwrap();
        drop(ours);
        theirs.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut got = Vec::new();
        theirs.read_to_end(&mut got).unwrap();
        assert!(got.len() >= (sent - BEHIND) * line.len(), "what the socket took, then the end");
    }

    #[test]
    fn a_slow_reader_gets_every_line_in_order() {
        let mut event_loop: EventLoop<()> = EventLoop::try_new().unwrap();
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_nonblocking(true).unwrap();
        let conn = Conn::new(&ours).unwrap();
        let reader = std::thread::spawn(move || {
            let mut lines = std::io::BufRead::lines(std::io::BufReader::new(theirs));
            let mut n = 0;
            while let Some(Ok(line)) = lines.next() {
                assert_eq!(line, format!("{n:0>4000}"));
                n += 1;
                if n % 100 == 0 {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            n
        });
        let total = 2000;
        for n in 0..total {
            assert!(send(&event_loop.handle(), &conn, format!("{n:0>4000}\n").into_bytes()), "line {n}");
            while conn.borrow().outbox.lines.len() > BEHIND / 2 {
                event_loop.dispatch(Some(Duration::from_millis(100)), &mut ()).unwrap();
            }
        }
        while conn.borrow().writer.is_some() {
            event_loop.dispatch(Some(Duration::from_millis(100)), &mut ()).unwrap();
        }
        assert!(conn.borrow().outbox.lines.is_empty());
        drop(conn);
        drop(ours);
        assert_eq!(reader.join().unwrap(), total);
    }
}
