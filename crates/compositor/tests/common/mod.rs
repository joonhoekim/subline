#![allow(dead_code)]

pub mod client;
pub mod keys;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use subline_ipc::{Action, Request, Response, ShellState, Socket};

pub const DYNAMIC: &str = "version = 1\n[workspaces]\nmode = \"dynamic\"\n";
pub const FIXED: &str = "version = 1\n[workspaces]\nmode = \"fixed\"\n";

/// A `subline --headless` process with its own XDG_RUNTIME_DIR. Touch is rotated the way the
/// traces in traces/ were held: landscape, bottom port up.
pub struct Compositor {
    child: Child,
    dir: PathBuf,
    pub wayland: PathBuf,
    pub ipc: PathBuf,
}

impl Compositor {
    pub fn start(size: &str) -> Self {
        Self::start_rotated(size, 90)
    }

    /// `rotation` is how the traces to be replayed were held (see each trace's note).
    pub fn start_rotated(size: &str, rotation: u32) -> Self {
        Self::start_with(size, rotation, &[], &[])
    }

    pub fn start_with(size: &str, rotation: u32, args: &[&str], envs: &[(&str, &Path)]) -> Self {
        Self::launch(size, rotation, args, envs, None)
    }

    /// Workspaces stacking downward, an empty one kept at the bottom, as they did before fixed ones.
    pub fn start_dynamic(size: &str, rotation: u32) -> Self {
        Self::start_configured(size, rotation, DYNAMIC)
    }

    /// A fixed number of workspaces stacked one above another, each a ribbon.
    pub fn start_fixed(size: &str, rotation: u32) -> Self {
        Self::start_configured(size, rotation, FIXED)
    }

    /// Starts with `config` as the settings file.
    pub fn start_configured(size: &str, rotation: u32, config: &str) -> Self {
        Self::launch(size, rotation, &[], &[], Some(config))
    }

    fn launch(size: &str, rotation: u32, args: &[&str], envs: &[(&str, &Path)], config: Option<&str>) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "subline-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        if let Some(config) = config {
            fs::create_dir_all(dir.join("subline")).unwrap();
            fs::write(dir.join("subline/config.toml"), config).unwrap();
        }
        let child = Command::new(env!("CARGO_BIN_EXE_subline"))
            .arg(format!("--headless={size}"))
            .arg(format!("--touch-rotation={rotation}"))
            .args(args)
            .env("XDG_STATE_HOME", &dir)
            .env("XDG_RUNTIME_DIR", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .envs(envs.iter().copied())
            .env_remove("WAYLAND_DISPLAY")
            .env_remove(subline_ipc::SOCKET_ENV)
            .env("RUST_LOG", std::env::var("SUBLINE_TEST_LOG").unwrap_or_else(|_| "warn".into()))
            .stdout(if std::env::var_os("SUBLINE_TEST_LOG").is_some() { Stdio::inherit() } else { Stdio::null() })
            .spawn()
            .unwrap();
        let mut compositor = Self { child, dir, wayland: PathBuf::new(), ipc: PathBuf::new() };
        let (wayland, ipc) = wait_for("sockets", || {
            let names: Vec<_> = fs::read_dir(&compositor.dir).ok()?.filter_map(|e| Some(e.ok()?.path())).collect();
            let find = |pred: &dyn Fn(&str) -> bool| {
                names.iter().find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(pred)).cloned()
            };
            Some((
                find(&|n| n.starts_with("wayland-") && !n.ends_with(".lock"))?,
                find(&|n| n.starts_with("subline.") && n.ends_with(".sock"))?,
            ))
        });
        compositor.wayland = wayland;
        compositor.ipc = ipc;
        compositor
    }

    pub fn send(&self, request: Request) -> Response {
        Socket::connect_to(&self.ipc).unwrap().send(&request).unwrap().unwrap()
    }

    pub fn state(&self) -> ShellState {
        match self.send(Request::State) {
            Response::State(state) => state,
            other => panic!("unexpected {other:?}"),
        }
    }

    pub fn tap(&self, at: (f64, f64)) {
        self.replay_finger(&[(0, at.0, at.1)]);
    }

    pub fn action(&self, action: Action) {
        self.send(Request::Action(action));
    }

    pub fn wait_still(&self) {
        wait_for("animations to settle", || (!self.state().animating).then_some(()));
    }

    /// Replays a one-finger trace given in screen-normalized points, (t_us, x, y), down to up.
    pub fn replay_finger(&self, points: &[(u64, f64, f64)]) {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = self.dir.join(format!("finger-{}.jsonl", N.fetch_add(1, Ordering::Relaxed)));
        let mut lines = vec![r#"{"subline_trace":1,"device":"test","size_mm":null}"#.to_owned()];
        for (i, &(t, x, y)) in points.iter().enumerate() {
            let kind = if i == 0 { "down" } else { "motion" };
            lines.push(format!(r#"{{"t_us":{t},"type":"{kind}","slot":0,"x":{x},"y":{y}}}"#));
            lines.push(format!(r#"{{"t_us":{t},"type":"frame"}}"#));
        }
        let t = points.last().unwrap().0 + 8000;
        lines.push(format!(r#"{{"t_us":{t},"type":"up","slot":0}}"#));
        lines.push(format!(r#"{{"t_us":{t},"type":"frame"}}"#));
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        self.send(Request::Replay { path });
    }

    /// Replays touch events given as (t_us, slot, "down" | "motion" | "up", (x, y)), each in its own frame.
    pub fn replay_events(&self, events: &[(u64, u32, &str, (f64, f64))]) {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = self.dir.join(format!("events-{}.jsonl", N.fetch_add(1, Ordering::Relaxed)));
        let mut lines = vec![r#"{"subline_trace":1,"device":"test","size_mm":null}"#.to_owned()];
        for &(t, slot, kind, (x, y)) in events {
            lines.push(match kind {
                "up" => format!(r#"{{"t_us":{t},"type":"up","slot":{slot}}}"#),
                _ => format!(r#"{{"t_us":{t},"type":"{kind}","slot":{slot},"x":{x},"y":{y}}}"#),
            });
            lines.push(format!(r#"{{"t_us":{t},"type":"frame"}}"#));
        }
        fs::write(&path, lines.join("\n") + "\n").unwrap();
        self.send(Request::Replay { path });
    }

    /// The output as it is drawn now.
    pub fn screenshot(&self) -> Shot {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = self.dir.join(format!("shot-{}.png", N.fetch_add(1, Ordering::Relaxed)));
        self.send(Request::Screenshot { path: path.clone() });
        let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(&path).unwrap())).read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        Shot { width: info.width as usize, rgba }
    }

    /// Waits for the compositor to exit by itself (the greeter does once a session starts).
    pub fn wait_exit(&mut self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if self.child.try_wait().ok().flatten().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn replay(&self, trace: &str) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../traces").join(trace);
        self.send(Request::Replay { path });
    }

    pub fn active_workspace(&self) -> usize {
        self.state().active_workspace
    }

    pub fn focused_app(&self) -> Option<String> {
        let state = self.state();
        let id = state.focused_window?;
        state.workspaces.iter().flat_map(|w| &w.columns).find(|c| c.window.id == id)?.window.app_id.clone()
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub struct Shot {
    width: usize,
    rgba: Vec<u8>,
}

impl Shot {
    /// The color of one logical pixel of a 1:1 output.
    pub fn pixel(&self, (x, y): (usize, usize)) -> [u8; 3] {
        let at = (y * self.width + x) * 4;
        [self.rgba[at], self.rgba[at + 1], self.rgba[at + 2]]
    }
}

pub fn wait_for<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn drag(from: (f64, f64), to: (f64, f64), ms: u64) -> Vec<(u64, f64, f64)> {
    let n = (ms / 16).max(1);
    (0..=n)
        .map(|i| {
            let f = i as f64 / n as f64;
            (i * 16_000, from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f)
        })
        .collect()
}
