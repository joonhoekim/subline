use subline_ipc::{
    PadLogCommand, PadLogStatus, PerfCommand, PerfStatus, PresetCommand, Request, Response,
    ShotTarget, Socket,
};

const USAGE: &str = "usage: subline msg help [--json]   (this; --json: the usage and the actions for a program to read)
       subline msg version|state|bindings|events|outputs|screenshot [--shown] <file.png> [display]|replay <trace.jsonl>|action <name>|cell <n>|grid <n>|send-to-grid <n>
       subline msg perform <binding>|drawer <n>|drawer-button <n> take-out|maximize|hide|close   (what a key bound to that does; a drawer of the state out or away, a button of its bar)
       subline msg output-set <name> [on|off] [mode WxH[@Hz]] [scale S] [transform normal|90|180|270|flipped[-90|-180|-270]] [position X,Y] [mirror NAME|none]
       subline msg perf on|off|status|reset|dump [file.jsonl]|overlay on|off
       subline msg mem [--json]   (where the compositor's memory is, now)
       subline msg pad-log on|off|status|dump [file.jsonl]   (the scrolls going on at the touchpad's edge)
       subline msg preset save [name] [--grid N]|load <name> [--grid N]|list|rm <name>|mv <name> <new name>   (grid arrangements kept by name)
       subline msg inputs|home-apps|home-menu|home-buttons|home-found|close-window <id>|focus-window <id>|screen on|off|sensor normal|left-up|bottom-up|right-up|rotation-lock on|off|toggle|switch lid|tablet-mode on|off|light <lux>|backlight [value]|input-pad on|off
       subline msg restart [binary]   (waits until the restarted compositor answers; into another binary if given)
       subline msg choose-share [--dmenu]   (the screen sharing picker; xdg-desktop-portal-wlr's chooser_cmd)
       subline msg pick-color [hex|rgb|hsl|hsv]   (the colour picker; prints the colour picked, exit 1 if put away)
       subline msg tutorial start [chapter[.step]]|next|stop   (the tour)
       subline msg app-shortcuts|app-shortcut-remove <app-id> <id>
       subline msg shaders   (the screen shaders in order, and why one does not run)
       subline msg pen in|out|motion|down|up X Y [pressure] [eraser]   (a pen's event, X Y 0..1 of the built-in display)
       subline msg pen-tablet on|off   (that pen's tablet plugged in or taken away)
       subline msg key <key>...   (a key's name or what it types, or a combo: up enter esc a ctrl+v super+shift+s)
       subline msg clipboard list|clear|pick <n>
       subline msg shot display [name]|all|window [id]|region <display> X,Y,W,H [file.png]   (to the pictures folder without a file)";

fn preset_command(rest: &[String]) -> Option<PresetCommand> {
    let (grid, rest): (Option<usize>, Vec<&String>) = match rest.iter().position(|a| a == "--grid")
    {
        Some(i) => (
            Some(rest.get(i + 1)?.parse().ok()?),
            rest.iter()
                .enumerate()
                .filter(|(j, _)| *j != i && *j != i + 1)
                .map(|(_, a)| a)
                .collect(),
        ),
        None => (None, rest.iter().collect()),
    };
    Some(match rest[..] {
        [c] if c == "save" => PresetCommand::Save { name: None, grid },
        [c, name] if c == "save" => PresetCommand::Save {
            name: Some(name.clone()),
            grid,
        },
        [c, name] if c == "load" => PresetCommand::Load {
            name: name.clone(),
            grid,
        },
        [c] if c == "list" && grid.is_none() => PresetCommand::List,
        [c, name] if c == "rm" && grid.is_none() => PresetCommand::Remove { name: name.clone() },
        [c, from, to] if c == "mv" && grid.is_none() => PresetCommand::Rename {
            from: from.clone(),
            to: to.clone(),
        },
        _ => return None,
    })
}

/// The usage, and the actions as the settings table names them.
fn usage() -> String {
    let names: Vec<&str> = subline_ipc::Action::ALL.iter().map(|a| a.name()).collect();
    let lines: Vec<String> = names.chunks(8).map(|c| c.join(" ")).collect();
    format!("{USAGE}\n  actions: {}", lines.join("\n           "))
}

/// The usage and every action (`subline msg action <name>`) with its words in the language at
/// hand, for a program that drives the shell to read.
fn help_json() -> serde_json::Value {
    use subline_config::Label;
    let actions: Vec<serde_json::Value> = subline_ipc::Action::ALL
        .iter()
        .map(|a| {
            let about: Vec<&str> = a.about().lines().map(str::trim).collect();
            serde_json::json!({ "name": a.name(), "label": a.label(), "group": a.group(), "gesture": a.gesture(), "about": about.join(" ") })
        })
        .collect();
    serde_json::json!({ "usage": USAGE, "run": "subline msg action <name>", "actions": actions })
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let request = match args {
        [cmd] if cmd == "help" => {
            println!("{}", usage());
            return Ok(());
        }
        [cmd, flag] if cmd == "help" && flag == "--json" => {
            println!("{}", serde_json::to_string_pretty(&help_json())?);
            return Ok(());
        }
        [cmd] if cmd == "version" => Request::Version,
        [cmd] if cmd == "state" => Request::State,
        [cmd] if cmd == "bindings" => Request::Bindings,
        [cmd] if cmd == "events" => Request::EventStream,
        [cmd, flag, path] if cmd == "screenshot" && flag == "--shown" => Request::Screenshot {
            path: std::path::absolute(path)?,
            output: None,
            shown: true,
        },
        [cmd, path] if cmd == "screenshot" => Request::Screenshot {
            path: std::path::absolute(path)?,
            output: None,
            shown: false,
        },
        [cmd, path, output] if cmd == "screenshot" => Request::Screenshot {
            path: std::path::absolute(path)?,
            output: Some(output.clone()),
            shown: false,
        },
        [cmd, rest @ ..] if cmd == "shot" => shot(rest).ok_or_else(usage)?,
        [cmd] if cmd == "outputs" => Request::Outputs,
        [cmd] if cmd == "mem" => Request::Mem,
        [cmd, flag] if cmd == "mem" && flag == "--json" => {
            if let Response::Mem(status) = Socket::connect()?
                .send(&Request::Mem)?
                .map_err(|e| format!("subline: {e}"))?
            {
                println!("{}", serde_json::to_string_pretty(&status)?);
            }
            return Ok(());
        }
        [cmd, name, rest @ ..] if cmd == "output-set" => {
            Request::OutputSet(vec![output_change(name, rest).ok_or_else(usage)?])
        }
        [cmd, path] if cmd == "replay" => Request::Replay {
            path: std::path::absolute(path)?,
        },
        [cmd, n] if cmd == "cell" => Request::Cell(n.parse()?),
        [cmd, n] if cmd == "grid" => Request::Grid(n.parse()?),
        [cmd, n] if cmd == "send-to-grid" => Request::SendToGrid(n.parse()?),
        [cmd, n] if cmd == "drawer" => Request::Drawer(n.parse()?),
        [cmd, binding @ ..] if cmd == "perform" && !binding.is_empty() => {
            Request::Perform(binding.join(" "))
        }
        [cmd, n, button] if cmd == "drawer-button" => Request::DrawerButton {
            drawer: n.parse()?,
            button: button.clone(),
        },
        [cmd, orientation] if cmd == "sensor" => Request::Sensor(orientation.clone()),
        [cmd, lock]
            if cmd == "rotation-lock" && matches!(lock.as_str(), "on" | "off" | "toggle") =>
        {
            Request::RotationLock(match lock.as_str() {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            })
        }
        [cmd, switch, on]
            if cmd == "switch"
                && matches!(switch.as_str(), "lid" | "tablet-mode")
                && (on == "on" || on == "off") =>
        {
            Request::Switch {
                switch: if switch == "lid" {
                    subline_ipc::SwitchKind::Lid
                } else {
                    subline_ipc::SwitchKind::TabletMode
                },
                on: on == "on",
            }
        }
        [cmd, lux] if cmd == "light" => Request::Light(lux.parse()?),
        [cmd] if cmd == "backlight" => Request::Backlight(None),
        [cmd, value] if cmd == "backlight" => Request::Backlight(Some(value.parse()?)),
        [cmd, on] if cmd == "screen" && (on == "on" || on == "off") => {
            Request::ScreenPower(on == "on")
        }
        [cmd] if cmd == "inputs" => Request::Inputs,
        [cmd, on] if cmd == "input-pad" && (on == "on" || on == "off") => {
            Request::InputPad(on == "on")
        }
        [cmd] if cmd == "home-apps" => Request::HomeApps,
        [cmd] if cmd == "home-menu" => Request::HomeMenu,
        [cmd] if cmd == "home-buttons" => Request::HomeButtons,
        [cmd] if cmd == "home-found" => Request::HomeFound,
        [cmd] if cmd == "restart" => return restart(Request::Restart),
        [cmd, binary] if cmd == "restart" => {
            return restart(Request::RestartInto {
                binary: std::path::absolute(binary)?,
            });
        }
        [cmd, sub] if cmd == "tutorial" && sub == "start" => {
            Request::Tutorial(subline_ipc::TutorialCommand::Start(None))
        }
        [cmd, sub, chapter] if cmd == "tutorial" && sub == "start" => {
            Request::Tutorial(subline_ipc::TutorialCommand::Start(Some(chapter.clone())))
        }
        [cmd, sub] if cmd == "tutorial" && sub == "next" => {
            Request::Tutorial(subline_ipc::TutorialCommand::Next)
        }
        [cmd, sub] if cmd == "tutorial" && sub == "stop" => {
            Request::Tutorial(subline_ipc::TutorialCommand::Stop)
        }
        [cmd] if cmd == "pick-color" => return pick_color("hex"),
        [cmd, format]
            if cmd == "pick-color" && subline_color::picked::FORMATS.contains(&format.as_str()) =>
        {
            return pick_color(format);
        }
        [cmd] if cmd == "choose-share" => return choose_share(false),
        [cmd, flag] if cmd == "choose-share" && flag == "--dmenu" => return choose_share(true),
        [cmd] if cmd == "app-shortcuts" => Request::AppShortcuts,
        [cmd] if cmd == "shaders" => Request::Shaders,
        [cmd, app_id, id] if cmd == "app-shortcut-remove" => Request::AppShortcutRemove {
            app_id: app_id.clone(),
            id: id.clone(),
        },
        [cmd, on] if cmd == "pen-tablet" && (on == "on" || on == "off") => {
            Request::PenTablet(on == "on")
        }
        [cmd, kind, x, y, rest @ ..] if cmd == "pen" => {
            Request::Pen(pen(kind, x, y, rest).ok_or_else(usage)?)
        }
        [cmd, keys @ ..] if cmd == "key" && !keys.is_empty() => return press_keys(keys),
        [cmd, sub] if cmd == "clipboard" && sub == "list" => Request::ClipboardList,
        [cmd, sub] if cmd == "clipboard" && sub == "clear" => Request::ClipboardClear,
        [cmd, sub, n] if cmd == "clipboard" && sub == "pick" => Request::ClipboardPick(n.parse()?),
        [cmd, id] if cmd == "close-window" => Request::CloseWindow(id.parse()?),
        [cmd, id] if cmd == "focus-window" => Request::FocusWindow(id.parse()?),
        [cmd, name] if cmd == "action" => {
            Request::Action(serde_json::from_value(name.as_str().into())?)
        }
        [cmd, rest @ ..] if cmd == "perf" => Request::Perf(match rest {
            [c] if c == "on" => PerfCommand::On,
            [c] if c == "off" => PerfCommand::Off,
            [c] if c == "status" => PerfCommand::Status,
            [c] if c == "reset" => PerfCommand::Reset,
            [c] if c == "dump" => PerfCommand::Dump {
                path: std::path::absolute("subline-perf.jsonl")?,
            },
            [c, path] if c == "dump" => PerfCommand::Dump {
                path: std::path::absolute(path)?,
            },
            [c, on] if c == "overlay" && (on == "on" || on == "off") => {
                PerfCommand::Overlay(on == "on")
            }
            _ => return Err(usage().into()),
        }),
        [cmd, rest @ ..] if cmd == "pad-log" => Request::PadLog(match rest {
            [c] if c == "on" => PadLogCommand::On,
            [c] if c == "off" => PadLogCommand::Off,
            [c] if c == "status" => PadLogCommand::Status,
            [c] if c == "dump" => PadLogCommand::Dump {
                path: std::path::absolute("subline-pad.jsonl")?,
            },
            [c, path] if c == "dump" => PadLogCommand::Dump {
                path: std::path::absolute(path)?,
            },
            _ => return Err(usage().into()),
        }),
        [cmd, rest @ ..] if cmd == "preset" => {
            Request::Preset(preset_command(rest).ok_or_else(usage)?)
        }
        _ => return Err(usage().into()),
    };
    let mut socket = Socket::connect()?;
    let response = socket
        .send(&request)?
        .map_err(|e| format!("subline: {e}"))?;
    match response {
        Response::Handled if request == Request::EventStream => loop {
            println!("{}", serde_json::to_string(&socket.read_event()?)?);
        },
        Response::Handled => {}
        Response::State(state) => println!("{}", serde_json::to_string_pretty(&state)?),
        Response::Perf(status) => match &request {
            Request::Perf(PerfCommand::Status) => print_perf(&status),
            Request::Perf(PerfCommand::Dump { path }) => {
                println!("{} frames written to {}", status.kept, path.display())
            }
            _ => println!(
                "perf {}, overlay {}, {} frames",
                if status.on { "on" } else { "off" },
                if status.overlay { "on" } else { "off" },
                status.frames
            ),
        },
        Response::Presets(names) => {
            for name in names {
                println!("{name}");
            }
        }
        Response::PadLog(status) => match &request {
            Request::PadLog(PadLogCommand::Dump { path }) => {
                println!("{} events written to {}", status.kept, path.display())
            }
            _ => print_pad_log(&status),
        },
        Response::Outputs(outputs) => {
            for o in &outputs.outputs {
                let [x, y, w, h] = o.logical;
                let kind = if o.builtin { " built-in" } else { "" };
                let rate = |mhz: i32| format!("{}.{:03}", mhz / 1000, mhz % 1000);
                let shown = match (o.enabled, &o.mirror) {
                    (true, Some(source)) => format!(
                        "{}x{}@{}  {}  mirrors {source}",
                        o.mode[0],
                        o.mode[1],
                        rate(o.refresh_mhz),
                        o.transform
                    ),
                    (true, None) => {
                        let vrr = match o.vrr {
                            Some(true) => "  vrr on",
                            Some(false) => "  vrr off",
                            None => "",
                        };
                        format!(
                            "{}x{}@{}{vrr}  scale {}  {}  at {x},{y} size {w}x{h}",
                            o.mode[0],
                            o.mode[1],
                            rate(o.refresh_mhz),
                            o.scale,
                            o.transform
                        )
                    }
                    (false, _) => "off".to_owned(),
                };
                println!(
                    "{}{kind}{}: {} {} {}  {shown}",
                    o.name,
                    if o.primary { " (main)" } else { "" },
                    o.make,
                    o.model,
                    o.serial
                );
                let modes: Vec<String> = o
                    .modes
                    .iter()
                    .map(|m| {
                        let current =
                            o.enabled && m.size == o.mode && m.refresh_mhz == o.refresh_mhz;
                        format!(
                            "{}x{}@{}{}{}",
                            m.size[0],
                            m.size[1],
                            rate(m.refresh_mhz),
                            if m.preferred { "+" } else { "" },
                            if current { "*" } else { "" }
                        )
                    })
                    .collect();
                if !modes.is_empty() {
                    println!("  modes: {}", modes.join(" "));
                }
            }
            println!(
                "pointer {:.0},{:.0} on {}",
                outputs.pointer[0],
                outputs.pointer[1],
                outputs.pointer_output.as_deref().unwrap_or("-")
            );
        }
        Response::Bindings(bindings) => {
            for b in bindings {
                println!("{}\t{}", b.combo, b.action);
            }
        }
        Response::AppShortcuts(shortcuts) => {
            for s in shortcuts {
                println!(
                    "{}\t{}\t{}\t{}{}",
                    s.app_id,
                    s.id,
                    s.trigger.as_deref().unwrap_or("-"),
                    s.description,
                    if s.live { "" } else { "  (not running)" }
                );
            }
        }
        Response::Shaders(shaders) => {
            for s in shaders {
                let animated = if s.animated { "\tevery frame" } else { "" };
                println!(
                    "{}\t{}{animated}",
                    s.name,
                    s.error.as_deref().unwrap_or("ok")
                );
            }
        }
        Response::Mem(status) => print_mem(&status),
        Response::Backlight {
            value,
            dimmest,
            max,
        } => println!("{value}/{max} (slider and keys from {dimmest})"),
        Response::Shot { path, size: [w, h] } => println!("{}\t{w}x{h}", path.display()),
        Response::Clipboard(entries) => {
            for (i, e) in entries.iter().enumerate() {
                let line: String = e
                    .text
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(80)
                    .collect();
                println!(
                    "{i}\t{}\t{}s\t{line}",
                    e.app_id.as_deref().unwrap_or("-"),
                    e.age_ms / 1000
                );
            }
        }
        other => println!("{}", serde_json::to_string(&other)?),
    }
    Ok(())
}

/// `shot <target> [file]`: a trailing `.png` is the file.
fn shot(args: &[String]) -> Option<Request> {
    let (args, path) = match args.split_last() {
        Some((last, rest)) if last.ends_with(".png") => {
            (rest, Some(std::path::absolute(last).ok()?))
        }
        _ => (args, None),
    };
    let target = match args {
        [t] if t == "display" => ShotTarget::Display(None),
        [t, name] if t == "display" => ShotTarget::Display(Some(name.clone())),
        [t] if t == "all" => ShotTarget::All,
        [t] if t == "window" => ShotTarget::Window(None),
        [t, id] if t == "window" => ShotTarget::Window(Some(id.parse().ok()?)),
        [t, output, rect] if t == "region" => {
            let n: Vec<i32> = rect
                .split(',')
                .map(|n| n.trim().parse())
                .collect::<Result<_, _>>()
                .ok()?;
            let [x, y, w, h] = n[..] else { return None };
            ShotTarget::Region {
                output: output.clone(),
                rect: [x, y, w, h],
            }
        }
        _ => return None,
    };
    Some(Request::Shot { target, path })
}

/// Evdev codes of the keys that type nothing (`linux/input-event-codes.h`), by name.
const NAMED_KEYS: &[(&str, u32)] = &[
    ("esc", 1),
    ("escape", 1),
    ("backspace", 14),
    ("tab", 15),
    ("enter", 28),
    ("return", 28),
    ("ctrl", 29),
    ("shift", 42),
    ("alt", 56),
    ("space", 57),
    ("capslock", 58),
    ("f1", 59),
    ("f2", 60),
    ("f3", 61),
    ("f4", 62),
    ("f5", 63),
    ("f6", 64),
    ("f7", 65),
    ("f8", 66),
    ("f9", 67),
    ("f10", 68),
    ("f11", 87),
    ("f12", 88),
    ("altgr", 100),
    ("ralt", 100),
    ("home", 102),
    ("up", 103),
    ("pageup", 104),
    ("left", 105),
    ("right", 106),
    ("end", 107),
    ("down", 108),
    ("pagedown", 109),
    ("insert", 110),
    ("delete", 111),
    ("hangul", 122),
    ("super", 125),
    ("mod", 125),
];

/// A key by its name, or by the character it types on a US keyboard.
fn key_code(name: &str) -> Option<u32> {
    let lower = name.to_lowercase();
    if let Some((_, code)) = NAMED_KEYS.iter().find(|(n, _)| *n == lower) {
        return Some(*code);
    }
    let mut chars = lower.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    (1..128).find(|&code| subline_osk_layout::us_char(code, false) == Some(c))
}

/// `a+b+c`: the keys before the last pressed in order, the last tapped, the others let go the
/// other way round.
fn combo(text: &str) -> Option<Vec<Request>> {
    let codes: Vec<u32> = text.split('+').map(key_code).collect::<Option<_>>()?;
    let (key, mods) = codes.split_last()?;
    let mut requests: Vec<Request> = mods
        .iter()
        .map(|&code| Request::Key {
            code,
            pressed: true,
        })
        .collect();
    requests.push(Request::KeyTap { code: *key });
    requests.extend(mods.iter().rev().map(|&code| Request::Key {
        code,
        pressed: false,
    }));
    Some(requests)
}

fn press_keys(keys: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut requests = Vec::new();
    for key in keys {
        requests.extend(combo(key).ok_or_else(|| format!("no key {key:?}\n{}", usage()))?);
    }
    let mut socket = Socket::connect()?;
    for request in requests {
        socket
            .send(&request)?
            .map_err(|e| format!("subline: {e}"))?;
    }
    Ok(())
}

/// xdg-desktop-portal-wlr's chooser: the kinds it offers (with `dmenu`, the lines on stdin) go
/// to the shell's picker, and what is picked is printed as xdpw reads it. Nothing printed and
/// exit 1 is a refusal.
fn choose_share(dmenu: bool) -> Result<(), Box<dyn std::error::Error>> {
    let offered: Vec<String> = if dmenu {
        std::io::stdin().lines().map_while(Result::ok).collect()
    } else {
        Vec::new()
    };
    let (displays, windows) = match dmenu {
        true => (
            offered.iter().any(|l| l.starts_with("Monitor: ")),
            offered.iter().any(|l| l.starts_with("Window: ")),
        ),
        false => (true, true),
    };
    if !displays && !windows {
        std::process::exit(1);
    }
    let reply = Socket::connect()?
        .send_within(&Request::ChooseShare { displays, windows }, None)?
        .map_err(|e| format!("subline: {e}"))?;
    let Response::Chosen(Some(target)) = reply else {
        std::process::exit(1)
    };
    let line = match dmenu {
        true => offered.into_iter().find(|l| share_line_is(l, &target)),
        false => Some(match target {
            subline_ipc::ShareTarget::Display(name) => format!("Monitor: {name}"),
            subline_ipc::ShareTarget::Window(id) => format!("Window: {id}"),
        }),
    };
    match line {
        Some(line) => println!("{line}"),
        None => std::process::exit(1),
    }
    Ok(())
}

/// The colour picker, as hyprpicker: the colour picked printed in `format`, nothing and exit 1
/// once put away.
fn pick_color(format: &str) -> Result<(), Box<dyn std::error::Error>> {
    let reply = Socket::connect()?
        .send_within(&Request::PickColor, None)?
        .map_err(|e| format!("subline: {e}"))?;
    let Response::Color(Some(color)) = reply else {
        std::process::exit(1)
    };
    println!("{}", subline_color::picked::write(color, format));
    Ok(())
}

/// Whether xdpw's dmenu line (`Monitor: NAME DESCRIPTION`, `Window: TITLE (IDENTIFIER)`) is `target`.
pub fn share_line_is(line: &str, target: &subline_ipc::ShareTarget) -> bool {
    match target {
        subline_ipc::ShareTarget::Display(name) => line
            .strip_prefix("Monitor: ")
            .and_then(|l| l.strip_prefix(name.as_str()))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' ')),
        subline_ipc::ShareTarget::Window(id) => {
            line.starts_with("Window: ") && line.ends_with(&format!("({id})"))
        }
    }
}

/// Asks for a restart and waits for the new image to answer on the same socket.
fn restart(request: Request) -> Result<(), Box<dyn std::error::Error>> {
    let path = subline_ipc::socket_path()?;
    Socket::connect_to(&path)?
        .send(&request)?
        .map_err(|e| format!("subline: {e}"))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        if let Ok(Ok(Response::Version { compositor, .. })) =
            Socket::connect_to(&path).and_then(|mut s| s.send(&Request::Version))
        {
            println!("restarted: subline {compositor}");
            return Ok(());
        }
        if std::time::Instant::now() > deadline {
            return Err(format!("no answer on {} after 30 s", path.display()).into());
        }
    }
}

fn print_pad_log(s: &PadLogStatus) {
    println!(
        "pad-log {}; {} events kept, {} scrolls went on",
        if s.on { "on" } else { "off" },
        s.kept,
        s.trials.len()
    );
    for (i, t) in s.trials.iter().enumerate() {
        let lines = |px: f64| px / 20.0;
        let end = match (&t.end, t.stop_after_ms) {
            (None, _) => "still going".to_owned(),
            (Some(end), None) => format!(
                "ended: {end} ({:.1} mm from the rest); the app has heard no stop yet",
                t.moved_mm
            ),
            (Some(end), Some(after)) => format!(
                "ended: {end} ({:.1} mm from the rest); stop {after} ms after its last scroll, {:.2} px in the 200 ms before",
                t.moved_mm, t.late_px
            ),
        };
        println!(
            "{:>3}  at {:.3} s  {:.1} mm from the edge  went on at {:.0} px/s ({:.1} lines/s) for {:.2} s, {:.0} px  {end}",
            i + 1,
            t.at_ms as f64 / 1000.0,
            t.to_edge_mm,
            t.speed,
            lines(t.speed),
            t.ran_ms as f64 / 1000.0,
            t.sent_px.abs(),
        );
    }
}

fn pen(kind: &str, x: &str, y: &str, rest: &[String]) -> Option<subline_ipc::PenInput> {
    use subline_ipc::PenKind;
    let kind = match kind {
        "in" => PenKind::In,
        "out" => PenKind::Out,
        "motion" => PenKind::Motion,
        "down" => PenKind::Down,
        "up" => PenKind::Up,
        _ => return None,
    };
    let eraser = rest.last().is_some_and(|w| w == "eraser");
    let pressure = match &rest[..rest.len() - eraser as usize] {
        [] => 0.0,
        [p] => p.parse().ok()?,
        _ => return None,
    };
    Some(subline_ipc::PenInput {
        kind,
        at: [x.parse().ok()?, y.parse().ok()?],
        pressure,
        tilt: [0.0; 2],
        eraser,
        time_us: None,
    })
}

fn print_mem(s: &subline_ipc::MemStatus) {
    let mb = |kb: u64| kb as f64 / 1024.0;
    let p = &s.process;
    println!(
        "resident {:.1} MB: anon {:.1}, file {:.1}, shmem {:.1}; peak {:.1}",
        mb(p.rss_kb),
        mb(p.anon_kb),
        mb(p.file_kb),
        mb(p.shmem_kb),
        mb(p.peak_kb)
    );
    println!("heap     {:.1} MB", mb(p.heap_kb));
    println!(
        "fonts    {:.1} MB of {} files",
        mb(p.fonts_kb),
        p.font_files
    );
    match (p.gpu_total_kb, p.gpu_resident_kb) {
        (None, None) => println!("gpu      -"),
        (total, resident) => {
            let shown = |kb: Option<u64>| kb.map_or("-".to_owned(), |kb| format!("{:.1}", mb(kb)));
            println!(
                "gpu      {} MB, {} resident   (DRM objects held, client buffers among them)",
                shown(total),
                shown(resident)
            );
        }
    }
    let rows = |title: &str, rows: &[subline_ipc::MemRow]| {
        let bytes: u64 = rows.iter().map(|r| r.bytes).sum();
        println!(
            "{title:<18}{:>6}{:>9.1} MB",
            rows.iter().map(|r| r.count).sum::<u64>(),
            bytes as f64 / 1048576.0
        );
        for r in rows {
            let name = format!("{}{}", r.name, if r.gpu { " (gpu)" } else { "" });
            println!(
                "  {name:<16}{:>6}{:>9.1} MB",
                r.count,
                r.bytes as f64 / 1048576.0
            );
        }
    };
    rows("shell pictures", &s.pictures);
    rows("caches", &s.caches);
}

fn print_perf(s: &PerfStatus) {
    let ms = |us: u64| us as f64 / 1000.0;
    println!(
        "perf {}, overlay {}; {} frames, {} kept; refresh {:.2} ms",
        if s.on { "on" } else { "off" },
        if s.overlay { "on" } else { "off" },
        s.frames,
        s.kept,
        ms(s.refresh_us)
    );
    println!(
        "gaps  <=8.4ms {}  <=16.7ms {}  <=33.4ms {}  longer {}",
        s.gaps[0], s.gaps[1], s.gaps[2], s.gaps[3]
    );
    let spread = |name: &str, p: &subline_ipc::Spread| {
        println!(
            "{name:<6} p50 {:.2}  p90 {:.2}  p99 {:.2}  max {:.2} ms",
            ms(p.p50_us),
            ms(p.p90_us),
            ms(p.p99_us),
            ms(p.max_us)
        )
    };
    spread("build", &s.build);
    if let Some(render) = &s.render {
        spread("render", render);
    }
    let mut parts = s.parts.clone();
    println!("parts by total:");
    for p in parts.iter().take(6) {
        println!(
            "  {:<26} {:>9.2} ms  worst {:.2} ms",
            p.name,
            ms(p.total_us),
            ms(p.worst_us)
        );
    }
    parts.sort_by_key(|p| std::cmp::Reverse(p.worst_us));
    println!("parts by worst frame:");
    for p in parts.iter().take(6) {
        println!(
            "  {:<26} {:>9.2} ms  total {:.2} ms",
            p.name,
            ms(p.worst_us),
            ms(p.total_us)
        );
    }
    let culprits: Vec<String> = s.culprits.iter().map(|(n, c)| format!("{n} {c}")).collect();
    println!(
        "slow frames (work > refresh): {}{}",
        s.slow,
        if culprits.is_empty() {
            String::new()
        } else {
            format!("; mostly {}", culprits.join(", "))
        }
    );
    let bakes: Vec<String> = s.bakes.iter().map(|(n, c)| format!("{n} {c}")).collect();
    println!("re-baked frames: {}", bakes.join(", "));
    if s.rasters.iter().any(|r| r.total > 0) {
        println!(
            "made anew in a build (cache misses)   a frame: p50  p90  max   frames with any   in all   in slow frames"
        );
        for r in s.rasters.iter().filter(|r| r.total > 0) {
            println!(
                "  {:<36}{:>4} {:>4} {:>4}   {:>15}   {:>6}   {:>14}",
                r.kind, r.p50, r.p90, r.max, r.frames, r.total, r.slow
            );
        }
    } else {
        println!("made anew in a build (cache misses): nothing");
    }
    let [planes, unsuited, failed] = s.scanout;
    println!(
        "direct scanout (frames): on a plane {planes}, format suits no plane {unsuited}, plane failed {failed}"
    );
    println!("missed frames (shown a vblank or more late): {}", s.missed);
    match s.lead_us {
        Some((lead, margin)) if lead >= s.refresh_us => println!(
            "frame pacing: frames are begun at the flip (they take a refresh; margin {:.2} ms)",
            ms(margin)
        ),
        Some((lead, margin)) => println!(
            "frame pacing: a resting frame is begun {:.2} ms before its vblank (margin {:.2} ms)",
            ms(lead),
            ms(margin)
        ),
        None => println!("frame pacing: not enough frames drawn to say"),
    }
    if let Some(i) = &s.input {
        println!(
            "input to screen: {} samples, {} unanswered (a sample to the first frame its client committed after it)",
            i.samples, i.unanswered
        );
        let frames = |us: u64| us as f64 / s.refresh_us.max(1) as f64;
        for (name, p) in [
            ("event>read", &i.read),
            ("read>flush", &i.flush),
            ("flush>commit", &i.commit),
            ("commit>shown", &i.shown),
            ("total", &i.total),
        ] {
            println!(
                "  {name:<13} p50 {:>6.2}  p90 {:>6.2}  p99 {:>6.2}  max {:>6.2} ms   ({:.2} / {:.2} / {:.2} frames)",
                ms(p.p50_us),
                ms(p.p90_us),
                ms(p.p99_us),
                ms(p.max_us),
                frames(p.p50_us),
                frames(p.p90_us),
                frames(p.p99_us)
            );
        }
    }
    if s.outputs.len() > 1 {
        println!("displays:");
        for o in &s.outputs {
            let render = o.render.map_or(String::new(), |r| {
                format!(
                    "  render p50 {:.2} max {:.2} ms",
                    ms(r.p50_us),
                    ms(r.max_us)
                )
            });
            println!(
                "  {:<10} {:>6} frames  gaps {} {} {} {}{render}",
                o.name, o.frames, o.gaps[0], o.gaps[1], o.gaps[2], o.gaps[3]
            );
        }
    }
}

/// `on`, `off`, `mode WxH[@Hz]`, `scale S`, `transform T`, `position X,Y`, `mirror NAME|none` in
/// any order.
fn output_change(name: &str, words: &[String]) -> Option<subline_ipc::OutputChange> {
    let mut change = subline_ipc::OutputChange {
        name: name.to_owned(),
        ..Default::default()
    };
    let mut words = words.iter().map(String::as_str);
    while let Some(word) = words.next() {
        match word {
            "on" | "off" => change.enabled = Some(word == "on"),
            "mode" => change.mode = Some(words.next()?.to_owned()),
            "scale" => change.scale = Some(words.next()?.parse().ok()?),
            "transform" => change.transform = Some(words.next()?.to_owned()),
            "position" => {
                let (x, y) = words.next()?.split_once(',')?;
                change.position = Some([x.trim().parse().ok()?, y.trim().parse().ok()?]);
            }
            "mirror" => {
                change.mirror = Some(
                    words
                        .next()
                        .map(|w| if w == "none" { "" } else { w })?
                        .to_owned(),
                )
            }
            _ => return None,
        }
    }
    Some(change)
}

#[cfg(test)]
mod tests {
    use subline_ipc::{Request, ShareTarget};

    use super::{combo, help_json, key_code, share_line_is};

    #[test]
    fn the_help_a_program_reads_names_every_action() {
        let help = subline_i18n::with_lang(subline_i18n::Lang::Ko, help_json);
        let actions = help["actions"].as_array().unwrap();
        assert_eq!(actions.len(), subline_ipc::Action::ALL.len());
        let lock_hold = actions.iter().find(|a| a["name"] == "lock-hold").unwrap();
        assert_eq!(
            (lock_hold["group"].as_str(), lock_hold["gesture"].as_bool()),
            (Some("system"), Some(false))
        );
        assert!(
            lock_hold["about"]
                .as_str()
                .unwrap()
                .starts_with("Nothing locks by itself"),
            "{lock_hold}"
        );
        assert_eq!(
            actions.iter().find(|a| a["name"] == "overview").unwrap()["label"],
            "오버뷰"
        );
        for action in actions {
            let named: subline_ipc::Action =
                serde_json::from_value(action["name"].clone()).unwrap();
            assert_eq!(
                named.name(),
                action["name"],
                "the name on the wire is the name in the table"
            );
        }
    }

    #[test]
    fn keys_are_named_or_typed_and_combos_wrap_the_key() {
        assert_eq!(key_code("Up"), Some(103));
        assert_eq!(key_code("a"), Some(30));
        assert_eq!(key_code("1"), Some(2));
        assert_eq!(key_code("/"), Some(53));
        assert_eq!(key_code("nokey"), None);
        assert_eq!(
            combo("ctrl+shift+v").unwrap(),
            [
                Request::Key {
                    code: 29,
                    pressed: true
                },
                Request::Key {
                    code: 42,
                    pressed: true
                },
                Request::KeyTap { code: 47 },
                Request::Key {
                    code: 42,
                    pressed: false
                },
                Request::Key {
                    code: 29,
                    pressed: false
                },
            ]
        );
        assert_eq!(combo("ctrl+nokey"), None);
    }

    #[test]
    fn the_line_picked_is_the_one_xdpw_offered() {
        assert!(share_line_is(
            "Monitor: HEADLESS-1 Smithay headless",
            &ShareTarget::Display("HEADLESS-1".into())
        ));
        assert!(share_line_is(
            "Monitor: DSI-1",
            &ShareTarget::Display("DSI-1".into())
        ));
        assert!(!share_line_is(
            "Monitor: HEADLESS-10 x",
            &ShareTarget::Display("HEADLESS-1".into())
        ));
        assert!(share_line_is(
            "Window: a (b) title (1f2e)",
            &ShareTarget::Window("1f2e".into())
        ));
        assert!(!share_line_is(
            "Window: a (1f2e) b (99)",
            &ShareTarget::Window("1f2e".into())
        ));
    }
}
