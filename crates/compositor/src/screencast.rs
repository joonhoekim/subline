//! Screen recording by a recorder on PATH (wf-recorder, through the screen copy protocol):
//! started on a display once its panels are out of the picture, stopped by SIGINT, told by a
//! notification once the file is written. `SUBLINE_RECORDER` names another program, or none
//! when empty.

use std::{ffi::OsString, path::PathBuf, time::Instant};

use smithay::{
    output::Output,
    utils::{Logical, Rectangle},
};
use subline_i18n::tr;

use crate::state::Subline;

const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Default)]
pub struct Screencast {
    /// The recorder, once found.
    program: Option<Option<OsString>>,
    looked: Option<Instant>,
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

/// Where screen recordings are saved: `<Videos>/Screencasts`.
pub fn screencast_dir() -> std::path::PathBuf {
    crate::desktop::user_dir("VIDEOS", "Videos").join("Screencasts")
}

fn program() -> Option<OsString> {
    match std::env::var_os("SUBLINE_RECORDER") {
        Some(p) if p.is_empty() => None,
        Some(p) => Some(p),
        None => subline_desktop::on_path("wf-recorder").then(|| "wf-recorder".into()),
    }
}

impl Screencast {
    /// Looked for again every little while until found: one installed while the session runs
    /// is taken up. Control center asks every frame.
    pub fn available(&mut self) -> bool {
        let stale = self.looked.is_none_or(|at| at.elapsed() > LOOK_AGAIN);
        if !matches!(self.program, Some(Some(_))) && stale {
            self.program = Some(program());
            self.looked = Some(Instant::now());
        }
        matches!(self.program, Some(Some(_)))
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
    pub fn screencast_start_region(
        &mut self,
        output: Output,
        rect: Option<Rectangle<i32, Logical>>,
    ) {
        if self.screencast.since().is_some() || !self.screencast.available() {
            return;
        }
        self.screencast.soon = Some((output, rect));
        self.request_redraw();
    }

    pub fn screencast_tick(&mut self) {
        let shown = self
            .panels()
            .any(|p| p.shown(crate::panel::PanelKind::ControlCenter));
        if let Some(running) = self.screencast.running.as_mut().filter(|_| shown)
            && running.wake.is_none_or(|w| w <= Instant::now())
        {
            let next = running.since
                + std::time::Duration::from_secs(running.since.elapsed().as_secs() + 1);
            running.wake = Some(next);
            self.wake_at(next);
        }
        let Some((output, rect)) = self.screencast.soon.clone() else {
            return;
        };
        if self
            .displays
            .index(&output)
            .is_some_and(|i| self.panel_of_display(i).kind.is_some())
            || self.capture_mode.over(&output)
        {
            return;
        }
        self.screencast.soon = None;
        let Some(Some(program)) = self.screencast.program.clone() else {
            return;
        };
        let video = Video::from_settings(&self.settings);
        let path = screencast_dir().join(format!(
            "Screencast from {}.{}",
            crate::time::stamp(),
            video.format
        ));
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut command = std::process::Command::new(&program);
        match rect {
            // wf-recorder's geometry is in the layout's logical pixels, as slurp gives it.
            Some(r) => command.arg("-g").arg(format!(
                "{},{} {}x{}",
                output.current_location().x + r.loc.x,
                output.current_location().y + r.loc.y,
                r.size.w,
                r.size.h
            )),
            None => command.arg("-o").arg(output.name()),
        };
        let audio = match video.audio {
            // PulseAudio's name for the default output's monitor, which PipeWire's pulse server keeps.
            "system" => Some(Some("@DEFAULT_MONITOR@".to_owned())),
            "microphone" => Some(None),
            _ => None,
        };
        // Safety: signal() only changes the child's own disposition and is async-signal-safe.
        // A recorder started under an ignored SIGINT could not be stopped by it.
        unsafe {
            use std::os::unix::process::CommandExt;
            command.pre_exec(|| {
                libc::signal(libc::SIGINT, libc::SIG_DFL);
                Ok(())
            });
        }
        let child = command
            .args(video.args(audio))
            .arg("-f")
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .spawn();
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
        self.screencast.running = Some(Running {
            pid,
            since: Instant::now(),
            wake: None,
        });
        let tx = crate::state::to_loop(&self.loop_handle, move |state, (path, ok)| {
            // Stopped and started again before it ended: the new one runs on.
            state.screencast.running.take_if(|r| r.pid == pid);
            state.screencast_done(path, ok);
        });
        std::thread::spawn(move || {
            let ok = child.wait().is_ok_and(|s| s.success());
            let _ = tx.send((path, ok));
        });
        self.request_redraw();
    }

    fn screencast_done(&mut self, path: PathBuf, ok: bool) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let summary = if ok && path.exists() {
            tr!("screencast-saved")
        } else {
            tr!("screencast-failed")
        };
        self.notes_post(&tr!("screencast-app"), &summary, &name, None);
        self.request_redraw();
    }
}

/// How a recording is encoded, as the settings say.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Video {
    /// mp4, mkv or webm: the file's extension, which picks the muxer.
    pub format: &'static str,
    pub quality: &'static str,
    /// Frames per second held; 0 for a frame whenever the screen changes.
    pub fps: u32,
    pub audio: &'static str,
}

impl Video {
    pub fn from_settings(settings: &subline_config::Settings) -> Self {
        Self {
            format: settings.choice("capture.video_format"),
            quality: settings.choice("capture.video_quality"),
            fps: settings.number("capture.video_fps").round() as u32,
            audio: settings.choice("capture.video_audio"),
        }
    }

    /// wf-recorder's arguments for it: the codec and its constant quality, the frame rate, and
    /// the sound, `Some(None)` the default input's, `Some(Some(device))` that device's.
    pub fn args(&self, audio: Option<Option<String>>) -> Vec<String> {
        let webm = self.format == "webm";
        // CRF: lower is sharper. VP9's scale runs higher than H.264's for the same look.
        let crf = match (webm, self.quality) {
            (false, "high") => 18,
            (false, "small") => 28,
            (false, _) => 23,
            (true, "high") => 24,
            (true, "small") => 40,
            (true, _) => 32,
        };
        let mut args: Vec<String> = if webm {
            // Real time: VP9 at its default speed cannot keep up with a screen.
            [
                "-c",
                "libvpx-vp9",
                "-p",
                "deadline=realtime",
                "-p",
                "cpu-used=8",
                "-p",
                "b=0",
            ]
            .map(String::from)
            .to_vec()
        } else {
            ["-c", "libx264", "-p", "preset=veryfast"]
                .map(String::from)
                .to_vec()
        };
        args.extend([
            "-x".into(),
            "yuv420p".into(),
            "-p".into(),
            format!("crf={crf}"),
        ]);
        if self.fps > 0 {
            args.extend(["-r".into(), self.fps.to_string()]);
        }
        if let Some(device) = audio {
            args.push(match device {
                Some(device) => format!("--audio={device}"),
                None => "--audio".into(),
            });
            args.extend(["-C".into(), if webm { "libopus" } else { "aac" }.into()]);
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_make_wf_recorders_arguments() {
        let video = Video {
            format: "mp4",
            quality: "normal",
            fps: 0,
            audio: "none",
        };
        assert_eq!(
            video.args(None).join(" "),
            "-c libx264 -p preset=veryfast -x yuv420p -p crf=23"
        );
        let video = Video {
            format: "webm",
            quality: "high",
            fps: 30,
            audio: "system",
        };
        assert_eq!(
            video
                .args(Some(Some("alsa_output.pci.monitor".into())))
                .join(" "),
            "-c libvpx-vp9 -p deadline=realtime -p cpu-used=8 -p b=0 -x yuv420p -p crf=24 -r 30 --audio=alsa_output.pci.monitor -C libopus"
        );
        let video = Video {
            format: "mkv",
            quality: "small",
            fps: 0,
            audio: "microphone",
        };
        assert!(
            video
                .args(Some(None))
                .join(" ")
                .ends_with("-p crf=28 --audio -C aac")
        );
    }
}
