//! `subline-check pen`: how long a pen's sample takes to reach the screen on the session at hand.
//! A window that takes the pen fills the display and inks a stroke sent over IPC (no tablet is
//! needed, and none is touched); each sample is followed to the vblank that showed its dot.

use std::{path::PathBuf, time::Duration};

use subline_ipc::{PenInput, PenKind, PerfCommand, PerfStatus, Request, Response, Socket};

#[path = "../../compositor/tests/common/pen.rs"]
#[allow(dead_code)]
mod window;

use window::{PenSpec, PenWindow};

pub const USAGE: &str = "usage: subline-check pen [--framed|--direct] [--hz N] [--secs S] [--json]
  a fullscreen window inks a circle drawn by a pen sent over IPC, N samples a second (133) for S seconds (3):
  --framed  the window inks at its frame callbacks, as a toolkit does
  --direct  it inks as each sample comes
  (both, one after the other, without either)";

fn send(request: Request) -> Result<Response, Box<dyn std::error::Error>> {
    Ok(Socket::connect()?.send(&request)??)
}

fn perf(command: PerfCommand) -> Result<PerfStatus, Box<dyn std::error::Error>> {
    match send(Request::Perf(command))? {
        Response::Perf(status) => Ok(status),
        other => Err(format!("unexpected {other:?}").into()),
    }
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        0.0
    } else {
        sorted[((sorted.len() - 1) as f64 * q).round() as usize]
    }
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (mut modes, mut hz, mut secs, mut json) = (Vec::new(), 133.0, 3.0, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--framed" => modes.push(true),
            "--direct" => modes.push(false),
            "--hz" => hz = args.next().and_then(|v| v.parse().ok()).ok_or(USAGE)?,
            "--secs" => secs = args.next().and_then(|v| v.parse().ok()).ok_or(USAGE)?,
            "--json" => json = true,
            _ => return Err(USAGE.into()),
        }
    }
    if modes.is_empty() {
        modes = vec![true, false];
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or("no XDG_RUNTIME_DIR")?;
    let wayland = PathBuf::from(runtime)
        .join(std::env::var_os("WAYLAND_DISPLAY").ok_or("no WAYLAND_DISPLAY")?);
    let pen = |kind: PenKind, at: (f64, f64), pressure: f64| {
        let stamp = window::monotonic().as_micros() as u64;
        let _ = send(Request::Pen(PenInput {
            kind,
            at: [at.0, at.1],
            pressure,
            tilt: [0.0; 2],
            eraser: false,
            time_us: Some(stamp),
        }));
        stamp
    };
    for framed in modes {
        let app = "subline-check.pen";
        let window = PenWindow::open(
            &wayland,
            app,
            0xffffffff,
            PenSpec {
                framed,
                fullscreen: true,
                ..Default::default()
            },
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let Response::State(state) = send(Request::State)? else {
                return Err("no state".into());
            };
            let focused = state.cells.iter().flat_map(|w| &w.tiles).any(|c| {
                Some(c.window.id) == state.focused_window && c.window.app_id.as_deref() == Some(app)
            });
            if focused && !state.animating {
                break;
            }
            if std::time::Instant::now() > deadline {
                return Err("the pen window did not get the focus".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(300));
        perf(PerfCommand::On)?;
        perf(PerfCommand::Reset)?;
        let mut took = window::circle(&pen, &window, hz, secs);
        let status = perf(PerfCommand::Status)?;
        perf(PerfCommand::Off)?;
        drop(window);
        took.sort_by(f64::total_cmp);
        let refresh = status.refresh_us as f64 / 1000.0;
        let q = |p: f64| quantile(&took, p);
        if json {
            println!(
                "{}",
                serde_json::json!({
                    "framed": framed, "samples": took.len(), "refresh_ms": refresh,
                    "sent_to_shown_ms": { "p50": q(0.5), "p90": q(0.9), "p99": q(0.99), "max": q(1.0) },
                    "status": status,
                })
            );
            continue;
        }
        println!(
            "pen, a window that inks {}: {} samples at {hz} Hz, refresh {refresh:.2} ms",
            if framed {
                "at its frame callbacks"
            } else {
                "as each sample comes"
            },
            took.len()
        );
        println!(
            "  sent > shown   p50 {:>6.2}  p90 {:>6.2}  p99 {:>6.2}  max {:>6.2} ms   ({:.2} / {:.2} / {:.2} frames)",
            q(0.5),
            q(0.9),
            q(0.99),
            q(1.0),
            q(0.5) / refresh,
            q(0.9) / refresh,
            q(0.99) / refresh
        );
        if let Some(i) = &status.input {
            let ms = |us: u64| us as f64 / 1000.0;
            for (name, p) in [
                ("event>read", &i.read),
                ("read>flush", &i.flush),
                ("flush>commit", &i.commit),
                ("commit>shown", &i.shown),
            ] {
                println!(
                    "  {name:<13}  p50 {:>6.2}  p90 {:>6.2}  p99 {:>6.2}  max {:>6.2} ms",
                    ms(p.p50_us),
                    ms(p.p90_us),
                    ms(p.p99_us),
                    ms(p.max_us)
                );
            }
        }
        let lead = match status.lead_us {
            Some((lead, margin)) => format!(
                "a frame is begun {:.2} ms before its vblank (margin {:.2} ms)",
                lead as f64 / 1000.0,
                margin as f64 / 1000.0
            ),
            None => "no lead told".into(),
        };
        println!(
            "  frames {}, missed {}, on a plane {} (direct scanout); gaps {:?}; {lead}",
            status.frames, status.missed, status.scanout[0], status.gaps
        );
    }
    Ok(())
}
