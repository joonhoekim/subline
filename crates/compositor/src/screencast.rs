//! Screen recording by a recorder on PATH (wf-recorder, through the screen copy protocol):
//! started on a display once its panels are out of the picture, stopped by SIGINT, told by a
//! notification once the file is written. `SUBLINE_RECORDER` names another program, or none
//! when empty.

use std::{ffi::OsString, path::PathBuf, time::Instant};

use smithay::{
    output::Output,
    reexports::calloop::channel,
    utils::{Logical, Rectangle},
};
use subline_i18n::tr;

use crate::state::Subline;

#[derive(Default)]
pub struct Screencast {
    /// The recorder, looked for once.
    program: Option<Option<OsString>>,
    /// To start on this display, or this part of it, once nothing of the shell's is over it.
    soon: Option<(Output, Option<Rectangle<i32, Logical>>)>,
    running: Option<Running>,
}

struct Running {
    pid: u32,
    since: Instant,
    /// The next whole second the tile's time is redrawn at, while control center shows it.
    wake: Option<Instant>,
}

fn program() -> Option<OsString> {
    match std::env::var_os("SUBLINE_RECORDER") {
        Some(p) if p.is_empty() => None,
        Some(p) => Some(p),
        None => subline_desktop::on_path("wf-recorder").then(|| "wf-recorder".into()),
    }
}

impl Screencast {
    pub fn available(&mut self) -> bool {
        self.program.get_or_insert_with(program).is_some()
    }

    /// Since when it records, if it does (or is about to).
    pub fn since(&self) -> Option<Option<Instant>> {
        match (&self.running, &self.soon) {
            (Some(r), _) => Some(Some(r.since)),
            (None, Some(_)) => Some(None),
            (None, None) => None,
        }
    }
}

impl Subline {
    /// The recording tile: stops what records, or asks what to record on the capture sheet.
    pub fn screencast_tile(&mut self) {
        if self.screencast.since().is_some() {
            self.screencast_stop();
        } else if self.screencast.available() {
            self.capture_mode_toggle(subline_ipc::CaptureKind::Video);
        }
    }

    pub fn screencast_stop(&mut self) {
        if let Some(running) = self.screencast.running.take() {
            // Safety: a plain signal to the child we started.
            unsafe { libc::kill(running.pid as i32, libc::SIGINT) };
        }
        self.screencast.soon = None;
        self.request_redraw();
    }

    /// Recording starts on `output`, or the part of it from its corner, once nothing of the
    /// shell's is over it.
    pub fn screencast_start_region(&mut self, output: Output, rect: Option<Rectangle<i32, Logical>>) {
        if self.screencast.since().is_some() || !self.screencast.available() {
            return;
        }
        self.screencast.soon = Some((output, rect));
        self.request_redraw();
    }

    pub fn screencast_tick(&mut self) {
        let shown = self.panels().any(|p| p.shown(crate::panel::PanelKind::ControlCenter));
        if let Some(running) = self.screencast.running.as_mut().filter(|_| shown)
            && running.wake.is_none_or(|w| w <= Instant::now())
        {
            let next = running.since + std::time::Duration::from_secs(running.since.elapsed().as_secs() + 1);
            running.wake = Some(next);
            self.wake_at(next);
        }
        let Some((output, rect)) = self.screencast.soon.clone() else { return };
        if self.displays.index(&output).is_some_and(|i| self.panel_of_display(i).kind.is_some()) || self.capture_mode.over(&output) {
            return;
        }
        self.screencast.soon = None;
        let Some(Some(program)) = self.screencast.program.clone() else { return };
        let path = crate::screenshot::user_dir("VIDEOS", "Videos").join("Screencasts").join(format!("Screencast from {}.mp4", crate::time::stamp()));
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut command = std::process::Command::new(&program);
        match rect {
            // wf-recorder's geometry is in the layout's logical pixels, as slurp gives it.
            Some(r) => command.arg("-g").arg(format!("{},{} {}x{}", output.current_location().x + r.loc.x, output.current_location().y + r.loc.y, r.size.w, r.size.h)),
            None => command.arg("-o").arg(output.name()),
        };
        let child = command.arg("-f").arg(&path).stdin(std::process::Stdio::null()).spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(err) => {
                tracing::warn!(%err, "screencast");
                self.screencast_done(path, false);
                return;
            }
        };
        tracing::info!(path = %path.display(), "screencast");
        let pid = child.id();
        self.screencast.running = Some(Running { pid, since: Instant::now(), wake: None });
        let (tx, rx) = channel::channel::<(PathBuf, bool)>();
        let _ = self.loop_handle.insert_source(rx, move |event, _, state| {
            if let channel::Event::Msg((path, ok)) = event {
                // Stopped and started again before it ended: the new one runs on.
                state.screencast.running.take_if(|r| r.pid == pid);
                state.screencast_done(path, ok);
            }
        });
        std::thread::spawn(move || {
            let ok = child.wait().is_ok_and(|s| s.success());
            let _ = tx.send((path, ok));
        });
        self.request_redraw();
    }

    fn screencast_done(&mut self, path: PathBuf, ok: bool) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let summary = if ok && path.exists() { tr!("screencast-saved") } else { tr!("screencast-failed") };
        self.notes_post(&tr!("screencast-app"), &summary, &name, None);
        self.request_redraw();
    }
}
