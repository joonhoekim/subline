use std::{
    fs,
    io::{Read, Write},
    process::{Command, Stdio},
    time::Duration,
};

use subline_ipc::{PerfCommand, Request, Response, ShellState};

use crate::live::{
    Live, have,
    image::load_png,
    output,
    report::{Done, Step},
    state_home,
};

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

impl Live {
    pub(super) fn q_version(&mut self) -> Step {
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

    pub(super) fn q_state(&mut self) -> Step {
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

    pub(super) fn q_outputs(&mut self) -> Step {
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

    pub(super) fn q_inputs(&mut self) -> Step {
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

    pub(super) fn q_screenshots(&mut self) -> Step {
        let outputs = self.outputs()?;
        let mut done = Vec::new();
        for o in outputs.iter().filter(|o| o.enabled) {
            let path = self.out.join(format!("quiet-{}.png", o.name));
            self.send(&Request::Screenshot {
                path: path.clone(),
                output: Some(o.name.clone()),
                rendition: subline_ipc::Rendition::Clean { cursor: true },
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

    pub(super) fn q_grim(&mut self) -> Step {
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
                rendition: subline_ipc::Rendition::Clean { cursor: true },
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

    pub(super) fn q_toplevels(&mut self) -> Step {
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

    pub(super) fn q_swayidle(&mut self) -> Step {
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

    pub(super) fn q_clipboard(&mut self) -> Step {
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
    pub(super) fn q_session(&mut self) -> Step {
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

    pub(super) fn q_journal(&mut self) -> Step {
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

    pub(super) fn q_idle_perf(&mut self) -> Step {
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
