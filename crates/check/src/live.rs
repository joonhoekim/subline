//! `subline-check live`: checks a running subline from outside, as an agent would after
//! installing it. The quiet phase only reads; the driving phase touches, types, turns, blanks,
//! switches VTs and locks. A session found locked is unlocked through logind for the driving and
//! locked again after.

use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use subline_gesture::Trace;
use subline_ipc::{
    Action, EdgeKind, EdgeOutcome, Event, OutputInfo, PerfCommand, PerfStatus, Request, Response,
    ShellState, Socket, View,
};

use crate::{
    gestures::{self as g, Edge, Screen},
    inject::{Command as Inject, Ready},
};

pub const USAGE: &str = "usage: subline-check live [--intrusive] [--out DIR] [--via uinput|replay] [--only a,b] [--skip a,b] [--vt N]
  checks the subline session whose socket is $SUBLINE_SOCKET (else the newest in $XDG_RUNTIME_DIR)
  and writes report.md, report.json and screenshots to DIR (default ~/subline-checks/<time>)
  --intrusive  also drive it, at once; locked, it is unlocked through logind (loginctl
               unlock-session) and locked again at the end. --force is the same
  --via replay feeds touches through IPC replay instead of uinput (a headless subline has no libinput)
  --isolated   makes the uinput devices on the check seat: for a subline on that seat (tools/drm-check.sh)
  intrusive steps: inject home search launch mpv media swipe overview dock panel control-center
                   pinch long-press traces rotation screen-power vt lock";

/// Globals a desktop session's clients rely on.
const REQUIRED: [&str; 7] = [
    "ext_session_lock_manager_v1",
    "zwlr_screencopy_manager_v1",
    "ext_idle_notifier_v1",
    "zwlr_foreign_toplevel_manager_v1",
    "zwlr_data_control_manager_v1",
    "zwlr_layer_shell_v1",
    "zwp_input_method_manager_v2",
];
/// Quiet compositor [잠정]: CPU while nothing happens, and frames in the 10 s idle window.
const IDLE_SECONDS: u64 = 10;
const IDLE_CPU_MAX: f64 = 5.0;
const IDLE_FRAMES_MAX: u64 = 30;
/// Mean difference per channel between grim's capture and subline's own screenshot [잠정].
const GRIM_DIFF_MAX: f64 = 8.0;
/// Apps a check may open from home, the first one installed.
const HOME_APPS: [&str; 5] = [
    "org.gnome.Calculator",
    "org.gnome.clocks",
    "org.gnome.Characters",
    "org.gnome.font-viewer",
    "test.check",
];
const TRACES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../traces");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Skip,
    Info,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub phase: String,
    pub name: String,
    pub status: Status,
    pub detail: String,
    pub shots: Vec<String>,
    pub seconds: f64,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    pub started: String,
    pub socket: String,
    pub wayland: String,
    pub compositor_pid: Option<u32>,
    pub via: String,
    pub intrusive: String,
    pub checks: Vec<Check>,
    pub facts: BTreeMap<String, serde_json::Value>,
}

enum Done {
    Pass(String),
    Skip(String),
    Info(String),
}
type Step = Result<Done, String>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Via {
    Uinput,
    Replay,
}

/// `subline-check inject serve`, as root when /dev/uinput is root's.
struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    ready: Ready,
}

impl Server {
    fn start(isolated: bool) -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let writable = fs::OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .is_ok();
        let mut command = if writable {
            Command::new(&exe)
        } else {
            let mut sudo = Command::new("sudo");
            sudo.arg("-n").arg(&exe);
            sudo
        };
        command.arg("inject");
        if isolated {
            command.arg("--isolated");
        }
        command
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().map_err(|e| format!("injector: {e}"))?;
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).map_err(|e| e.to_string())?;
        let ready: Ready = serde_json::from_str(&line).map_err(|_| format!("injector did not start (no /dev/uinput access? run tools/check/install.sh): {line:?}"))?;
        Ok(Self {
            child,
            stdin,
            stdout,
            ready,
        })
    }

    fn send(&mut self, command: &Inject) -> Result<(), String> {
        writeln!(self.stdin, "{}", serde_json::to_string(command).unwrap())
            .map_err(|e| e.to_string())?;
        let mut line = String::new();
        self.stdout
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        match line.trim() {
            "ok" => Ok(()),
            other => Err(other.to_owned()),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Closing stdin ends it; it removes its devices on the way out.
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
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
                    shown: false,
                })
                .is_ok()
            {
                self.shots.push(name);
            }
        }
    }

    fn record(&mut self, phase: &str, name: &str, started: Instant, result: Step) -> bool {
        let (status, detail) = match result {
            Ok(Done::Pass(d)) => (Status::Pass, d),
            Ok(Done::Skip(d)) => (Status::Skip, d),
            Ok(Done::Info(d)) => (Status::Info, d),
            Err(d) => (Status::Fail, d),
        };
        let mark = match status {
            Status::Pass => "pass",
            Status::Fail => "FAIL",
            Status::Skip => "skip",
            Status::Info => "info",
        };
        println!("{mark:>4}  {phase}/{name}: {detail}");
        self.report.checks.push(Check {
            phase: phase.into(),
            name: name.into(),
            status,
            detail,
            shots: std::mem::take(&mut self.shots),
            seconds: started.elapsed().as_secs_f64(),
        });
        self.write();
        status != Status::Fail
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

    fn fact(&mut self, key: &str, value: impl Serialize) {
        if let Ok(v) = serde_json::to_value(value) {
            self.report.facts.insert(key.into(), v);
        }
    }

    fn save(&self, name: &str, value: &impl Serialize) {
        if let Ok(s) = serde_json::to_string_pretty(value) {
            let _ = fs::write(self.out.join(name), s);
        }
    }

    fn write(&self) {
        self.save("report.json", &self.report);
        let mut md = format!(
            "# subline live check {}\n\n- socket: `{}` (pid {:?}), WAYLAND_DISPLAY={}\n- input: {}\n- driving phase: {}\n\n| phase | check | status | detail | screenshots |\n| --- | --- | --- | --- | --- |\n",
            self.report.started,
            self.report.socket,
            self.report.compositor_pid,
            self.report.wayland,
            self.report.via,
            self.report.intrusive
        );
        for c in &self.report.checks {
            let shots: Vec<String> = c.shots.iter().map(|s| format!("[{s}]({s})")).collect();
            md.push_str(&format!(
                "| {} | {} | {:?} | {} | {} |\n",
                c.phase,
                c.name,
                c.status,
                c.detail.replace('|', "\\|").replace('\n', "<br>"),
                shots.join(" ")
            ));
        }
        let failed: Vec<&Check> = self
            .report
            .checks
            .iter()
            .filter(|c| c.status == Status::Fail)
            .collect();
        md.push_str(&format!(
            "\n{} checks, {} failed.\n",
            self.report.checks.len(),
            failed.len()
        ));
        let _ = fs::write(self.out.join("report.md"), md);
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

    fn q_version(&mut self) -> Step {
        let Response::Version {
            schema,
            compositor,
            protocols,
        } = self.send(&Request::Version)?
        else {
            return Err("no version".into());
        };
        self.fact("protocols", &protocols);
        self.fact("compositor", &compositor);
        if schema != subline_ipc::SCHEMA_VERSION {
            return Err(format!(
                "schema {schema}, this check speaks {}",
                subline_ipc::SCHEMA_VERSION
            ));
        }
        let missing: Vec<&str> = REQUIRED
            .iter()
            .copied()
            .filter(|r| !protocols.iter().any(|p| p == r))
            .collect();
        if !missing.is_empty() {
            return Err(format!("missing globals {missing:?}"));
        }
        Ok(Done::Pass(format!(
            "schema {schema}, subline {compositor}, {} globals",
            protocols.len()
        )))
    }

    fn q_state(&mut self) -> Step {
        let raw = self.raw(&Request::State)?;
        self.save("state-before.json", &raw);
        let state = raw
            .get("Ok")
            .and_then(|s| s.get("state"))
            .ok_or("no state")?;
        self.hooks = state.get("idle_ms").is_some();
        let s: ShellState = serde_json::from_value(state.clone()).map_err(|e| e.to_string())?;
        let windows: usize = s.grids.iter().map(|g| g.windows.len()).sum();
        let detail = format!(
            "view {:?}, {windows} windows, locked {}, {}",
            s.view,
            s.locked,
            if self.hooks {
                format!(
                    "idle {:.0} s, screen {}",
                    s.idle_ms as f64 / 1000.0,
                    if s.screen_off { "off" } else { "on" }
                )
            } else {
                "no check hooks (older subline)".into()
            }
        );
        self.initial = Some(s);
        Ok(Done::Info(detail))
    }

    fn q_outputs(&mut self) -> Step {
        let outputs = self.outputs()?;
        self.save("outputs.json", &outputs);
        let bad: Vec<&str> = outputs
            .iter()
            .filter(|o| o.enabled && (o.mode[0] <= 0 || o.refresh_mhz <= 0))
            .map(|o| o.name.as_str())
            .collect();
        if !bad.is_empty() {
            return Err(format!("no mode on {bad:?}"));
        }
        let list: Vec<String> = outputs
            .iter()
            .map(|o| {
                format!(
                    "{}{} {}x{}@{:.0} {}",
                    o.name,
                    if o.builtin { " (built-in)" } else { "" },
                    o.mode[0],
                    o.mode[1],
                    o.refresh_mhz as f64 / 1000.0,
                    if o.enabled { &o.transform } else { "off" }
                )
            })
            .collect();
        Ok(Done::Pass(list.join(", ")))
    }

    fn q_inputs(&mut self) -> Step {
        if !self.hooks {
            return Ok(Done::Skip("this subline has no `inputs` request".into()));
        }
        let Response::Inputs(devices) = self.send(&Request::Inputs)? else {
            return Err("no inputs".into());
        };
        self.save("inputs.json", &devices);
        if devices.is_empty() && !self.isolated {
            return Err("no input devices: not even the power key".into());
        }
        let panel = self.panel()?;
        let touch: Vec<_> = devices.iter().filter(|d| d.touch).collect();
        if touch.is_empty() {
            return Ok(Done::Info(format!(
                "no touchscreen; {} devices",
                devices.len()
            )));
        }
        let lost: Vec<&str> = touch
            .iter()
            .filter(|d| d.display.is_none())
            .map(|d| d.name.as_str())
            .collect();
        if touch
            .iter()
            .any(|d| d.display.as_deref() == Some(&panel.name))
            && lost.is_empty()
        {
            Ok(Done::Pass(format!(
                "{} on {}; {} devices",
                touch
                    .iter()
                    .map(|d| d.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                panel.name,
                devices.len()
            )))
        } else {
            Err(format!("touchscreens not on {}: {lost:?}", panel.name))
        }
    }

    fn q_screenshots(&mut self) -> Step {
        let outputs = self.outputs()?;
        let mut done = Vec::new();
        for o in outputs.iter().filter(|o| o.enabled) {
            let path = self.out.join(format!("quiet-{}.png", o.name));
            self.send(&Request::Screenshot {
                path: path.clone(),
                output: Some(o.name.clone()),
                shown: false,
            })?;
            let image = load_png(&path)?;
            let (w, h) = (image.w as i32, image.h as i32);
            let turned = o.transform.ends_with("90") || o.transform.ends_with("270");
            let want = if turned {
                [o.mode[1], o.mode[0]]
            } else {
                o.mode
            };
            if [w, h] != want {
                return Err(format!(
                    "{}: {w}x{h}, the mode is {}x{}",
                    o.name, want[0], want[1]
                ));
            }
            if image.spread() < 2.0 {
                return Err(format!("{}: one flat colour", o.name));
            }
            self.shots.push(format!("quiet-{}.png", o.name));
            done.push(format!("{} {w}x{h}", o.name));
        }
        Ok(Done::Pass(done.join(", ")))
    }

    fn q_grim(&mut self) -> Step {
        if !have("grim") {
            return Ok(Done::Skip("grim not installed".into()));
        }
        if self.state()?.screen_off {
            return Ok(Done::Skip(
                "the screen is off: no frame to copy (copies fail at once)".into(),
            ));
        }
        let mut done = Vec::new();
        for o in self.outputs()?.iter().filter(|o| o.enabled) {
            let path = self.out.join(format!("grim-{}.png", o.name));
            let status = Command::new("grim")
                .args(["-o", &o.name])
                .arg(&path)
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| e.to_string())?;
            if !status.status.success() {
                return Err(format!(
                    "grim -o {}: {}",
                    o.name,
                    String::from_utf8_lossy(&status.stderr).trim()
                ));
            }
            // Taken anew right after, so the two are as close in time as can be.
            let ours = self.out.join(format!("ipc-{}.png", o.name));
            self.send(&Request::Screenshot {
                path: ours.clone(),
                output: Some(o.name.clone()),
                shown: false,
            })?;
            let (a, b) = (load_png(&path)?, load_png(&ours)?);
            if (a.w, a.h) != (b.w, b.h) {
                return Err(format!(
                    "{}: grim {}x{}, subline {}x{}",
                    o.name, a.w, a.h, b.w, b.h
                ));
            }
            let diff = a.mean_diff(&b);
            self.shots.push(format!("grim-{}.png", o.name));
            if diff > GRIM_DIFF_MAX {
                return Err(format!(
                    "{}: grim and subline's screenshot differ by {diff:.1} per channel",
                    o.name
                ));
            }
            done.push(format!("{} {}x{} differs {diff:.2}", o.name, a.w, a.h));
        }
        Ok(Done::Pass(done.join(", ")))
    }

    fn q_toplevels(&mut self) -> Step {
        let listed = crate::toplevels::list().map_err(|e| format!("wlr-foreign-toplevel: {e}"))?;
        self.save("toplevels.json", &listed);
        let state = self.state()?;
        let ids: usize = state.grids.iter().map(|g| g.windows.len()).sum();
        let apps: Vec<String> = state
            .cells
            .iter()
            .flat_map(|w| &w.tiles)
            .filter_map(|c| c.window.app_id.clone())
            .collect();
        let missing: Vec<&String> = apps
            .iter()
            .filter(|a| !listed.iter().any(|t| &t.app_id == *a))
            .collect();
        if listed.len() < ids || !missing.is_empty() {
            return Err(format!(
                "{} toplevels listed, {ids} windows in the grids; not listed: {missing:?}",
                listed.len()
            ));
        }
        Ok(Done::Pass(format!(
            "{} toplevels, {ids} windows in the grids",
            listed.len()
        )))
    }

    fn q_swayidle(&mut self) -> Step {
        if !have("swayidle") {
            return Ok(Done::Skip("swayidle not installed".into()));
        }
        let mut child = Command::new("swayidle")
            .args(["-w", "timeout", "3600", "true"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_secs(2));
        match child.try_wait().map_err(|e| e.to_string())? {
            None => {
                let _ = child.kill();
                let _ = child.wait();
                Ok(Done::Pass(
                    "swayidle registered its timeout and kept running".into(),
                ))
            }
            Some(status) => {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = e.read_to_string(&mut err);
                }
                Err(format!("swayidle exited {status}: {}", err.trim()))
            }
        }
    }

    fn q_clipboard(&mut self) -> Step {
        if !have("wl-copy") || !have("wl-paste") {
            return Ok(Done::Skip("wl-clipboard not installed".into()));
        }
        let types = output("timeout", &["3", "wl-paste", "--list-types"]).unwrap_or_default();
        let types: Vec<&str> = types.lines().collect();
        let textual = |t: &&str| {
            t.starts_with("text/") || *t == "UTF8_STRING" || *t == "STRING" || *t == "TEXT"
        };
        if !types.is_empty() && !types.iter().any(textual) {
            return Ok(Done::Skip(format!(
                "the clipboard holds {types:?}; left alone"
            )));
        }
        let saved = if types.is_empty() {
            None
        } else {
            output("timeout", &["3", "wl-paste", "--no-newline"])
        };
        let token = format!(
            "subline-check {} {}",
            std::process::id(),
            self.report.started
        );
        let copied = Command::new("timeout")
            .args(["3", "wl-copy", "--", &token])
            .status()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(200));
        let pasted = output("timeout", &["3", "wl-paste", "--no-newline"]);
        // Put back what the owner had.
        match &saved {
            Some(text) => {
                if let Ok(mut c) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
                    let _ = c.stdin.take().unwrap().write_all(text.as_bytes());
                    let _ = c.wait();
                }
            }
            None => {
                let _ = Command::new("wl-copy").arg("--clear").status();
            }
        }
        match (copied.success(), pasted) {
            (true, Some(p)) if p == token => Ok(Done::Pass(format!(
                "wl-copy → wl-paste round trip; owner's {} restored",
                if saved.is_some() {
                    "text"
                } else {
                    "empty clipboard"
                }
            ))),
            (ok, p) => Err(format!("wl-copy ok {ok}, wl-paste gave {p:?}")),
        }
    }

    /// The session's target is up and has brought graphical-session.target and autostart (the
    /// polkit agent) with it.
    fn q_session(&mut self) -> Step {
        if !have("systemctl") {
            return Ok(Done::Skip("no systemctl".into()));
        }
        let units = ["subline-session.target", "graphical-session.target"];
        let down: Vec<&str> = units
            .iter()
            .copied()
            .filter(|u| output("systemctl", &["--user", "is-active", "--quiet", u]).is_none())
            .collect();
        if !down.is_empty() {
            return Err(format!("not active: {down:?}"));
        }
        let list = |state: &str| {
            output(
                "systemctl",
                &[
                    "--user",
                    "list-units",
                    "--plain",
                    "--no-legend",
                    "--state",
                    state,
                    "app-*@autostart.service",
                ],
            )
            .unwrap_or_default()
        };
        let failed: Vec<String> = list("failed")
            .lines()
            .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
            .collect();
        if !failed.is_empty() {
            return Err(format!("autostart failed: {failed:?}"));
        }
        let running: Vec<String> = list("active")
            .lines()
            .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
            .collect();
        Ok(Done::Pass(format!(
            "targets up; autostart: {}",
            running.join(", ")
        )))
    }

    fn q_journal(&mut self) -> Step {
        let log = state_home().join("subline/session.log");
        let since = self
            .pid
            .and_then(|pid| output("ps", &["-o", "lstart=", "-p", &pid.to_string()]))
            .and_then(|s| output("date", &["-d", s.trim(), "+%F %T"]));
        let mut notes = Vec::new();
        let (mut errors, mut warnings) = (Vec::new(), 0);
        match fs::read_to_string(&log) {
            Ok(text) => {
                // The log runs on across in-place restarts; only the running image's part counts.
                let lines: Vec<String> = text.lines().map(strip_ansi).collect();
                let from = lines
                    .iter()
                    .rposition(|l| l.contains(" subline: restarted"))
                    .unwrap_or(0);
                for line in lines.into_iter().skip(from) {
                    if line.contains(" ERROR ") || line.contains("panicked") {
                        errors.push(line);
                    } else if line.contains(" WARN ") {
                        warnings += 1;
                    }
                }
                notes.push(format!(
                    "{}: {} errors, {warnings} warnings",
                    log.display(),
                    errors.len()
                ));
            }
            Err(_) => notes.push(format!("no {}", log.display())),
        }
        let mut journal = String::new();
        if let Some(since) = &since {
            for (what, args) in [
                (
                    "user",
                    vec![
                        "--user",
                        "-b",
                        "-q",
                        "--no-pager",
                        "-p",
                        "warning",
                        "--since",
                        since,
                    ],
                ),
                (
                    "system",
                    vec!["-b", "-q", "--no-pager", "-p", "err", "--since", since],
                ),
            ] {
                let text = output("journalctl", &args).unwrap_or_default();
                notes.push(format!("journal ({what}): {} lines", text.lines().count()));
                journal.push_str(&format!("## {what} since {since}\n{text}\n"));
            }
        }
        journal.push_str(&format!("## session.log errors\n{}\n", errors.join("\n")));
        let _ = fs::write(self.out.join("journal.txt"), journal);
        if errors.is_empty() {
            Ok(Done::Pass(notes.join("; ")))
        } else {
            Err(format!("{}; first: {}", notes.join("; "), errors[0]))
        }
    }

    fn q_idle_perf(&mut self) -> Step {
        let before = self.perf(PerfCommand::Status)?;
        if before.on {
            self.save("perf-idle.json", &before);
            return Ok(Done::Info(format!(
                "perf was already on; left alone ({} frames)",
                before.frames
            )));
        }
        self.perf(PerfCommand::On)?;
        self.perf(PerfCommand::Reset)?;
        let cpu0 = self.pid.and_then(cpu_ticks);
        std::thread::sleep(Duration::from_secs(IDLE_SECONDS));
        let status = self.perf(PerfCommand::Status);
        let cpu1 = self.pid.and_then(cpu_ticks);
        self.perf(PerfCommand::Off)?;
        let status = status?;
        self.save("perf-idle.json", &status);
        let state = self.state()?;
        // Safety: sysconf has no preconditions.
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
        let cpu = cpu0
            .zip(cpu1)
            .map(|(a, b)| (b - a) as f64 / hz / IDLE_SECONDS as f64 * 100.0);
        let detail = format!(
            "{IDLE_SECONDS} s: CPU {}, {} frames, gaps {:?}, render p99 {}",
            cpu.map_or("?".into(), |c| format!("{c:.1}%")),
            status.frames,
            status.gaps,
            status.render.map_or("-".into(), |r| format!(
                "{:.2} ms",
                r.p99_us as f64 / 1000.0
            ))
        );
        if self.hooks && state.idle_ms < IDLE_SECONDS * 1000 {
            return Ok(Done::Info(format!("touched during the window; {detail}")));
        }
        let windows = state.cells.iter().any(|w| !w.tiles.is_empty());
        match cpu {
            Some(c) if c > IDLE_CPU_MAX => Err(format!("idle CPU over {IDLE_CPU_MAX}%: {detail}")),
            _ if status.frames > IDLE_FRAMES_MAX && !windows => {
                Err(format!("frames flow with nothing to draw: {detail}"))
            }
            _ if status.frames > IDLE_FRAMES_MAX => Ok(Done::Info(format!(
                "frames flowed (a window drawing?): {detail}"
            ))),
            _ => Ok(Done::Pass(detail)),
        }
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

    /// Drives at once; a locked session is unlocked through logind first.
    fn gate(&mut self) -> Result<String, String> {
        if !self.hooks {
            return Err("this subline has no check hooks (idle time, sensor, inputs); install a newer build".into());
        }
        let state = self.state()?;
        if !state.locked {
            return Ok("unlocked".into());
        }
        let session = self.logind_unlock()?;
        self.relock = Some(session.clone());
        Ok(format!(
            "was locked: unlocked session {session} through logind, locked again at the end"
        ))
    }

    /// The lock let go through logind, as `loginctl unlock-session`; the session's id.
    fn logind_unlock(&self) -> Result<String, String> {
        let session = self.state()?.power.session.ok_or(
            "the session is locked and this subline hears no logind session to unlock it through",
        )?;
        loginctl("unlock-session", &session)?;
        self.until("logind's unlock", Duration::from_secs(5), |s| {
            s.state().ok().filter(|st| !st.locked)
        })
        .map_err(|e| format!("{e}: a lock client (lock.command) is not let go by logind"))?;
        Ok(session)
    }

    /// Locked again if it was found locked.
    fn d_relock(&mut self) -> Step {
        let Some(session) = self.relock.take() else {
            return Ok(Done::Skip("it was not locked".into()));
        };
        loginctl("lock-session", &session)?;
        self.until("the session locked again", Duration::from_secs(5), |s| {
            s.state().ok().filter(|st| st.locked)
        })?;
        Ok(Done::Pass(format!(
            "session {session} locked again, as it was found"
        )))
    }

    fn d_prepare(&mut self) -> Step {
        let session = state_home().join("subline/session.json");
        if session.exists() {
            let _ = fs::copy(&session, self.out.join("session-before.json"));
        }
        let state = self.state()?;
        let panel = self.panel()?;
        self.initial_transform = panel.transform.clone();
        self.perf_was_on = self.perf(PerfCommand::Status)?.on;
        if state.screen_off {
            self.send(&Request::ScreenPower(true))?;
        }
        // A known start: no panel, dock or overview over the view, and Latin keys. What was open
        // comes back at the end.
        self.calm()?;
        let latin = self.latin()?;
        self.perf(PerfCommand::On)?;
        self.perf(PerfCommand::Reset)?;
        self.settle();
        self.shot("start");
        let found = [
            (state.view == View::Overview, "the overview"),
            (state.control_center, "control center"),
            (state.notifications, "the panel"),
            (state.dock && state.view == View::Cell, "the dock"),
            (state.osk_hangul && latin, "Hangul keys"),
        ];
        let found: Vec<&str> = found
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, what)| *what)
            .collect();
        self.initial = Some(state);
        let found = if found.is_empty() {
            String::new()
        } else {
            format!("; put away {}, back at the end", found.join(", "))
        };
        Ok(Done::Pass(format!(
            "session saved; panel {} {}{found}",
            panel.name, panel.transform
        )))
    }

    /// Nothing over the view: control center, the panel, the overview and the dock put away, each
    /// until the state says so.
    fn calm(&mut self) -> Result<(), String> {
        for _ in 0..3 {
            let state = self.state()?;
            let open = [
                (state.control_center, Action::ControlCenter),
                (state.notifications, Action::Notifications),
                (state.view == View::Overview, Action::Overview),
                (state.dock, Action::ToggleDock),
            ];
            let Some((_, action)) = open.into_iter().find(|(on, _)| *on) else {
                return Ok(());
            };
            self.send(&Request::Action(action))?;
            self.settle();
        }
        let s = self.state()?;
        match (s.control_center, s.notifications, s.view, s.dock) {
            (false, false, View::Home | View::Cell, false) => Ok(()),
            (cc, panel, view, dock) => Err(format!(
                "could not put away what was open: control center {cc}, panel {panel}, view {view:?}, dock {dock}"
            )),
        }
    }

    /// The built-in composition switched to Latin, so typed letters stay letters; whether it was
    /// switched. The Hangul key, or right Alt where it is the Hangul key (korean:ralt_hangul).
    fn latin(&mut self) -> Result<bool, String> {
        if !self.state()?.osk_hangul {
            return Ok(false);
        }
        for key in ["hangul", "ralt"] {
            self.keys(&[key])?;
            if !self.state()?.osk_hangul {
                self.hangul_key = Some(key);
                return Ok(true);
            }
        }
        // An input method of its own (fcitx5, ibus) has the keys over an app, and the Hangul
        // key with them. The shell's fields still type with the built-in composition, so it is
        // switched in one: home's search.
        self.hangul_in_search = true;
        for key in ["hangul", "ralt"] {
            self.hangul_at_home(key)?;
            if !self.state()?.osk_hangul {
                self.hangul_key = Some(key);
                return Ok(true);
            }
        }
        self.hangul_in_search = false;
        Err("the built-in composition stays Hangul: neither the Hangul key nor right Alt switches it, over an app or in home's search".into())
    }

    /// `key` pressed in home's search, begun with a letter and given up with Esc; then back
    /// where it was.
    fn hangul_at_home(&mut self, key: &'static str) -> Result<(), String> {
        let away = self.view()? != View::Home;
        if away {
            self.send(&Request::Action(Action::Home))?;
            self.until("home", Duration::from_secs(3), |s| {
                s.view().ok().filter(|v| *v == View::Home)
            })?;
            self.settle();
        }
        self.keys(&["a"])?;
        self.keys(&[key])?;
        self.keys(&["esc"])?;
        self.settle();
        if away && self.view()? == View::Home {
            self.send(&Request::Action(Action::Home))?;
            self.settle();
        }
        Ok(())
    }

    fn d_inject(&mut self) -> Step {
        if self.via == Via::Replay {
            return Ok(Done::Info(
                "touches go through IPC replay, keys through IPC key".into(),
            ));
        }
        let server = Server::start(self.isolated)?;
        let ready = server.ready.clone();
        self.server = Some(server);
        let panel = self.panel()?;
        let devices = self.until(
            "the injected devices in libinput",
            Duration::from_secs(5),
            |s| {
                let Ok(Response::Inputs(devices)) = s.send(&Request::Inputs) else {
                    return None;
                };
                let touch = devices.iter().find(|d| d.name == ready.touch)?;
                devices
                    .iter()
                    .any(|d| d.name == ready.keyboard && d.keyboard)
                    .then(|| touch.display.clone())
            },
        )?;
        match devices {
            Some(display) if display == panel.name => Ok(Done::Pass(format!(
                "{} (axes like {}) lands on {display}; {} is a keyboard",
                ready.touch,
                ready.like.as_deref().unwrap_or("the panel's pixels"),
                ready.keyboard
            ))),
            other => Err(format!(
                "{} lands on {other:?}, not {}",
                ready.touch, panel.name
            )),
        }
    }

    fn gesture(&mut self, name: &str, trace: Trace) -> Result<(), String> {
        self.trace_n += 1;
        let path = self
            .out
            .join(format!("traces/{:03}-{name}.jsonl", self.trace_n));
        trace.write(&path).map_err(|e| e.to_string())?;
        self.play(&path)
    }

    fn play(&mut self, path: &Path) -> Result<(), String> {
        match (&mut self.server, self.via) {
            (Some(server), Via::Uinput) => server.send(&Inject::Play(path.to_owned()))?,
            _ => {
                self.send(&Request::Replay {
                    path: path.to_owned(),
                })?;
            }
        }
        // libinput and the shell take the last frame in a few ms; the animations then run.
        std::thread::sleep(Duration::from_millis(120));
        Ok(())
    }

    fn keys(&mut self, combos: &[&str]) -> Result<(), String> {
        match (&mut self.server, self.via) {
            (Some(server), Via::Uinput) => server.send(&Inject::Keys(
                combos.iter().map(|c| c.to_string()).collect(),
            ))?,
            _ => {
                for combo in combos {
                    let codes: Vec<u16> = combo
                        .split('+')
                        .map(|k| crate::inject::key_code(k).ok_or(format!("no key {k}")))
                        .collect::<Result<_, _>>()?;
                    for (pressed, order) in [
                        (true, codes.clone()),
                        (false, codes.iter().rev().copied().collect()),
                    ] {
                        for code in order {
                            self.send(&Request::Key {
                                code: code as u32,
                                pressed,
                            })?;
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
        Ok(())
    }

    fn view(&self) -> Result<View, String> {
        Ok(self.state()?.view)
    }

    fn edge_ended(&self, mark: usize, edge: EdgeKind) -> Option<EdgeOutcome> {
        match self.event_since(
            mark,
            Duration::from_secs(2),
            |e| matches!(e, Event::EdgeEnded { edge: e2, .. } if *e2 == edge),
        ) {
            Some(Event::EdgeEnded { outcome, .. }) => Some(outcome),
            _ => None,
        }
    }

    fn d_home(&mut self) -> Step {
        if self.view()? == View::Home {
            self.send(&Request::Action(Action::Home))?;
            self.settle();
        }
        let screen = self.screen()?;
        let mark = self.mark();
        self.gesture(
            "edge-bottom-home",
            g::edge(screen, Edge::Bottom, 0.5, 70.0, 350, 150),
        )?;
        let outcome = self.edge_ended(mark, EdgeKind::Bottom);
        let view = self
            .until("home", Duration::from_secs(3), |s| {
                s.view().ok().filter(|v| *v == View::Home)
            })
            .map_err(|e| format!("{e}; the edge ended {outcome:?}"))?;
        self.settle();
        self.shot("home");
        Ok(Done::Pass(format!(
            "a 70 mm pull from the bottom: {view:?} (edge {outcome:?})"
        )))
    }

    fn home_apps(&self) -> Result<Vec<subline_ipc::HomeApp>, String> {
        match self.send(&Request::HomeApps)? {
            Response::HomeApps(apps) => Ok(apps),
            other => Err(format!("unexpected {other:?}")),
        }
    }

    fn d_search(&mut self) -> Step {
        if self.view()? != View::Home {
            return Err("not at home".into());
        }
        let all = self.home_apps()?.len();
        let state = self.state()?;
        if state.osk_hangul {
            return Err("the keys would compose Hangul".into());
        }
        if state.control_center || state.notifications {
            return Err(format!(
                "control center {} and the panel {} over home",
                state.control_center, state.notifications
            ));
        }
        match (&mut self.server, self.via) {
            (Some(server), Via::Uinput) => server.send(&Inject::Text("calc".into()))?,
            _ => self.keys(&["c", "a", "l", "c"])?,
        }
        let found = self.until("home to search", Duration::from_secs(3), |s| {
            s.home_apps().ok().filter(|a| a.len() < all)
        })?;
        self.settle();
        self.shot("search");
        // A tap off the icons ends the search.
        let screen = self.screen()?;
        self.gesture("tap-end-search", g::tap(screen, (0.5, 0.85)))?;
        let back = self.until("the search to end", Duration::from_secs(3), |s| {
            s.home_apps().ok().filter(|a| a.len() == all)
        });
        let names: Vec<&str> = found.iter().map(|a| a.name.as_str()).collect();
        back.map(|_| {
            Done::Pass(format!(
                "typing c a l c left {} of {all} icons ({}); a tap below ended the search",
                found.len(),
                names.join(", ")
            ))
        })
    }

    fn d_launch(&mut self) -> Step {
        if self.view()? != View::Home {
            return Err("not at home".into());
        }
        let apps = self.home_apps()?;
        let Some(app) = HOME_APPS
            .iter()
            .find_map(|id| apps.iter().find(|a| a.id == *id))
            .cloned()
        else {
            return Ok(Done::Skip(format!("none of {HOME_APPS:?} is installed")));
        };
        let screen = self.screen()?;
        let [x, y, w, h] = app.rect;
        let mark = self.mark();
        self.gesture(
            "tap-home-app",
            g::tap(screen, screen.at_px((x + w / 2) as f64, (y + h / 2) as f64)),
        )?;
        let Some(Event::WindowOpened { window }) =
            self.event_since(mark, Duration::from_secs(20), |e| {
                matches!(e, Event::WindowOpened { .. })
            })
        else {
            return Err(format!(
                "tapped {} at {x},{y}; no window opened in 20 s",
                app.name
            ));
        };
        self.opened.push(window.id);
        self.until("the cell view", Duration::from_secs(3), |s| {
            s.view().ok().filter(|v| *v == View::Cell)
        })?;
        self.settle();
        self.shot("launched");
        Ok(Done::Pass(format!(
            "tapped {} in home: window {} ({:?}) opened in the cell view",
            app.name, window.id, window.app_id
        )))
    }

    fn tile_of(&self, id: u64) -> Option<subline_ipc::TileState> {
        self.state()
            .ok()?
            .cells
            .into_iter()
            .flat_map(|w| w.tiles)
            .find(|c| c.window.id == id)
    }

    fn d_mpv(&mut self) -> Step {
        if !have("mpv") {
            return Ok(Done::Skip("mpv not installed".into()));
        }
        let mark = self.mark();
        // Never let mpv fall back to driving the panel itself (vo=gpu's drm context), and without
        // dmabuf (a test compositor) draw into shared memory.
        let vo: &[&str] = if self.drm()? {
            &["--vo=gpu", "--gpu-context=wayland"]
        } else {
            &["--vo=wlshm"]
        };
        let child = Command::new("mpv")
            .args(vo)
            .args([
                "--fs",
                "--no-audio",
                "--ao=null",
                "--loop=inf",
                "--osc=no",
                "--title=subline-check",
                "--force-window=yes",
                "av://lavfi:testsrc=size=640x360:rate=30",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        self.children.push(child);
        let Some(Event::WindowOpened { window }) = self.event_since(mark, Duration::from_secs(20), |e| matches!(e, Event::WindowOpened { window } if window.app_id.as_deref() == Some("mpv"))) else {
            return Err("no mpv window in 20 s".into());
        };
        self.opened.push(window.id);
        let id = window.id;
        self.until(
            "mpv --fs to cover the display",
            Duration::from_secs(5),
            |s| s.tile_of(id).filter(|c| c.fullscreen),
        )?;
        self.settle();
        self.shot("mpv-fullscreen");
        self.keys(&["F11"])?;
        self.until(
            "F11 to bring it back to its tile",
            Duration::from_secs(3),
            |s| s.tile_of(id).filter(|c| !c.fullscreen),
        )?;
        self.settle();
        self.shot("mpv-tiled");
        self.keys(&["F11"])?;
        self.until(
            "F11 to cover the display again",
            Duration::from_secs(3),
            |s| s.tile_of(id).filter(|c| c.fullscreen),
        )?;
        self.keys(&["F11"])?;
        self.until("F11 once more to its tile", Duration::from_secs(3), |s| {
            s.tile_of(id).filter(|c| !c.fullscreen)
        })?;
        self.settle();
        Ok(Done::Pass(format!(
            "mpv {id}: --fs covered the display, F11 toggled it off, on and off"
        )))
    }

    fn d_media(&mut self) -> Step {
        if !self.opened.iter().any(|id| {
            self.tile_of(*id)
                .is_some_and(|c| c.window.app_id.as_deref() == Some("mpv"))
        }) {
            return Ok(Done::Skip("no mpv window".into()));
        }
        let player = self.until("mpv's MPRIS player", Duration::from_secs(10), |s| {
            s.state().ok()?.media_player.filter(|p| p.contains("mpv"))
        })?;
        Ok(Done::Pass(format!("the media tab follows {player}")))
    }

    fn focus(&self) -> Result<(Option<u64>, usize, usize), String> {
        let s = self.state()?;
        let column = s.cells.get(s.current_cell).map_or(0, |w| w.active_tile);
        Ok((s.focused_window, s.current_cell, column))
    }

    fn d_swipe(&mut self) -> Step {
        let screen = self.screen()?;
        let before = self.focus()?;
        self.gesture(
            "three-left",
            g::swipe(screen, 3, (0.75, 0.5), (0.25, 0.5), 250, 0),
        )?;
        self.settle();
        let after = self.focus()?;
        self.shot("swiped");
        self.gesture(
            "three-right",
            g::swipe(screen, 3, (0.25, 0.5), (0.75, 0.5), 250, 0),
        )?;
        self.settle();
        let back = self.focus()?;
        if after == before {
            // At the last column a swipe that way has nowhere to go; the other way must.
            if back == before {
                return Err(format!(
                    "three-finger swipes both ways left focus at {before:?}"
                ));
            }
            self.gesture(
                "three-left-back",
                g::swipe(screen, 3, (0.75, 0.5), (0.25, 0.5), 250, 0),
            )?;
            self.settle();
            return Ok(Done::Pass(format!(
                "left: stayed at the end; right: {before:?} → {back:?}"
            )));
        }
        if back != before {
            return Err(format!(
                "left went {before:?} → {after:?}, right came to {back:?}"
            ));
        }
        Ok(Done::Pass(format!(
            "three fingers left: {before:?} → {after:?}, right: back"
        )))
    }

    fn leave_overview(&self) -> Result<(), String> {
        for _ in 0..3 {
            if self.view()? != View::Overview {
                return Ok(());
            }
            self.send(&Request::Action(Action::Overview))?;
            self.settle();
        }
        Ok(())
    }

    fn d_overview(&mut self) -> Step {
        let screen = self.screen()?;
        let mark = self.mark();
        self.gesture(
            "edge-top-left-overview",
            g::edge(screen, Edge::Top, 0.03, 30.0, 300, 150),
        )?;
        let outcome = self.edge_ended(mark, EdgeKind::Top);
        let got = self
            .until("the overview", Duration::from_secs(3), |s| {
                s.view().ok().filter(|v| *v == View::Overview)
            })
            .map_err(|e| format!("{e}; the edge ended {outcome:?}"));
        self.settle();
        self.shot("overview");
        self.leave_overview()?;
        got.map(|_| {
            Done::Pass(format!(
                "a 30 mm pull down from the top left: overview (edge {outcome:?})"
            ))
        })
    }

    fn d_dock(&mut self) -> Step {
        let screen = self.screen()?;
        let mark = self.mark();
        self.gesture(
            "edge-bottom-dock",
            g::edge(screen, Edge::Bottom, 0.5, 15.0, 250, 100),
        )?;
        let outcome = self.edge_ended(mark, EdgeKind::Bottom);
        let got = self.until("the dock", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| st.dock)
        });
        self.settle();
        self.shot("dock");
        self.leave_overview()?;
        if self.state()?.dock {
            self.send(&Request::Action(Action::ToggleDock))?;
            self.settle();
        }
        got.map(|_| {
            Done::Pass(format!(
                "a 15 mm pull from the bottom: the dock (edge {outcome:?})"
            ))
        })
        .map_err(|e| format!("{e}; the edge ended {outcome:?}"))
    }

    fn d_panel(&mut self) -> Step {
        let screen = self.screen()?;
        self.gesture(
            "edge-top-center",
            g::edge(screen, Edge::Top, 0.5, 80.0, 120, 0),
        )?;
        self.until("the notifications panel", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| st.notifications)
        })?;
        self.settle();
        self.shot("panel");
        // The tab header runs along the panel's top, just under the top bar; the panel lies in the
        // middle of the display. Sideways swipes over it go one tab each way, a tap picks one.
        let state = self.state()?;
        let header = (state.work_area[1] as f64 + 32.0) / screen.h;
        // Four tabs share the panel's width (the notification cards' 480 and their 12 px pads),
        // centred on the display: in landscape it is much narrower than the display.
        let panel_w = (screen.w - 24.0).min(480.0) + 24.0;
        let tab_x = |i: f64| (screen.w / 2.0 + panel_w * (i - 1.5) / 4.0) / screen.w;
        let mut tabs = vec![state.panel_tab];
        if tabs[0] != "notifications" {
            self.gesture("panel-tab-first", g::tap(screen, (tab_x(0.0), header)))?;
            self.settle();
            tabs.push(self.state()?.panel_tab);
        }
        for i in 0..2 {
            self.gesture(
                &format!("panel-swipe-{i}"),
                g::swipe(
                    screen,
                    1,
                    (tab_x(2.7), header),
                    (tab_x(0.3), header),
                    200,
                    0,
                ),
            )?;
            self.settle();
            tabs.push(self.state()?.panel_tab);
            self.shot(&format!("panel-{}", tabs.last().unwrap()));
        }
        self.gesture("panel-tab-tap", g::tap(screen, (tab_x(1.0), header)))?;
        self.settle();
        tabs.push(self.state()?.panel_tab);
        self.gesture("tap-outside", g::tap(screen, (0.5, 0.93)))?;
        let closed = self.until("the panel to close", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| !st.notifications)
        });
        if closed.is_err() {
            self.send(&Request::Action(Action::Notifications))?;
        }
        self.settle();
        // From notifications: a swipe to the calendar, one to the system tab, a tap on the calendar.
        let moved = tabs[tabs.len() - 3..] == ["calendar", "monitor", "calendar"];
        match (moved, closed) {
            (true, Ok(_)) => Ok(Done::Pass(format!(
                "pulled from the top middle; tabs {tabs:?} by swipes and a tap; a tap below closed it"
            ))),
            (false, _) => Err(format!(
                "tabs went {tabs:?}, want swipes to calendar and monitor and a tap back to calendar"
            )),
            (_, Err(e)) => Err(e),
        }
    }

    fn d_control_center(&mut self) -> Step {
        let screen = self.screen()?;
        self.gesture(
            "edge-top-right",
            g::edge(screen, Edge::Top, 0.95, 80.0, 120, 0),
        )?;
        let got = self.until("control center", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| st.control_center)
        });
        self.settle();
        self.shot("control-center");
        self.gesture("tap-outside", g::tap(screen, (0.5, 0.93)))?;
        let closed = self.until("control center to close", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| !st.control_center)
        });
        if closed.is_err() {
            self.send(&Request::Action(Action::ControlCenter))?;
        }
        self.settle();
        got?;
        closed?;
        Ok(Done::Pass(
            "pulled from the top right; a tap below closed it".into(),
        ))
    }

    fn d_pinch(&mut self) -> Step {
        let screen = self.screen()?;
        if self.view()? != View::Cell {
            return Ok(Done::Skip("not in the cell view".into()));
        }
        self.gesture(
            "four-pinch-in",
            g::pinch(screen, 4, (0.5, 0.5), 40.0, 12.0, 300, 100),
        )?;
        let got = self.until("the overview", Duration::from_secs(3), |s| {
            s.view().ok().filter(|v| *v == View::Overview)
        });
        self.settle();
        self.shot("pinched");
        self.leave_overview()?;
        got.map(|_| Done::Pass("four fingers pinched in: overview".into()))
    }

    fn d_long_press(&mut self) -> Step {
        let screen = self.screen()?;
        self.gesture("long-press", g::long_press(screen, (0.5, 0.5), 800))?;
        self.settle();
        self.shot("long-press");
        // No state tells a held finger's menu or lifted tile; the screenshot does.
        self.gesture("tap-away", g::tap(screen, (0.5, 0.93)))?;
        self.settle();
        Ok(Done::Info(
            "held 0.8 s in the middle; see the screenshot".into(),
        ))
    }

    fn d_traces(&mut self) -> Step {
        if self.panel()?.transform != "normal" {
            return Ok(Done::Skip(
                "the traces were recorded upright; the panel is turned".into(),
            ));
        }
        // A point of a trace is a share of the panel: on one of another shape the same pull is
        // another pull in millimetres, sideways more than up at its start on a wide one.
        let panel = self.panel()?;
        if panel.logical[2] > panel.logical[3] {
            return Ok(Done::Skip(
                "the traces were recorded on a panel taller than wide; this one is wider than tall"
                    .into(),
            ));
        }
        let dir = Path::new(TRACES);
        let mut done = Vec::new();
        if self.view()? == View::Home {
            self.send(&Request::Action(Action::Home))?;
            self.settle();
        }
        self.play(&dir.join("edge-bottom-home-1.jsonl"))?;
        self.until("home from the recorded pull", Duration::from_secs(3), |s| {
            s.view().ok().filter(|v| *v == View::Home)
        })?;
        self.settle();
        done.push("edge-bottom-home-1: home");
        // The top edge's traces open what their place in the top bar opens, which moves with the
        // windows' icons; the bottom edge's do not.
        self.send(&Request::Action(Action::Home))?;
        self.settle();
        if self.view()? == View::Cell {
            self.play(&dir.join("edge-bottom-dock-1.jsonl"))?;
            self.until(
                "the dock from the recorded pull",
                Duration::from_secs(3),
                |s| s.state().ok().filter(|st| st.dock && st.view == View::Cell),
            )?;
            self.settle();
            self.shot("trace-dock");
            self.send(&Request::Action(Action::ToggleDock))?;
            self.settle();
            done.push("edge-bottom-dock-1: dock");
        }
        Ok(Done::Pass(done.join(", ")))
    }

    fn transform(&self) -> Result<String, String> {
        Ok(self.panel()?.transform)
    }

    fn d_rotation(&mut self) -> Step {
        let state = self.state()?;
        if state.rotation_lock {
            return Ok(Done::Skip("rotation is locked".into()));
        }
        if !state.auto_rotate {
            return Ok(Done::Skip("the panel does not follow the sensor (display.auto_rotate: a keyboard to type on, or never)".into()));
        }
        let initial = self.transform()?;
        let back = match initial.as_str() {
            "90" => "left-up",
            "180" => "bottom-up",
            "270" => "right-up",
            _ => "normal",
        };
        let (turn, want) = if initial == "90" {
            ("normal", "normal")
        } else {
            ("left-up", "90")
        };
        self.perf(PerfCommand::Reset)?;
        self.send(&Request::Sensor(turn.into()))?;
        let turned = self.until(
            &format!("the panel to turn to {want}"),
            Duration::from_secs(5),
            |s| s.transform().ok().filter(|t| t == want),
        );
        self.settle();
        let frames = self.perf(PerfCommand::Status)?.frames;
        self.shot("turned");
        let mut touch = Ok(());
        if turned.is_ok() {
            let screen = self.screen()?;
            self.gesture(
                "turned-edge-top",
                g::edge(screen, Edge::Top, 0.5, 60.0, 120, 0),
            )?;
            touch = self
                .until(
                    "notifications from a pull at the turned top",
                    Duration::from_secs(3),
                    |s| s.state().ok().filter(|st| st.notifications),
                )
                .map(|_| ());
            self.settle();
            self.shot("turned-panel");
            if self.state()?.notifications {
                self.send(&Request::Action(Action::Notifications))?;
                self.settle();
            }
        }
        self.send(&Request::Sensor(back.into()))?;
        let restored = self.until("the panel to turn back", Duration::from_secs(5), |s| {
            s.transform().ok().filter(|t| *t == initial)
        });
        self.settle();
        turned?;
        restored?;
        touch.map_err(|e| format!("turned, but touch did not follow: {e}"))?;
        Ok(Done::Pass(format!(
            "sensor {turn}: {initial} → {want} in {frames} frames, a top pull opened the panel on the turned screen; back to {initial}"
        )))
    }

    /// The device's own session, driving the displays through KMS: only it serves dmabuf.
    fn drm(&self) -> Result<bool, String> {
        let Response::Version { protocols, .. } = self.send(&Request::Version)? else {
            return Err("no version".into());
        };
        Ok(protocols.iter().any(|p| p == "zwp_linux_dmabuf_v1")
            && !self
                .outputs()?
                .iter()
                .any(|o| o.name.starts_with("headless")))
    }

    fn frames(&self) -> Result<u64, String> {
        Ok(self.perf(PerfCommand::Status)?.frames)
    }

    fn d_screen_power(&mut self) -> Step {
        self.send(&Request::ScreenPower(false))?;
        self.until("the screen off", Duration::from_secs(2), |s| {
            s.state().ok().filter(|st| st.screen_off)
        })?;
        std::thread::sleep(Duration::from_millis(300));
        let a = self.frames()?;
        std::thread::sleep(Duration::from_secs(2));
        let off = self.frames()? - a;
        self.send(&Request::ScreenPower(true))?;
        self.until("the screen on", Duration::from_secs(2), |s| {
            s.state().ok().filter(|st| !st.screen_off)
        })?;
        // Off, it locks after lock.after_off; the steps after want it open.
        if self.state()?.locked {
            self.logind_unlock()?;
        }
        let b = self.frames()?;
        let on = self
            .until(
                "frames after the screen came on",
                Duration::from_secs(3),
                |s| s.frames().ok().filter(|f| *f > b),
            )
            .map(|f| f - b);
        self.settle();
        self.shot("screen-back");
        // A test compositor draws for its screenshots whether its screen is on or not.
        if off > 1 && self.drm()? {
            return Err(format!("{off} frames drawn in 2 s with the screen off"));
        }
        let on = on?;
        Ok(Done::Pass(format!(
            "off: {off} frames in 2 s; on: frames again ({on} at once)"
        )))
    }

    fn d_vt(&mut self) -> Step {
        // Only the device's own session holds a VT; switching it under a test compositor would
        // take the screen from the owner's.
        if !self.drm()? {
            return Ok(Done::Skip("not a DRM session; no VT to switch".into()));
        }
        let Some(active) = fs::read_to_string("/sys/class/tty/tty0/active")
            .ok()
            .and_then(|s| {
                s.trim()
                    .strip_prefix("tty")
                    .and_then(|n| n.parse::<u32>().ok())
            })
        else {
            return Ok(Done::Skip("no VT (not on a console seat)".into()));
        };
        if Command::new("sudo")
            .args(["-n", "true"])
            .status()
            .map_or(true, |s| !s.success())
        {
            return Ok(Done::Skip("sudo asks for a password".into()));
        }
        let other = self.vt.unwrap_or(if active == 1 { 2 } else { 1 });
        let chvt = |n: u32| {
            Command::new("sudo")
                .args(["-n", "chvt", &n.to_string()])
                .status()
                .map_err(|e| e.to_string())
                .and_then(|s| {
                    if s.success() {
                        Ok(())
                    } else {
                        Err(format!("chvt {n}: {s}"))
                    }
                })
        };
        chvt(other)?;
        std::thread::sleep(Duration::from_millis(800));
        let a = self.frames()?;
        std::thread::sleep(Duration::from_secs(2));
        let away = self.frames()? - a;
        let back = chvt(active);
        back?;
        let b = self.frames()?;
        let flowing = self.until("frames after coming back", Duration::from_secs(5), |s| {
            s.frames().ok().filter(|f| *f > b)
        });
        self.settle();
        self.shot("vt-back");
        let enabled = self.outputs()?.iter().filter(|o| o.enabled).count();
        if away > 1 {
            return Err(format!("{away} frames drawn while on tty{other}"));
        }
        flowing?;
        Ok(Done::Pass(format!(
            "tty{active} → tty{other} (0 frames there) → tty{active}: frames flow, {enabled} displays on"
        )))
    }

    /// The own lock (locked by the action, let go by logind), then a lock client.
    fn d_lock(&mut self) -> Step {
        let own = self.lock_own()?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut child = Command::new(exe)
            .args(["lock", "--seconds", "4"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let locked = self.until("the session to lock", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| st.locked)
        });
        let refused = matches!(
            Socket::connect_to(&self.socket)
                .and_then(|mut s| s.send(&Request::Action(Action::Overview))),
            Ok(Err(_))
        );
        std::thread::sleep(Duration::from_millis(500));
        self.shot("locked");
        let status = child.wait().map_err(|e| e.to_string())?;
        let mut said = String::new();
        if let Some(mut out) = child.stderr.take() {
            let _ = out.read_to_string(&mut said);
        }
        let unlocked = self.until("the session to unlock", Duration::from_secs(3), |s| {
            s.state().ok().filter(|st| !st.locked)
        });
        self.settle();
        self.shot("unlocked");
        locked?;
        unlocked?;
        if !status.success() {
            return Err(format!("the lock client: {status} {}", said.trim()));
        }
        if !refused {
            return Err("an IPC shell action went through while locked".into());
        }
        Ok(Done::Pass(format!(
            "{own}; ext-session-lock: locked, IPC actions refused, unlocked after 4 s"
        )))
    }

    /// The `lock` action locks with the own lock screen; logind's unlock lets it go.
    fn lock_own(&mut self) -> Result<String, String> {
        let state = self.state()?;
        let Some(session) = state.power.session.clone() else {
            return Ok("own lock not driven: no logind session would let it go".into());
        };
        let config = subline_config::file::read_or_empty(&subline_config::file::config_path())
            .unwrap_or_default();
        if !subline_config::Settings::parse(&config)
            .0
            .text("lock.command")
            .is_empty()
        {
            return Ok(
                "own lock not driven: lock.command is set, and logind does not let its client go"
                    .into(),
            );
        }
        self.send(&Request::Action(Action::Lock))?;
        let locked = self.until("the own lock shown", Duration::from_secs(5), |s| {
            s.state()
                .ok()
                .filter(|st| st.locked && st.power.lock == "locked")
        });
        let holder = locked.as_ref().ok().and_then(|st| st.power.holder.clone());
        std::thread::sleep(Duration::from_millis(300));
        self.shot("own-lock");
        self.logind_unlock()?;
        self.settle();
        locked?;
        match holder.as_deref() {
            Some("own") => Ok(format!(
                "own lock: locked, shown, let go by logind (session {session})"
            )),
            other => Err(format!(
                "the lock action was held by {other:?}, not the own lock (lock.command set?)"
            )),
        }
    }

    fn d_perf(&mut self) -> Step {
        let status = self.perf(PerfCommand::Status)?;
        self.save("perf-drive.json", &status);
        let ms = |us: u64| us as f64 / 1000.0;
        let detail = format!(
            "{} frames, gaps {:?}, build p99 {:.2} ms, render p99 {}, slow {} ({}), on a plane {} (format suits none {}, failed {})",
            status.frames,
            status.gaps,
            ms(status.build.p99_us),
            status
                .render
                .map_or("-".into(), |r| format!("{:.2} ms", ms(r.p99_us))),
            status.slow,
            status
                .culprits
                .iter()
                .map(|(n, c)| format!("{n} {c}"))
                .collect::<Vec<_>>()
                .join(", "),
            status.scanout[0],
            status.scanout[1],
            status.scanout[2]
        );
        // [잠정] more than one frame in twenty over its interval is felt.
        // A test compositor draws with pixman, often a debug build: its times say nothing of the device.
        if !self.drm()? {
            return Ok(Done::Info(format!("not the device's renderer: {detail}")));
        }
        if status.kept > 0 && status.slow * 20 > status.kept as u64 {
            return Err(format!("slow frames over 5%: {detail}"));
        }
        Ok(Done::Pass(detail))
    }

    fn d_restore(&mut self) -> Step {
        let mut notes = Vec::new();
        let mut errors = Vec::new();
        for id in std::mem::take(&mut self.opened) {
            if self.send(&Request::CloseWindow(id)).is_ok() {
                notes.push(format!("closed {id}"));
            }
        }
        std::thread::sleep(Duration::from_secs(1));
        for mut child in std::mem::take(&mut self.children) {
            if child.try_wait().ok().flatten().is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        self.server = None;
        let Some(initial) = self.initial.clone() else {
            return Ok(Done::Skip("nothing to restore".into()));
        };
        if self.state().is_ok_and(|s| s.locked) {
            errors.push("still locked".to_owned());
        }
        if let Err(e) = self.calm() {
            errors.push(e);
        }
        let _ = self.send(&Request::Grid(initial.grid_index + 1));
        let _ = self.send(&Request::Cell(initial.current_cell + 1));
        self.settle();
        if self.view()? != initial.view
            && matches!(
                (initial.view, self.view()?),
                (View::Home, View::Cell) | (View::Cell, View::Home)
            )
        {
            self.send(&Request::Action(Action::Home))?;
            self.settle();
        }
        if initial.view == View::Overview && self.view()? != View::Overview {
            self.send(&Request::Action(Action::Overview))?;
            self.until(
                "the overview it was found in",
                Duration::from_secs(3),
                |s| s.view().ok().filter(|v| *v == View::Overview),
            )
            .map_err(|e| errors.push(e))
            .ok();
            self.settle();
        }
        for (was, action, what) in [
            (initial.notifications, Action::Notifications, "the panel"),
            (
                initial.control_center,
                Action::ControlCenter,
                "control center",
            ),
        ] {
            if was {
                self.send(&Request::Action(action))?;
                self.settle();
                notes.push(format!("{what} open again"));
            }
        }
        if initial.dock && initial.view == View::Cell && !self.state()?.dock {
            let _ = self.send(&Request::Action(Action::ToggleDock));
            self.settle();
        }
        if let Some(key) = self.hangul_key.take() {
            if self.hangul_in_search {
                self.hangul_at_home(key)?;
            } else {
                self.keys(&[key])?;
            }
            notes.push("Hangul keys again".into());
        }
        if self.transform()? != self.initial_transform {
            errors.push(format!(
                "the panel is at {}, was {}",
                self.transform()?,
                self.initial_transform
            ));
        }
        if !self.perf_was_on {
            let _ = self.perf(PerfCommand::Off);
        }
        if initial.screen_off {
            self.send(&Request::ScreenPower(false))?;
        }
        let now = self.state()?;
        let windows = |s: &ShellState| -> Vec<u64> {
            let mut w: Vec<u64> = s.grids.iter().flat_map(|g| g.windows.clone()).collect();
            w.sort_unstable();
            w
        };
        if windows(&now) != windows(&initial) {
            errors.push(format!(
                "windows {:?}, were {:?}",
                windows(&now),
                windows(&initial)
            ));
        }
        if now.view != initial.view {
            errors.push(format!("view {:?}, was {:?}", now.view, initial.view));
        }
        for (now, was, what) in [
            (now.control_center, initial.control_center, "control center"),
            (now.notifications, initial.notifications, "the panel"),
            (now.osk_hangul, initial.osk_hangul, "Hangul keys"),
        ] {
            if now != was {
                errors.push(format!("{what} {now}, was {was}"));
            }
        }
        let session = state_home().join("subline/session.json");
        if let (Ok(a), Ok(b)) = (
            fs::read_to_string(self.out.join("session-before.json")),
            fs::read_to_string(&session),
        ) {
            let _ = fs::write(self.out.join("session-after.json"), &b);
            notes.push(if a == b {
                "session.json as it was".into()
            } else {
                "session.json differs (see session-before/after.json)".into()
            });
        }
        self.shot("restored");
        if errors.is_empty() {
            Ok(Done::Pass(notes.join(", ")))
        } else {
            Err(format!("{}; {}", errors.join("; "), notes.join(", ")))
        }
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

fn cpu_ticks(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Fields after the command name, which may hold spaces: utime and stime are 14th and 15th.
    let rest = &stat[stat.rfind(')')? + 2..];
    let fields: Vec<&str> = rest.split(' ').collect();
    Some(fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?)
}

fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u8>,
}

impl Image {
    /// How far the pixels stray from their mean, per channel.
    pub fn spread(&self) -> f64 {
        let n = self.rgb.len() as f64;
        let mean = self.rgb.iter().map(|&v| v as f64).sum::<f64>() / n;
        (self
            .rgb
            .iter()
            .map(|&v| (v as f64 - mean).powi(2))
            .sum::<f64>()
            / n)
            .sqrt()
    }

    pub fn mean_diff(&self, other: &Image) -> f64 {
        self.rgb
            .iter()
            .zip(&other.rgb)
            .map(|(a, b)| (*a as f64 - *b as f64).abs())
            .sum::<f64>()
            / self.rgb.len().max(1) as f64
    }
}

pub fn load_png(path: &Path) -> Result<Image, String> {
    let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("png too big")?];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let channels = info.color_type.samples();
    let rgb = buf[..info.buffer_size()]
        .chunks_exact(channels)
        .flat_map(|p| {
            if channels >= 3 {
                [p[0], p[1], p[2]]
            } else {
                [p[0]; 3]
            }
        })
        .collect();
    Ok(Image {
        w: info.width,
        h: info.height,
        rgb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_colours_are_dropped() {
        assert_eq!(
            strip_ansi("\u{1b}[2m2026\u{1b}[0m \u{1b}[33m WARN\u{1b}[0m x"),
            "2026  WARN x"
        );
    }
}

/// `loginctl <verb> <session>`, through sudo when logind asks for more than the user.
fn loginctl(verb: &str, session: &str) -> Result<(), String> {
    let ok = |c: &mut Command| {
        c.stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if ok(Command::new("loginctl").args([verb, session]))
        || ok(Command::new("sudo").args(["-n", "loginctl", verb, session]))
    {
        Ok(())
    } else {
        Err(format!("loginctl {verb} {session} failed"))
    }
}
