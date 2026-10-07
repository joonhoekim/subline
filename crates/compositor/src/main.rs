mod action;
mod handlers;
mod input;
mod ribbon;
mod state;
mod winit;

use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

use crate::state::Subline;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let mut event_loop: EventLoop<Subline> = EventLoop::try_new()?;
    let mut state = Subline::new(&mut event_loop, Display::new()?);
    winit::init(&mut event_loop, &mut state)?;

    // Safety: still single-threaded here.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", &state.socket_name) };
    tracing::info!(socket = ?state.socket_name, "listening");

    for command in std::env::args().skip(1) {
        if let Err(err) = std::process::Command::new("sh").arg("-c").arg(&command).spawn() {
            tracing::warn!(%command, %err, "spawn failed");
        }
    }

    event_loop.run(None, &mut state, |_| {})?;
    Ok(())
}
