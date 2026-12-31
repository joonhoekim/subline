mod accent;
mod access;
mod action;
mod arrange;
mod attention;
mod awake;
mod backend;
mod bake;
mod brightness;
mod candidates;
mod capture;
mod capture_mode;
mod chooser;
mod clipboard;
mod color;
mod control_center;
mod countdowns;
mod cursor;
mod displays;
mod dnd;
mod dock;
mod draw;
mod drawer;
mod edge_mode;
mod empty;
mod empty_art;
mod feedback;
mod field;
mod floating;
mod focus;
mod fonts;
mod found;
mod frame;
mod fullscreen;
mod geom;
mod gesture;
mod glass;
mod gpu;
mod greetd;
mod greeter;
mod grids;
mod hanja;
mod haptics;
mod headless;
mod home;
mod i18n;
mod icons;
mod input;
mod input_pad;
mod invariants;
mod ipc;
mod keyboard_focus;
mod languages;
mod latency;
mod launch;
mod launches;
mod layers;
mod listening;
mod lock;
mod log;
mod looks;
mod mem;
mod moves;
mod msg;
mod notify;
mod ongoing;
mod open;
mod osd;
mod osk;
mod outputs;
mod overview;
mod pacing;
mod panel;
mod parts;
mod perf;
mod picker;
mod pip;
mod portal;
mod power;
mod preset;
mod priority;
mod protocols;
mod providers;
mod record;
mod render;
mod restart;
mod rotation;
mod scene;
mod screencast;
mod screenshot;
mod session;
mod session_env;
mod settings;
mod shader;
mod sharp;
mod shell;
mod ssh_menu;
mod state;
mod status;
mod surfaces;
mod suspended;
mod switcher;
mod symbols;
mod text;
mod tile;
mod tiles;
mod top_bar;
mod touch;
mod tour;
mod transform;
mod turn;
mod typed;
mod udev;
mod user_shader;
mod wallpaper;
mod window_fades;
mod xwayland;

use smithay::reexports::{calloop::EventLoop, wayland_server::Display};
use subline_desktop::{self as desktop, picture, terminal, theme, time};
use subline_layout::{self as layout, bsp};
use subline_look as look;
use subline_motion as motion;

use crate::{
    backend::Backend,
    ipc::IpcServer,
    state::{State, Subline},
};

const USAGE: &str = "usage: subline [--headless[=WxH[,WxH[@scale]...]] [--gpu[=/dev/dri/renderDN]] | --drm [--rotation=0|90|180|270] [--drm-device=PATH] [--seat=NAME]] [--greeter] [--notifications] [--system-services] [--session] [--no-session-env] [--scale=F] [--touch-rotation=0|90|180|270] [--physical-keyboard] [command ...]
       subline msg ...
       subline record ...
       subline config schema [--json] | check [file]
       subline cursor list | check FOLDER | export NAME --to xcursor|windows|macos [FOLDER]";

/// A session runs the settings app found beside its own binary, and `subline` itself from there:
/// those of the build it is (a development build's, `tools/dev/swap.sh`) before whatever PATH has.
///
/// # Safety
/// As `std::env::set_var`: while nothing else runs.
unsafe fn beside_on_path() {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(std::path::Path::to_path_buf))
    else {
        return;
    };
    if !dir.join("subline-settings").is_file() {
        return;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if std::env::split_paths(&path)
        .next()
        .is_some_and(|first| first == dir)
    {
        return;
    }
    if let Ok(joined) =
        std::env::join_paths(std::iter::once(dir).chain(std::env::split_paths(&path)))
    {
        unsafe { std::env::set_var("PATH", joined) };
    }
}

/// A subcommand's end: what went wrong as text for a person (`main`'s own return would print it
/// quoted, as Debug), and its exit status.
fn told(result: Result<(), Box<dyn std::error::Error>>) -> Result<(), Box<dyn std::error::Error>> {
    if let Err(err) = result {
        eprintln!("{err}");
        std::process::exit(1);
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("msg") => return told(msg::run(&args[1..])),
        Some("record") => return told(record::run(&args[1..])),
        Some("config") => return told(settings::run(&args[1..])),
        Some("cursor") => {
            return told(match subline_cursor::command::run(&args[1..]) {
                Ok(text) => {
                    println!("{text}");
                    Ok(())
                }
                Err(why) => Err(why.into()),
            });
        }
        _ => {}
    }
    // Safety: no other thread yet.
    unsafe { restart::remember() };
    let args = Args::parse(args)?;
    let (listening, taken) = Subline::listen()?;
    // Safety: no other thread yet; the log's is the first.
    let x11 = unsafe { export_env(&args, &listening.name().to_string_lossy()) };

    log::init();
    if let Some(err) = taken {
        tracing::warn!(err);
    }
    let result = run(args, listening, x11);
    log::flush();
    result
}

/// What this process's environment says for its children (and for itself, as PATH), set once
/// before any thread runs: `wayland` is the display, the IPC socket beside it; a session's own
/// (`session_env::export`). The X display a session's xwayland-satellite is to serve.
///
/// # Safety
/// As `std::env::set_var`: while nothing else runs.
unsafe fn export_env(args: &Args, wayland: &str) -> Option<String> {
    debug_assert_eq!(
        std::fs::read_dir("/proc/self/task").map_or(1, Iterator::count),
        1,
        "the environment is set before any thread runs"
    );
    unsafe {
        std::env::set_var("WAYLAND_DISPLAY", wayland);
        std::env::set_var(subline_ipc::SOCKET_ENV, ipc::path_for(wayland));
        if args.drm && !args.greeter {
            beside_on_path();
            session_env::export()
        } else {
            None
        }
    }
}

fn run(
    args: Args,
    listening: listening::Listening,
    x11: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(socket) = restart::restarted() {
        tracing::info!(socket, passed = listening.passed, "restarted");
        restart::adopt();
    }

    if args.drm {
        priority::raise();
    }

    let mut event_loop: EventLoop<State> = EventLoop::try_new()?;
    let mut sub = Subline::new(&mut event_loop, Display::new()?, listening);
    if let Some(rotation) = args.touch_rotation {
        sub.rotation.current = rotation;
    }
    sub.input.keyboard_plugged = args.physical_keyboard;
    sub.scale_given = args.scale;
    sub.input.keyboard_attached = args.physical_keyboard;
    let seat = args.place.seat.clone().unwrap_or_else(|| "seat0".into());
    let backend = match &args.headless {
        Some(_) => match &args.gpu {
            Some(node) => Backend::Headless(headless::Headless::gpu(
                &mut sub,
                &headless::render_node(node.as_deref())?,
            )?),
            None => Backend::Headless(Default::default()),
        },
        None => udev::init(
            &mut event_loop,
            &mut sub,
            args.place.clone(),
            args.rotation,
            args.scale.unwrap_or(2.0),
        )?,
    };
    sub.caps = backend.caps();
    sub.frames_each_minute()?;
    // Only the device has a sensor: a headless one turns as it is told.
    if sub.caps.drm {
        sub.rotation_sensor_watch();
    }
    // A glass look waits to know whether the GPU draws.
    sub.look_follow();
    if sub.caps.haptics {
        sub.feedback.haptics = haptics::Haptics::open(
            &seat,
            sub.settings.number("haptics.strength"),
            sub.settings.number("haptics.key_strength"),
        );
    }
    let mut state = State { backend, sub };
    if args.drm && args.place.seat.is_none() {
        state.sub.launched.output = launch::Output::Journal;
    }
    match &args.headless {
        Some(outputs) => headless::start(&mut state, outputs, args.scale.unwrap_or(1.0)),
        None => udev::start(&mut state)?,
    }
    let manager = start_shell(&mut state, &event_loop, &args, x11.as_deref())?;

    for command in &args.commands {
        if let Err(err) = state.sub.launched.output.shell(command).spawn() {
            tracing::warn!(%command, %err, "spawn failed");
        }
    }

    event_loop.run(None, &mut state, |state| {
        state.foreign_toplevels_tick();
        state.input_flush();
        state.redraw_queued();
        state.suspended_follow();
        state.loop_turned();
    })?;
    if let Some(manager) = manager {
        session_env::stop(manager, state.restart_requested);
    }
    if state.restart_requested {
        let socket = state.socket_name.clone();
        let seat = state.backend.seat_source();
        let locked = state.lock.locked();
        let kept = restart::Sockets {
            display: state.listening.take().and_then(listening::Listening::keep),
            ipc: state.ipc.take().and_then(IpcServer::keep),
        };
        let carried = state.carried();
        restart::run(socket, locked, kept, &carried, move || {
            drop(state);
            // Sources that hold the loop's handle keep it alive: the seat is let go by hand.
            if let Some(token) = seat {
                event_loop.handle().remove(token);
            }
            drop(event_loop);
        });
    }
    Ok(())
}

/// The shell's own services on a backend that is up, in the order they need each other: the
/// settings and system values, the IPC socket and the environment that names it, notifications
/// and the portal, power, the login screen or the session and its arrangement. The session's
/// environment manager, if this is a session.
fn start_shell(
    state: &mut State,
    event_loop: &EventLoop<'static, State>,
    args: &Args,
    x11: Option<&str>,
) -> Result<Option<session_env::Manager>, Box<dyn std::error::Error>> {
    let handle = event_loop.handle();
    state.settings_watch(&handle);
    state.providers_start(&handle);
    if !args.greeter {
        state.accent.tell = true;
        state.accent_tell();
        state.access_apply();
        state.fonts_tell();
    }
    if !args.greeter && (args.drm || std::env::var_os("SUBLINE_SHARED_LOOKS").is_some()) {
        state.looks.share = Some(looks::shared_dir());
        state.look_share();
    }

    let ipc = IpcServer::start(&handle, &state.socket_name.to_string_lossy())?;
    tracing::info!(wayland = ?state.socket_name, ipc = %ipc.path.display(), passed = ipc.passed(), "listening");
    state.ipc = Some(ipc);
    if (args.drm || args.notifications) && !args.greeter {
        state.notes.bus.serve = true;
        state.notes_follow();
        state.portal_start();
        state.providers_tray_start();
    }
    if (args.headless.is_none() || args.system_services) && !args.greeter {
        state.providers_control_start();
    }
    // Headless with --notifications runs on a test's own session bus.
    if (args.headless.is_none() || args.notifications) && !args.greeter {
        state.providers_media_start();
    }
    if !args.greeter {
        state.providers_calendar_start();
        // A second instance on a seat of its own (a check on vkms) leaves logind to the session's.
        state.power_start(
            args.drm || args.headless.is_some(),
            args.drm && args.place.seat.is_none(),
        );
        if restart::restarted_locked() {
            state.power_event(subline_power::Event::Lock);
        }
        state.countdowns_start();
    }
    if args.greeter {
        state.power_greeter(args.headless.is_none() && args.place.seat.is_none());
        state.greeter_start();
    }
    let manager = (args.drm && !args.greeter).then(|| session_env::manager(args.no_session_env));
    if let Some(manager) = manager {
        session_env::start(manager, &state.socket_name, x11);
    }

    let carried = restart::carried();
    if !args.greeter {
        state.clipboard_carried(carried.clipboard);
    }
    if (args.drm || args.session) && !args.greeter {
        let restore = state.settings.flag("session.restore");
        state.comings_carried(carried.windows);
        state.session_start(restore);
    }
    if !args.greeter {
        state.tour_offer();
    }
    Ok(manager)
}

/// A display `--headless` asks for: its size in px, and its scale if given.
type HeadlessDisplay = ((i32, i32), Option<f64>);

/// What the command line asks for; the rest of it are commands to start.
#[derive(Default)]
struct Args {
    /// The displays' sizes and scales: the first is the built-in panel, more are monitors to the
    /// right of it.
    headless: Option<Vec<HeadlessDisplay>>,
    /// Headless, drawn on a GPU's render node (this one, or one found) instead of the CPU.
    gpu: Option<Option<String>>,
    touch_rotation: Option<rotation::Rotation>,
    scale: Option<f64>,
    drm: bool,
    rotation: rotation::Rotation,
    /// A card and a seat other than the session's: a test instance on vkms.
    place: udev::Place,
    /// The login screen for greetd; on the device unless --headless says otherwise.
    greeter: bool,
    /// The notification server, which a --drm session runs anyway.
    notifications: bool,
    /// The system's services and their commands, which a session runs anyway; headless only on a
    /// test's own system bus.
    system_services: bool,
    /// Saving and restoring the arrangement, which a --drm session does anyway.
    session: bool,
    /// A --drm session leaves systemd's and D-Bus's environment to whatever started it.
    no_session_env: bool,
    /// Without libinput (headless) no keyboard is seen; this says one is there.
    physical_keyboard: bool,
    commands: Vec<String>,
}

impl Args {
    fn parse(mut args: Vec<String>) -> Result<Self, String> {
        let mut a = Args::default();
        while args.first().is_some_and(|a| a.starts_with("--")) {
            let flag = args.remove(0);
            match flag.split_once('=').unwrap_or((&flag, "")) {
                ("--headless", "") => a.headless = Some(vec![((1520, 952), None)]),
                ("--headless", sizes) => {
                    a.headless = Some(
                        sizes
                            .split(',')
                            .map(parse_display)
                            .collect::<Result<_, _>>()?,
                    )
                }
                ("--gpu", "") => a.gpu = Some(None),
                ("--gpu", node) => a.gpu = Some(Some(node.to_owned())),
                ("--touch-rotation", r) => {
                    a.touch_rotation = Some(rotation::Rotation::parse(r).ok_or(USAGE)?)
                }
                ("--scale", s) => a.scale = Some(s.parse().map_err(|_| USAGE)?),
                ("--drm", "") => a.drm = true,
                ("--greeter", "") => a.greeter = true,
                ("--notifications", "") => a.notifications = true,
                ("--system-services", "") => a.system_services = true,
                ("--session", "") => a.session = true,
                ("--no-session-env", "") => a.no_session_env = true,
                ("--rotation", r) => a.rotation = rotation::Rotation::parse(r).ok_or(USAGE)?,
                ("--drm-device", path) if !path.is_empty() => a.place.device = Some(path.into()),
                ("--seat", seat) if !seat.is_empty() => a.place.seat = Some(seat.into()),
                ("--physical-keyboard", "") => a.physical_keyboard = true,
                _ => return Err(USAGE.into()),
            }
        }
        if a.gpu.is_some() && a.headless.is_none() {
            return Err(USAGE.into());
        }
        if a.headless.is_none() && !a.drm && !a.greeter {
            return Err(USAGE.into());
        }
        if a.headless.is_some()
            && a.system_services
            && std::env::var_os("DBUS_SYSTEM_BUS_ADDRESS").is_none()
        {
            return Err(
                "--system-services headless needs DBUS_SYSTEM_BUS_ADDRESS: a bus of its own".into(),
            );
        }
        a.commands = args;
        Ok(a)
    }
}

/// `WxH` or `WxH@scale`.
fn parse_display(s: &str) -> Result<HeadlessDisplay, String> {
    let (size, scale) = match s.split_once('@') {
        Some((size, scale)) => (
            size,
            Some(scale.parse().map_err(|_| format!("bad scale {scale}"))?),
        ),
        None => (s, None),
    };
    Ok((parse_size(size)?, scale))
}

fn parse_size(s: &str) -> Result<(i32, i32), String> {
    let (w, h) = s
        .split_once('x')
        .ok_or_else(|| format!("bad size {s}, want WxH"))?;
    Ok((
        w.parse().map_err(|_| format!("bad width {w}"))?,
        h.parse().map_err(|_| format!("bad height {h}"))?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args, String> {
        Args::parse(line.split_whitespace().map(str::to_owned).collect())
    }

    #[test]
    fn the_command_line_is_read() {
        let a = parse(
            "--headless=1520x952,1920x1080@1.5 --gpu --session --touch-rotation=90 foot -e htop",
        )
        .unwrap();
        assert_eq!(
            a.headless,
            Some(vec![((1520, 952), None), ((1920, 1080), Some(1.5))])
        );
        assert_eq!(
            (a.gpu.clone(), a.session, a.touch_rotation),
            (Some(None), true, Some(rotation::Rotation::Rot90))
        );
        assert_eq!(
            a.commands,
            ["foot", "-e", "htop"],
            "what follows the flags is to run"
        );
        let a = parse("--greeter --seat=seat-check --drm-device=/dev/dri/card9").unwrap();
        assert_eq!(
            (a.place.seat.as_deref(), a.place.device.as_deref()),
            (
                Some("seat-check"),
                Some(std::path::Path::new("/dev/dri/card9"))
            )
        );
        assert!(parse("--gpu").is_err(), "a GPU only headless");
        assert!(parse("--scale=big").is_err());
        assert!(parse("--fly").is_err());
        assert!(parse("foot").is_err(), "the device or headless, said");
    }
}
