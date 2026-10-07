mod action;
mod handlers;
mod input;
mod ipc;
mod msg;
mod ribbon;
mod state;
mod winit;

use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

use crate::{ipc::IpcServer, state::Subline};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("msg") {
        return msg::run(&args[1..]);
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let mut event_loop: EventLoop<Subline> = EventLoop::try_new()?;
    let mut state = Subline::new(&mut event_loop, Display::new()?);
    winit::init(&mut event_loop, &mut state)?;

    let ipc = IpcServer::start(&event_loop.handle(), &state.socket_name.to_string_lossy())?;
    tracing::info!(wayland = ?state.socket_name, ipc = %ipc.path.display(), "listening");
    // Safety: still single-threaded here.
    unsafe {
        std::env::set_var("WAYLAND_DISPLAY", &state.socket_name);
        std::env::set_var(subline_ipc::SOCKET_ENV, &ipc.path);
    }
    state.ipc = Some(ipc);

    for command in args {
        if let Err(err) = std::process::Command::new("sh").arg("-c").arg(&command).spawn() {
            tracing::warn!(%command, %err, "spawn failed");
        }
    }

    event_loop.run(None, &mut state, |_| {})?;
    Ok(())
}
