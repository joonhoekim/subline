mod accent;
mod action;
mod backend;
mod bake;
mod bsp;
mod control_center;
mod cursor;
mod desktop;
mod displays;
mod dock;
mod draw;
mod empty;
mod gesture;
mod field;
mod focus;
mod frame;
mod greetd;
mod greeter;
mod grids;
mod handlers;
mod haptics;
mod home;
mod icons;
mod headless;
mod indicator;
mod input;
mod invariants;
mod launch;
mod ipc;
mod motion;
mod msg;
mod notify;
mod osd;
mod osk;
mod output_management;
mod outputs;
mod overview;
mod panel;
mod perf;
mod picture;
mod record;
mod render;
mod ribbon;
mod power;
mod providers;
mod rotation;
mod screenshot;
mod session;
mod settings;
mod shell;
mod sound;
mod strip;
mod text;
mod theme;
mod text_input;
mod tiles;
mod time;
mod transform;
mod turn;
mod state;
mod udev;
mod wallpaper;
mod winit;
mod xwayland;

use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

use crate::{
    backend::Backend,
    ipc::IpcServer,
    state::{State, Subline},
};

const USAGE: &str = "usage: subline [--headless[=WxH[,WxH[@scale]...]] | --drm [--rotation=0|90|180|270]] [--greeter] [--notifications] [--session] [--scale=F] [--touch-rotation=0|90|180|270] [--fullscreen] [--physical-keyboard] [command ...]
       subline msg ...
       subline record ...
       subline config schema [--json] | check [file]";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("msg") => return msg::run(&args[1..]),
        Some("record") => return record::run(&args[1..]),
        Some("config") => return settings::run(&args[1..]),
        _ => {}
    }
    let (mut headless, mut touch_rotation, mut fullscreen, mut scale) = (None, None, false, None);
    let (mut drm, mut rotation) = (false, rotation::Rotation::Normal);
    let (mut greeter, mut notifications, mut session) = (false, false, false);
    let mut physical_keyboard = false;
    while args.first().is_some_and(|a| a.starts_with("--")) {
        let flag = args.remove(0);
        match flag.split_once('=').unwrap_or((&flag, "")) {
            ("--headless", "") => headless = Some(vec![((1520, 952), None)]),
            // The first is the built-in panel; more are monitors to the right of it.
            ("--headless", sizes) => headless = Some(sizes.split(',').map(parse_display).collect::<Result<_, _>>()?),
            ("--touch-rotation", r) => touch_rotation = Some(rotation::Rotation::parse(r).ok_or(USAGE)?),
            ("--fullscreen", "") => fullscreen = true,
            ("--scale", s) => scale = Some(s.parse().map_err(|_| USAGE)?),
            ("--drm", "") => drm = true,
            // The login screen for greetd; on the device unless --headless says otherwise.
            ("--greeter", "") => greeter = true,
            // The notification server, which a --drm session runs anyway.
            ("--notifications", "") => notifications = true,
            // Saving and restoring the arrangement, which a --drm session does anyway.
            ("--session", "") => session = true,
            ("--rotation", r) => rotation = rotation::Rotation::parse(r).ok_or(USAGE)?,
            // Without libinput (nested, headless) no keyboard is seen; this says one is there.
            ("--physical-keyboard", "") => physical_keyboard = true,
            _ => return Err(USAGE.into()),
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let mut event_loop: EventLoop<State> = EventLoop::try_new()?;
    let mut sub = Subline::new(&mut event_loop, Display::new()?);
    if let Some(rotation) = touch_rotation {
        sub.rotation.current = rotation;
    }
    sub.keyboard_attached = physical_keyboard;
    let backend = match headless {
        Some(_) => Backend::Headless(Default::default()),
        None if drm || greeter => udev::init(&mut event_loop, &mut sub, rotation, scale.unwrap_or(2.0))?,
        None => winit::init(&mut event_loop, fullscreen)?,
    };
    sub.caps = backend.caps();
    if sub.caps.haptics {
        sub.haptics = haptics::Haptics::open();
    }
    if sub.caps.nested {
        // The host compositor grabs Super combinations before they reach the nested window.
        sub.keys.mod_key = action::ModKey::Alt;
    }
    let mut state = State { backend, sub };
    match headless {
        Some(ref outputs) => headless::start(&mut state, outputs, scale.unwrap_or(1.0)),
        None if drm || greeter => udev::start(&mut state)?,
        None => winit::start(&mut state),
    }

    let handle = event_loop.handle();
    state.settings_watch(&handle);
    state.outputs_watch(&handle);
    state.providers_start(&handle);
    if !greeter {
        state.accent.tell = true;
        state.accent_tell();
    }

    let ipc = IpcServer::start(&event_loop.handle(), &state.socket_name.to_string_lossy())?;
    tracing::info!(wayland = ?state.socket_name, ipc = %ipc.path.display(), "listening");
    // Safety: still single-threaded here.
    unsafe {
        std::env::set_var("WAYLAND_DISPLAY", &state.socket_name);
        std::env::set_var(subline_ipc::SOCKET_ENV, &ipc.path);
    }
    state.ipc = Some(ipc);
    if (drm || notifications) && !greeter {
        state.notes_start(&handle);
    }
    if headless.is_none() && !greeter {
        state.providers_control_start();
    }
    // Headless with --notifications runs on a test's own session bus.
    if (headless.is_none() || notifications) && !greeter {
        state.providers_media_start();
    }
    if drm && !greeter {
        state.power_start();
    }
    if greeter {
        state.greeter_start();
    } else if drm {
        // A session of its own: D-Bus-activated services (the portal above all, which GTK apps
        // wait on at startup) must find this display, not the desktop that ran before.
        unsafe { std::env::set_var("XDG_CURRENT_DESKTOP", "subline") };
        let mut env = vec![format!("WAYLAND_DISPLAY={}", state.socket_name.to_string_lossy()), "XDG_CURRENT_DESKTOP=subline".into(), "XDG_SESSION_DESKTOP=subline".into()];
        if let Some(x) = xwayland::start() {
            unsafe { std::env::set_var("DISPLAY", &x) };
            env.push(format!("DISPLAY={x}"));
        }
        let status = std::process::Command::new("dbus-update-activation-environment").arg("--systemd").args(&env).status();
        if !status.as_ref().is_ok_and(|s| s.success()) {
            tracing::warn!(?status, "could not update the D-Bus activation environment");
        }
        // Portals already running serve another display; stopped, they start again on demand.
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", "xdg-desktop-portal.service", "xdg-desktop-portal-gtk.service", "xdg-desktop-portal-gnome.service"])
            .status();
        // The desktop entries in autostart (systemd's generator honors OnlyShowIn/NotShowIn
        // against XDG_CURRENT_DESKTOP, set just above): the polkit agent among them.
        let _ = std::process::Command::new("systemctl").args(["--user", "start", "--no-block", "xdg-desktop-autostart.target"]).status();
    }

    if (drm || session) && !greeter {
        let restore = state.settings.flag("session.restore");
        state.session_start(restore);
    }

    for command in args {
        if let Err(err) = std::process::Command::new("sh").arg("-c").arg(&command).spawn() {
            tracing::warn!(%command, %err, "spawn failed");
        }
    }

    event_loop.run(None, &mut state, |state| {
        state.redraw_queued();
        state.loop_turned();
    })?;
    Ok(())
}

/// `WxH` or `WxH@scale`.
fn parse_display(s: &str) -> Result<((i32, i32), Option<f64>), String> {
    let (size, scale) = match s.split_once('@') {
        Some((size, scale)) => (size, Some(scale.parse().map_err(|_| format!("bad scale {scale}"))?)),
        None => (s, None),
    };
    Ok((parse_size(size)?, scale))
}

fn parse_size(s: &str) -> Result<(i32, i32), String> {
    let (w, h) = s.split_once('x').ok_or_else(|| format!("bad size {s}, want WxH"))?;
    Ok((w.parse().map_err(|_| format!("bad width {w}"))?, h.parse().map_err(|_| format!("bad height {h}"))?))
}
