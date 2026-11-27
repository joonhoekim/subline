//! `subline-check live`: checks a running subline from outside, as an agent would after
//! installing it. The quiet phase only reads; the driving phase touches, types, turns, blanks,
//! switches VTs and locks. A session found locked is unlocked through logind for the driving and
//! locked again after.

mod drive;
mod image;
mod quiet;
mod report;
mod server;

use std::{
    fs,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use subline_ipc::{
    Event, OutputInfo, PerfCommand, PerfStatus, Request, Response, ShellState, Socket,
};

use report::{Done, Report, Status, Step};
use server::Server;

use crate::{gestures::Screen, inject::Ready};

pub const USAGE: &str = "usage: subline-check live [--intrusive] [--out DIR] [--via uinput|replay] [--only a,b] [--skip a,b] [--vt N]
  checks the subline session whose socket is $SUBLINE_SOCKET (else the newest in $XDG_RUNTIME_DIR)
  and writes report.md, report.json and screenshots to DIR (default ~/subline-checks/<time>)
  --intrusive  also drive it, at once; locked, it is unlocked through logind (loginctl
               unlock-session) and locked again at the end. --force is the same
  --via replay feeds touches through IPC replay instead of uinput (a headless subline has no libinput)
  --isolated   makes the uinput devices on the check seat: for a subline on that seat (tools/drm-check.sh)
  intrusive steps: inject home search launch mpv media swipe overview dock panel control-center
                   pinch long-press traces rotation screen-power vt lock";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Via {
    Uinput,
    Replay,
}

pub struct Live {
    socket: PathBuf,
    pid: Option<u32>,
    out: PathBuf,
    report: Report,
    events: Arc<Mutex<Vec<Event>>>,
    via: Via,
    server: Option<Server>,
    hooks: bool,
    shots: Vec<String>,
    shot_n: usize,
    trace_n: usize,
    opened: Vec<u64>,
    children: Vec<Child>,
    vt: Option<u32>,
    isolated: bool,
    only: Vec<String>,
    skip: Vec<String>,
    initial: Option<ShellState>,
    initial_transform: String,
    perf_was_on: bool,
    /// The key that switched the built-in composition to Latin for the driving, to switch it back.
    hangul_key: Option<&'static str>,
    /// It was pressed in home's search: an input method of its own has the keys elsewhere.
    hangul_in_search: bool,
    /// The logind session found locked and unlocked for the driving, to lock again after.
    relock: Option<String>,
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (mut intrusive, mut out, mut via, mut only, mut skip, mut vt) =
        (false, None, Via::Uinput, Vec::new(), Vec::new(), None);
    let mut isolated = false;
    let mut args = args.iter();
    let list = |s: Option<&String>| -> Result<Vec<String>, &str> {
        Ok(s.ok_or(USAGE)?.split(',').map(str::to_owned).collect())
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--intrusive" => intrusive = true,
            // Once it waited for the owner to leave the device alone; now it never does.
            "--force" => {}
            "--out" => out = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            "--via" => {
                via = match args.next().map(String::as_str) {
                    Some("uinput") => Via::Uinput,
                    Some("replay") => Via::Replay,
                    _ => return Err(USAGE.into()),
                }
            }
            "--only" => only = list(args.next())?,
            "--skip" => skip = list(args.next())?,
            "--vt" => vt = Some(args.next().and_then(|s| s.parse().ok()).ok_or(USAGE)?),
            "--isolated" => isolated = true,
            _ => return Err(USAGE.into()),
        }
    }
    let socket = match std::env::var_os(subline_ipc::SOCKET_ENV) {
        Some(path) => PathBuf::from(path),
        None => subline_ipc::newest_socket()
            .map_err(|_| "no live subline socket in $XDG_RUNTIME_DIR")?,
    };
    let name =
        subline_ipc::SocketName::parse(&socket.file_name().unwrap_or_default().to_string_lossy());
    let wayland = name.as_ref().map(|n| n.wayland.clone()).unwrap_or_default();
    let pid = name.map(|n| n.pid);
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|w| w.is_empty())
        || std::env::var_os(subline_ipc::SOCKET_ENV).is_none()
    {
        // Safety: nothing else runs yet.
        unsafe { std::env::set_var("WAYLAND_DISPLAY", &wayland) };
    }
    let started = stamp();
    let out = out.unwrap_or_else(|| home().join("subline-checks").join(&started));
    fs::create_dir_all(out.join("traces"))?;
    let mut live = Live {
        socket: socket.clone(),
        pid,
        out: out.clone(),
        report: Report {
            started,
            socket: socket.display().to_string(),
            wayland: std::env::var("WAYLAND_DISPLAY").unwrap_or_default(),
            compositor_pid: pid,
            via: if via == Via::Uinput {
                "uinput".into()
            } else {
                "replay".into()
            },
            intrusive: "not asked".into(),
            ..Default::default()
        },
        events: Arc::new(Mutex::new(Vec::new())),
        via,
        server: None,
        hooks: false,
        shots: Vec::new(),
        shot_n: 0,
        trace_n: 0,
        opened: Vec::new(),
        children: Vec::new(),
        vt,
        only,
        skip,
        initial: None,
        initial_transform: "normal".into(),
        perf_was_on: false,
        hangul_key: None,
        hangul_in_search: false,
        isolated,
        relock: None,
    };
    live.listen();
    live.hooks = live
        .raw(&Request::State)
        .is_ok_and(|r| r.pointer("/Ok/state/idle_ms").is_some());
    live.quiet();
    if intrusive {
        live.driving();
    }
    live.write();
    let failed = live
        .report
        .checks
        .iter()
        .filter(|c| c.status == Status::Fail)
        .count();
    println!(
        "{} checks, {failed} failed; report in {}",
        live.report.checks.len(),
        out.join("report.md").display()
    );
    if failed > 0 {
        std::process::exit(1);
    }
    Ok(())
}
impl Live {
    fn listen(&mut self) {
        let Ok(mut socket) = Socket::connect_to(&self.socket) else {
            return;
        };
        if !matches!(
            socket.send(&Request::EventStream),
            Ok(Ok(Response::Handled))
        ) {
            return;
        }
        let events = self.events.clone();
        std::thread::spawn(move || {
            while let Ok(event) = socket.read_event() {
                events.lock().unwrap().push(event);
            }
        });
    }

    fn mark(&self) -> usize {
        self.events.lock().unwrap().len()
    }

    fn event_since(
        &self,
        mark: usize,
        timeout: Duration,
        mut pred: impl FnMut(&Event) -> bool,
    ) -> Option<Event> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(e) = self.events.lock().unwrap()[mark..].iter().find(|e| pred(e)) {
                return Some(e.clone());
            }
            if Instant::now() > deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn send(&self, request: &Request) -> Result<Response, String> {
        Socket::connect_to(&self.socket)
            .and_then(|mut s| s.send(request))
            .map_err(|e| format!("ipc: {e}"))?
    }

    /// The reply as JSON, to tell a field the compositor sent from one the client defaulted.
    fn raw(&self, request: &Request) -> Result<serde_json::Value, String> {
        Socket::connect_to(&self.socket)
            .and_then(|mut s| s.send_raw(request))
            .map_err(|e| format!("ipc: {e}"))
    }

    fn state(&self) -> Result<ShellState, String> {
        match self.send(&Request::State)? {
            Response::State(s) => Ok(s),
            other => Err(format!("unexpected {other:?}")),
        }
    }

    fn outputs(&self) -> Result<Vec<OutputInfo>, String> {
        match self.send(&Request::Outputs)? {
            Response::Outputs(o) => Ok(o.outputs),
            other => Err(format!("unexpected {other:?}")),
        }
    }

    fn perf(&self, command: PerfCommand) -> Result<PerfStatus, String> {
        match self.send(&Request::Perf(command))? {
            Response::Perf(p) => Ok(p),
            other => Err(format!("unexpected {other:?}")),
        }
    }

    fn until<T>(
        &self,
        what: &str,
        timeout: Duration,
        mut f: impl FnMut(&Self) -> Option<T>,
    ) -> Result<T, String> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(v) = f(self) {
                return Ok(v);
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "timed out after {:.1} s waiting for {what}",
                    timeout.as_secs_f64()
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn settle(&self) {
        let _ = self.until("animations to settle", Duration::from_secs(5), |s| {
            s.state().ok().filter(|st| !st.animating)
        });
    }

    fn panel(&self) -> Result<OutputInfo, String> {
        let outputs = self.outputs()?;
        outputs
            .iter()
            .find(|o| o.builtin && o.enabled)
            .or(outputs.iter().find(|o| o.enabled))
            .cloned()
            .ok_or_else(|| "no display on".into())
    }

    fn screen(&self) -> Result<Screen, String> {
        let p = self.panel()?;
        Ok(Screen::new(p.logical, p.size_mm, &p.transform))
    }

    fn shot(&mut self, label: &str) {
        let Ok(outputs) = self.outputs() else { return };
        for o in outputs.iter().filter(|o| o.enabled) {
            self.shot_n += 1;
            let name = format!("{:03}-{label}-{}.png", self.shot_n, o.name);
            let path = self.out.join(&name);
            if self
                .send(&Request::Screenshot {
                    path: path.clone(),
                    output: Some(o.name.clone()),
                    rendition: subline_ipc::Rendition::Clean { cursor: true },
                })
                .is_ok()
            {
                self.shots.push(name);
            }
        }
    }

    fn step(&mut self, phase: &str, name: &str, f: fn(&mut Self) -> Step) -> bool {
        if (!self.only.is_empty() && !self.only.iter().any(|o| o == name))
            || self.skip.iter().any(|s| s == name)
        {
            return true;
        }
        let started = Instant::now();
        let result = f(self);
        self.record(phase, name, started, result)
    }

    // The quiet phase: reading only.

    fn quiet(&mut self) {
        self.step("quiet", "version", Self::q_version);
        self.step("quiet", "state", Self::q_state);
        self.step("quiet", "outputs", Self::q_outputs);
        self.step("quiet", "inputs", Self::q_inputs);
        self.step("quiet", "screenshots", Self::q_screenshots);
        self.step("quiet", "grim", Self::q_grim);
        self.step("quiet", "toplevels", Self::q_toplevels);
        self.step("quiet", "swayidle", Self::q_swayidle);
        self.step("quiet", "clipboard", Self::q_clipboard);
        self.step("quiet", "session", Self::q_session);
        self.step("quiet", "journal", Self::q_journal);
        self.step("quiet", "idle-perf", Self::q_idle_perf);
    }

    // The driving phase.

    fn driving(&mut self) {
        let started = Instant::now();
        let gate = self.gate();
        let allowed = gate.is_ok();
        self.report.intrusive = match &gate {
            Ok(why) => format!("ran: {why}"),
            Err(why) => format!("not run: {why}"),
        };
        self.record("drive", "gate", started, gate.map(Done::Pass));
        if !allowed {
            return;
        }
        if self.step("drive", "prepare", Self::d_prepare)
            && self.step("drive", "inject", Self::d_inject)
        {
            self.step("drive", "home", Self::d_home);
            self.step("drive", "search", Self::d_search);
            self.step("drive", "launch", Self::d_launch);
            self.step("drive", "mpv", Self::d_mpv);
            self.step("drive", "media", Self::d_media);
            self.step("drive", "swipe", Self::d_swipe);
            self.step("drive", "overview", Self::d_overview);
            self.step("drive", "dock", Self::d_dock);
            self.step("drive", "panel", Self::d_panel);
            self.step("drive", "control-center", Self::d_control_center);
            self.step("drive", "pinch", Self::d_pinch);
            self.step("drive", "long-press", Self::d_long_press);
            self.step("drive", "traces", Self::d_traces);
            self.step("drive", "rotation", Self::d_rotation);
            self.step("drive", "screen-power", Self::d_screen_power);
            self.step("drive", "vt", Self::d_vt);
            self.step("drive", "lock", Self::d_lock);
            self.step("drive", "perf", Self::d_perf);
        }
        let only = std::mem::take(&mut self.only);
        self.step("drive", "restore", Self::d_restore);
        self.step("drive", "relock", Self::d_relock);
        self.only = only;
    }
}

/// For `inject`: the built-in display as the running subline sees it.
pub fn panel_screen() -> Option<Screen> {
    let Ok(Ok(Response::Outputs(o))) = Socket::connect().ok()?.send(&Request::Outputs) else {
        return None;
    };
    let p = o
        .outputs
        .iter()
        .find(|o| o.builtin && o.enabled)
        .or(o.outputs.first())?;
    Some(Screen::new(p.logical, p.size_mm, &p.transform))
}

/// For `inject`: waits until the running subline lists the devices, if it can say.
pub fn wait_for_inputs(ready: &Ready, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match Socket::connect().and_then(|mut s| s.send(&Request::Inputs)) {
            Ok(Ok(Response::Inputs(devices)))
                if devices.iter().any(|d| d.name == ready.touch)
                    && devices.iter().any(|d| d.name == ready.keyboard) =>
            {
                return;
            }
            Ok(Ok(Response::Inputs(_))) => {}
            // An older subline or none: give libinput a moment.
            _ => {
                std::thread::sleep(Duration::from_secs(1));
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn state_home() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local/state"))
}

fn stamp() -> String {
    output("date", &["+%Y%m%d-%H%M%S"])
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| "now".into())
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn have(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(program).is_file()))
}
