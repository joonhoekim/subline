use subline_ipc::{
    CountdownCommand, PadLogCommand, PadLogStatus, PerfCommand, PerfStatus, PresetCommand,
    Rendition, Request, Response, ShotTarget, Socket,
};

/// `screenshot` without `--shown`: the frame drawn anew, the cursor in it.
const SCREENSHOT: Rendition = Rendition::Clean { cursor: true };

/// The usage, a line each: its commands, each written with its arguments, and what the line is
/// about.
struct Line {
    commands: &'static [&'static str],
    about: &'static str,
}

#[rustfmt::skip]
const USAGE: &[Line] = &[
    Line { commands: &["help [--json]"], about: "this; --json: the usage and the actions for a program to read" },
    Line { commands: &["schema"], about: "the arrangement document's fields, for a program to read" },
    Line { commands: &["version", "state", "bindings", "events", "outputs", "screenshot [--shown] <file.png> [display]", "replay <trace.jsonl>"], about: "" },
    Line { commands: &["perform <action|cell:X,Y|grid:N|send-to-grid:N|drawer[:zone|:terminal[:command]|:files|:browser|:spawn:command]|terminal:command|files|browser|spawn:command>", "drawer <n>", "drawer-button <n> take-out|maximize|hide|close"], about: "what a key bound to that does; a drawer of the state out or away, a button of its bar" },
    Line { commands: &["output-set <name> [on|off] [mode WxH[@Hz]] [scale S] [transform normal|90|180|270|flipped[-90|-180|-270]] [position X,Y] [mirror NAME|none]"], about: "" },
    Line { commands: &["perf on|off|status|reset|dump [file.jsonl]|overlay on|off"], about: "" },
    Line { commands: &["mem [--json]"], about: "where the compositor's memory is, now" },
    Line { commands: &["pad-log on|off|status|dump [file.jsonl]"], about: "the scrolls going on at the touchpad's edge" },
    Line { commands: &["layout [--grid N]"], about: "the arrangement document of every grid or one, with its revision" },
    Line { commands: &["arrange <file>|-"], about: "the grids a document holds laid out as it says, at once or not at all; TOML, or JSON from {" },
    Line { commands: &["open <terminal[:command]|files|browser|spawn:command> [floating|place]", "move-window <id> <place>", "attention <id>"], about: "place: --grid N [--cell X,Y] or --drawer <zone>, the middle cell 0,0 and y upward; floating opens above the current cell's tiles; open prints the window's id to be" },
    Line { commands: &["renumber-grid <N> <to>"], about: "grid N takes number to, trading with a grid that had it; nothing moves" },
    Line { commands: &["preset save [name] [--grid N]|load <name> [--grid N]|list|rm <name>|mv <name> <new name>"], about: "grid arrangements kept by name" },
    Line { commands: &["inputs", "home-apps", "home-menu", "home-buttons", "home-found", "close-window <id>", "focus-window <id>", "screen on|off", "sensor normal|left-up|bottom-up|right-up", "rotation-lock on|off|toggle", "switch lid|tablet-mode on|off", "light <lux>", "backlight [value]", "keyboard-backlight [value]", "input-pad on|off"], about: "" },
    Line { commands: &["restart [binary]"], about: "waits until the restarted compositor answers; into another binary if given" },
    Line { commands: &["choose-share [--dmenu]"], about: "the screen sharing picker; xdg-desktop-portal-wlr's chooser_cmd" },
    Line { commands: &["pick-color [hex|rgb|hsl|hsv]"], about: "the colour picker; prints the colour picked, exit 1 if put away" },
    Line { commands: &["tutorial start [chapter[.step]]|next|stop"], about: "the tour" },
    Line { commands: &["app-shortcuts", "app-shortcut-remove <app-id> <id>"], about: "" },
    Line { commands: &["shaders"], about: "the screen shaders in order, and why one does not run" },
    Line { commands: &["pen in|out|motion|down|up X Y [pressure] [eraser]"], about: "a pen's event, X Y 0..1 of the built-in display" },
    Line { commands: &["pen-tablet on|off"], about: "that pen's tablet plugged in or taken away" },
    Line { commands: &["key <key>..."], about: "a key's name or what it types, or a combo: up enter esc a ctrl+v super+shift+s" },
    Line { commands: &["language <name>"], about: "types in that input language, one of the state's languages: ko, vi:vni" },
    Line { commands: &["forget-typing"], about: "what the Japanese and Chinese conversion learned deleted" },
    Line { commands: &["clipboard list|clear|pick <n>"], about: "" },
    Line { commands: &["timer <seconds>|pause <id>|resume <id>|cancel <id>", "stopwatch start|pause|reset"], about: "prints a new timer's id; the state's ongoing lists them" },
    Line { commands: &["shot display [name]|all|window [id]|region <display> X,Y,W,H [file.png]"], about: "to the pictures folder without a file" },
];

fn usage_text() -> String {
    let lines: Vec<String> = USAGE
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let lead = if i == 0 { "usage:" } else { "      " };
            let about = match line.about {
                "" => String::new(),
                about => format!("   ({about})"),
            };
            format!("{lead} subline msg {}{about}", line.commands.join("|"))
        })
        .collect();
    lines.join("\n")
}

/// `--grid N [--cell X,Y]` or `--drawer <zone>`, or nothing.
fn place(rest: &[String]) -> Option<Option<subline_ipc::Place>> {
    use subline_ipc::Place;
    Some(match rest {
        [] => None,
        [g, n] if g == "--grid" => Some(Place::Cell {
            grid: n.parse().ok()?,
            cell: None,
        }),
        [g, n, c, m] if g == "--grid" && c == "--cell" => Some(Place::Cell {
            grid: n.parse().ok()?,
            cell: Some(subline_ipc::CellAt::parse(m)?),
        }),
        [d, zone] if d == "--drawer" => Some(Place::Drawer { zone: zone.clone() }),
        _ => return None,
    })
}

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
    format!(
        "{}\n  actions: {}",
        usage_text(),
        lines.join("\n           ")
    )
}

/// The usage and every action (`subline msg perform <name>`) with its words in the language at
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
    let requests: Vec<serde_json::Value> = USAGE
        .iter()
        .flat_map(|line| {
            line.commands
                .iter()
                .map(|c| serde_json::json!({ "command": format!("subline msg {c}"), "about": line.about }))
        })
        .collect();
    serde_json::json!({
        "usage": usage_text(),
        "requests": requests,
        "run": "subline msg perform <name>",
        "actions": actions,
        "document": "subline msg schema",
    })
}

/// The arrangement document's fields and an example, for a program that writes one to read.
fn schema_json() -> serde_json::Value {
    serde_json::json!({
        "about": "the arrangement document: `layout` gives it, `arrange` takes it (TOML, or JSON from {); a preset is one kept by name",
        "fields": subline_layout::arrangement::FIELDS,
        "example": {
            "grids": [{
                "number": 2,
                "size": [3, 3],
                "cells": [{
                    "at": [0, 0],
                    "tiles": { "split": { "ratio": 0.5, "first": "leaf", "second": "leaf" } },
                    "windows": [{ "id": 12 }, { "app_id": "org.gnome.Console", "command": "kgx", "cwd": "/home/me/project" }],
                }],
            }],
        },
    })
}

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    HelpJson,
    Schema,
    Send(Request),
    MemJson,
    Restart(Request),
    ChooseShare { dmenu: bool },
    PickColor(String),
    PressKeys(Vec<String>),
}

fn parse(args: &[String]) -> Result<Command, Box<dyn std::error::Error>> {
    let request = match args {
        [cmd] if cmd == "help" => return Ok(Command::Help),
        [cmd, flag] if cmd == "help" && flag == "--json" => return Ok(Command::HelpJson),
        [cmd] if cmd == "schema" => return Ok(Command::Schema),
        [cmd] if cmd == "version" => Request::Version,
        [cmd] if cmd == "state" => Request::State,
        [cmd] if cmd == "layout" => Request::Layout { grid: None },
        [cmd, flag, n] if cmd == "layout" && flag == "--grid" => Request::Layout {
            grid: Some(n.parse()?),
        },
        [cmd, path] if cmd == "arrange" => {
            let text = if path == "-" {
                std::io::read_to_string(std::io::stdin())?
            } else {
                std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?
            };
            Request::Arrange(
                subline_ipc::Arrangement::read(&text).map_err(|e| format!("{path}: {e}"))?,
            )
        }
        [cmd] if cmd == "bindings" => Request::Bindings,
        [cmd] if cmd == "events" => Request::EventStream,
        [cmd, flag, path] if cmd == "screenshot" && flag == "--shown" => Request::Screenshot {
            path: std::path::absolute(path)?,
            output: None,
            rendition: Rendition::AsShown,
        },
        [cmd, flag, path, output] if cmd == "screenshot" && flag == "--shown" => {
            Request::Screenshot {
                path: std::path::absolute(path)?,
                output: Some(output.clone()),
                rendition: Rendition::AsShown,
            }
        }
        [cmd, path] if cmd == "screenshot" => Request::Screenshot {
            path: std::path::absolute(path)?,
            output: None,
            rendition: SCREENSHOT,
        },
        [cmd, path, output] if cmd == "screenshot" => Request::Screenshot {
            path: std::path::absolute(path)?,
            output: Some(output.clone()),
            rendition: SCREENSHOT,
        },
        [cmd, rest @ ..] if cmd == "shot" => shot(rest).ok_or_else(usage)?,
        [cmd] if cmd == "outputs" => Request::Outputs,
        [cmd] if cmd == "mem" => Request::Mem,
        [cmd, flag] if cmd == "mem" && flag == "--json" => return Ok(Command::MemJson),
        [cmd, name, rest @ ..] if cmd == "output-set" => {
            Request::OutputSet(vec![output_change(name, rest).ok_or_else(usage)?])
        }
        [cmd, path] if cmd == "replay" => Request::Replay {
            path: std::path::absolute(path)?,
        },
        [cmd, opens, rest @ ..] if cmd == "open" => Request::Open {
            opens: opens.clone(),
            place: match rest {
                [mode] if mode == "floating" => Some(subline_ipc::Place::Floating),
                _ => place(rest).ok_or_else(usage)?,
            },
        },
        [cmd, id, rest @ ..] if cmd == "move-window" => Request::MoveWindow {
            id: id.parse()?,
            place: place(rest).flatten().ok_or_else(usage)?,
        },
        [cmd, id] if cmd == "attention" => Request::Attention(id.parse()?),
        [cmd, grid, to] if cmd == "renumber-grid" => Request::RenumberGrid {
            grid: grid.parse()?,
            to: to.parse()?,
        },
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
        [cmd] if cmd == "keyboard-backlight" => Request::KeyboardBacklight(None),
        [cmd, value] if cmd == "keyboard-backlight" => {
            Request::KeyboardBacklight(Some(value.parse()?))
        }
        [cmd, on] if cmd == "screen" && (on == "on" || on == "off") => {
            Request::ScreenPower(on == "on")
        }
        [cmd, name] if cmd == "language" => Request::Language(name.clone()),
        [cmd] if cmd == "forget-typing" => Request::ForgetTyping,
        [cmd] if cmd == "inputs" => Request::Inputs,
        [cmd, on] if cmd == "input-pad" && (on == "on" || on == "off") => {
            Request::InputPad(on == "on")
        }
        [cmd] if cmd == "home-apps" => Request::HomeApps,
        [cmd] if cmd == "home-menu" => Request::HomeMenu,
        [cmd] if cmd == "home-buttons" => Request::HomeButtons,
        [cmd] if cmd == "home-found" => Request::HomeFound,
        [cmd] if cmd == "restart" => return Ok(Command::Restart(Request::Restart)),
        [cmd, binary] if cmd == "restart" => {
            return Ok(Command::Restart(Request::RestartInto {
                binary: std::path::absolute(binary)?,
            }));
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
        [cmd] if cmd == "pick-color" => return Ok(Command::PickColor("hex".to_owned())),
        [cmd, format]
            if cmd == "pick-color" && subline_color::picked::FORMATS.contains(&format.as_str()) =>
        {
            return Ok(Command::PickColor(format.clone()));
        }
        [cmd] if cmd == "choose-share" => return Ok(Command::ChooseShare { dmenu: false }),
        [cmd, flag] if cmd == "choose-share" && flag == "--dmenu" => {
            return Ok(Command::ChooseShare { dmenu: true });
        }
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
        [cmd, keys @ ..] if cmd == "key" && !keys.is_empty() => {
            return Ok(Command::PressKeys(keys.to_vec()));
        }
        [cmd, sub, id] if cmd == "timer" => Request::Countdown(match sub.as_str() {
            "pause" => CountdownCommand::Pause(id.parse()?),
            "resume" => CountdownCommand::Resume(id.parse()?),
            "cancel" => CountdownCommand::Cancel(id.parse()?),
            _ => return Err(usage().into()),
        }),
        [cmd, seconds] if cmd == "timer" => {
            let seconds: f64 = seconds.parse()?;
            if !(seconds.is_finite() && seconds > 0.0) {
                return Err(usage().into());
            }
            Request::Countdown(CountdownCommand::Timer {
                ms: (seconds * 1000.0).round() as u64,
                sound: true,
                notify: true,
            })
        }
        [cmd, sub] if cmd == "stopwatch" => Request::Countdown(match sub.as_str() {
            "start" => CountdownCommand::StopwatchStart,
            "pause" => CountdownCommand::StopwatchPause,
            "reset" => CountdownCommand::StopwatchReset,
            _ => return Err(usage().into()),
        }),
        [cmd, sub] if cmd == "clipboard" && sub == "list" => Request::ClipboardList,
        [cmd, sub] if cmd == "clipboard" && sub == "clear" => Request::ClipboardClear,
        [cmd, sub, n] if cmd == "clipboard" && sub == "pick" => Request::ClipboardPick(n.parse()?),
        [cmd, id] if cmd == "close-window" => Request::CloseWindow(id.parse()?),
        [cmd, id] if cmd == "focus-window" => Request::FocusWindow(id.parse()?),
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
    Ok(Command::Send(request))
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let request = match parse(args)? {
        Command::Help => {
            println!("{}", usage());
            return Ok(());
        }
        Command::HelpJson => {
            println!("{}", serde_json::to_string_pretty(&help_json())?);
            return Ok(());
        }
        Command::Schema => {
            println!("{}", serde_json::to_string_pretty(&schema_json())?);
            return Ok(());
        }
        Command::MemJson => {
            if let Response::Mem(status) = Socket::connect()?
                .send(&Request::Mem)?
                .map_err(|e| format!("subline: {e}"))?
            {
                println!("{}", serde_json::to_string_pretty(&status)?);
            }
            return Ok(());
        }
        Command::Restart(request) => return restart(request),
        Command::ChooseShare { dmenu } => return choose_share(dmenu),
        Command::PickColor(format) => return pick_color(&format),
        Command::PressKeys(keys) => return press_keys(&keys),
        Command::Send(request) => request,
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
        Response::Layout(mut doc) => {
            // Asked here, off the compositor's loop: they ask other programs.
            crate::preset::fill_records(&mut doc);
            println!("{}", serde_json::to_string_pretty(&doc)?)
        }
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
        Response::KeyboardBacklight { value, max } => println!("{value}/{max}"),
        Response::Shot { path, size: [w, h] } => println!("{}\t{w}x{h}", path.display()),
        Response::Timer(id) => println!("{id}"),
        Response::Opened(id) => println!("{id}"),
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
    if let Some(c) = &s.content {
        let frames = |us: u64| us as f64 / s.refresh_us.max(1) as f64;
        println!(
            "content age (a window's commit to the vblank that shows it): {} commits shown, {} replaced before a frame held them",
            c.shown, c.replaced
        );
        println!(
            "  commit>shown  p50 {:>6.2}  p90 {:>6.2}  p99 {:>6.2}  max {:>6.2} ms   ({:.2} / {:.2} / {:.2} frames)",
            ms(c.age.p50_us),
            ms(c.age.p90_us),
            ms(c.age.p99_us),
            ms(c.age.max_us),
            frames(c.age.p50_us),
            frames(c.age.p90_us),
            frames(c.age.p99_us)
        );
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
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use subline_ipc::{
        CountdownCommand, PadLogCommand, PerfCommand, PresetCommand, Rendition, Request,
        ShareTarget, ShotTarget, SwitchKind, TutorialCommand,
    };

    use super::{Command, USAGE, combo, help_json, key_code, parse, schema_json, share_line_is};

    fn abs(path: &str) -> PathBuf {
        std::path::absolute(path).unwrap()
    }

    fn send(request: Request) -> Option<Command> {
        Some(Command::Send(request))
    }

    fn pen(kind: subline_ipc::PenKind, at: [f64; 2], pressure: f64, eraser: bool) -> Request {
        Request::Pen(subline_ipc::PenInput {
            kind,
            at,
            pressure,
            tilt: [0.0; 2],
            eraser,
            time_us: None,
        })
    }

    fn table() -> Vec<(&'static str, Option<Command>)> {
        use subline_ipc::PenKind;
        let output = |name: &str| subline_ipc::OutputChange {
            name: name.to_owned(),
            ..Default::default()
        };
        let shot = |target, path: Option<&str>| {
            send(Request::Shot {
                target,
                path: path.map(abs),
            })
        };
        vec![
            ("help", Some(Command::Help)),
            ("help --json", Some(Command::HelpJson)),
            ("help --yaml", None),
            ("schema", Some(Command::Schema)),
            ("version", send(Request::Version)),
            ("state", send(Request::State)),
            ("layout", send(Request::Layout { grid: None })),
            ("layout --grid 2", send(Request::Layout { grid: Some(2) })),
            ("layout --grid", None),
            (
                "open terminal",
                send(Request::Open {
                    opens: "terminal".into(),
                    place: None,
                }),
            ),
            (
                "open terminal floating",
                send(Request::Open {
                    opens: "terminal".into(),
                    place: Some(subline_ipc::Place::Floating),
                }),
            ),
            (
                "open spawn:foot --grid 2 --cell 0,0",
                send(Request::Open {
                    opens: "spawn:foot".into(),
                    place: Some(subline_ipc::Place::Cell {
                        grid: 2,
                        cell: Some(subline_ipc::CellAt::MIDDLE),
                    }),
                }),
            ),
            (
                "open files --drawer left.bottom",
                send(Request::Open {
                    opens: "files".into(),
                    place: Some(subline_ipc::Place::Drawer {
                        zone: "left.bottom".into(),
                    }),
                }),
            ),
            ("open files --cell 2", None),
            ("open files floating --grid 2", None),
            (
                "move-window 12 --grid 3",
                send(Request::MoveWindow {
                    id: 12,
                    place: subline_ipc::Place::Cell {
                        grid: 3,
                        cell: None,
                    },
                }),
            ),
            ("move-window 12", None),
            ("move-window 12 floating", None),
            ("attention 12", send(Request::Attention(12))),
            (
                "renumber-grid 1 5",
                send(Request::RenumberGrid { grid: 1, to: 5 }),
            ),
            ("renumber-grid 1", None),
            ("arrange", None),
            (
                "arrange /dev/null",
                send(Request::Arrange(subline_ipc::Arrangement::default())),
            ),
            ("bindings", send(Request::Bindings)),
            ("events", send(Request::EventStream)),
            ("outputs", send(Request::Outputs)),
            (
                "screenshot a.png",
                send(Request::Screenshot {
                    path: abs("a.png"),
                    output: None,
                    rendition: Rendition::Clean { cursor: true },
                }),
            ),
            (
                "screenshot --shown a.png",
                send(Request::Screenshot {
                    path: abs("a.png"),
                    output: None,
                    rendition: Rendition::AsShown,
                }),
            ),
            (
                "screenshot --shown a.png DSI-1",
                send(Request::Screenshot {
                    path: abs("a.png"),
                    output: Some("DSI-1".into()),
                    rendition: Rendition::AsShown,
                }),
            ),
            (
                "screenshot a.png DSI-1",
                send(Request::Screenshot {
                    path: abs("a.png"),
                    output: Some("DSI-1".into()),
                    rendition: Rendition::Clean { cursor: true },
                }),
            ),
            ("screenshot", None),
            (
                "replay t.jsonl",
                send(Request::Replay {
                    path: abs("t.jsonl"),
                }),
            ),
            ("replay", None),
            (
                "perform overview",
                send(Request::action(subline_ipc::Action::Overview)),
            ),
            ("perform grid:3", send(Request::grid(3))),
            ("action overview", None),
            ("cell 2", None),
            ("grid 3", None),
            ("send-to-grid 1", None),
            (
                "perform super+shift+s",
                send(Request::Perform("super+shift+s".into())),
            ),
            (
                "perform ctrl alt x",
                send(Request::Perform("ctrl alt x".into())),
            ),
            ("perform", None),
            ("drawer 1", send(Request::Drawer(1))),
            (
                "timer 90.5",
                send(Request::Countdown(CountdownCommand::Timer {
                    ms: 90_500,
                    sound: true,
                    notify: true,
                })),
            ),
            ("timer 0", None),
            (
                "timer pause 3",
                send(Request::Countdown(CountdownCommand::Pause(3))),
            ),
            ("timer stop 3", None),
            (
                "stopwatch reset",
                send(Request::Countdown(CountdownCommand::StopwatchReset)),
            ),
            (
                "drawer-button 1 take-out",
                send(Request::DrawerButton {
                    drawer: 1,
                    button: "take-out".into(),
                }),
            ),
            ("drawer-button x close", None),
            (
                "output-set DSI-1",
                send(Request::OutputSet(vec![output("DSI-1")])),
            ),
            (
                "output-set DSI-1 off",
                send(Request::OutputSet(vec![subline_ipc::OutputChange {
                    enabled: Some(false),
                    ..output("DSI-1")
                }])),
            ),
            (
                "output-set HDMI-A-1 on mode 1920x1080@60 scale 1.5 transform flipped-90 position 10,20 mirror none",
                send(Request::OutputSet(vec![subline_ipc::OutputChange {
                    enabled: Some(true),
                    mode: Some("1920x1080@60".into()),
                    scale: Some(1.5),
                    transform: Some("flipped-90".into()),
                    position: Some([10, 20]),
                    mirror: Some(String::new()),
                    ..output("HDMI-A-1")
                }])),
            ),
            (
                "output-set HDMI-A-1 mirror DSI-1",
                send(Request::OutputSet(vec![subline_ipc::OutputChange {
                    mirror: Some("DSI-1".into()),
                    ..output("HDMI-A-1")
                }])),
            ),
            ("output-set DSI-1 scale big", None),
            ("output-set DSI-1 mode", None),
            ("output-set DSI-1 sideways", None),
            ("output-set", None),
            ("perf on", send(Request::Perf(PerfCommand::On))),
            ("perf off", send(Request::Perf(PerfCommand::Off))),
            ("perf status", send(Request::Perf(PerfCommand::Status))),
            ("perf reset", send(Request::Perf(PerfCommand::Reset))),
            (
                "perf dump",
                send(Request::Perf(PerfCommand::Dump {
                    path: abs("subline-perf.jsonl"),
                })),
            ),
            (
                "perf dump p.jsonl",
                send(Request::Perf(PerfCommand::Dump {
                    path: abs("p.jsonl"),
                })),
            ),
            (
                "perf overlay on",
                send(Request::Perf(PerfCommand::Overlay(true))),
            ),
            (
                "perf overlay off",
                send(Request::Perf(PerfCommand::Overlay(false))),
            ),
            ("perf overlay", None),
            ("perf", None),
            ("mem", send(Request::Mem)),
            ("mem --json", Some(Command::MemJson)),
            ("pad-log on", send(Request::PadLog(PadLogCommand::On))),
            ("pad-log off", send(Request::PadLog(PadLogCommand::Off))),
            (
                "pad-log status",
                send(Request::PadLog(PadLogCommand::Status)),
            ),
            (
                "pad-log dump",
                send(Request::PadLog(PadLogCommand::Dump {
                    path: abs("subline-pad.jsonl"),
                })),
            ),
            (
                "pad-log dump q.jsonl",
                send(Request::PadLog(PadLogCommand::Dump {
                    path: abs("q.jsonl"),
                })),
            ),
            ("pad-log", None),
            (
                "preset save",
                send(Request::Preset(PresetCommand::Save {
                    name: None,
                    grid: None,
                })),
            ),
            (
                "preset save work --grid 2",
                send(Request::Preset(PresetCommand::Save {
                    name: Some("work".into()),
                    grid: Some(2),
                })),
            ),
            (
                "preset load work --grid 2",
                send(Request::Preset(PresetCommand::Load {
                    name: "work".into(),
                    grid: Some(2),
                })),
            ),
            (
                "preset load work",
                send(Request::Preset(PresetCommand::Load {
                    name: "work".into(),
                    grid: None,
                })),
            ),
            ("preset list", send(Request::Preset(PresetCommand::List))),
            (
                "preset rm work",
                send(Request::Preset(PresetCommand::Remove {
                    name: "work".into(),
                })),
            ),
            (
                "preset mv work play",
                send(Request::Preset(PresetCommand::Rename {
                    from: "work".into(),
                    to: "play".into(),
                })),
            ),
            ("preset list --grid 1", None),
            ("preset save --grid", None),
            ("preset save --grid x", None),
            ("preset", None),
            ("inputs", send(Request::Inputs)),
            ("language ko", send(Request::Language("ko".into()))),
            ("language", None),
            ("forget-typing", send(Request::ForgetTyping)),
            ("home-apps", send(Request::HomeApps)),
            ("home-menu", send(Request::HomeMenu)),
            ("home-buttons", send(Request::HomeButtons)),
            ("home-found", send(Request::HomeFound)),
            ("close-window 7", send(Request::CloseWindow(7))),
            ("focus-window 7", send(Request::FocusWindow(7))),
            ("focus-window seven", None),
            ("screen on", send(Request::ScreenPower(true))),
            ("screen off", send(Request::ScreenPower(false))),
            ("screen dim", None),
            ("sensor left-up", send(Request::Sensor("left-up".into()))),
            ("rotation-lock on", send(Request::RotationLock(Some(true)))),
            (
                "rotation-lock off",
                send(Request::RotationLock(Some(false))),
            ),
            ("rotation-lock toggle", send(Request::RotationLock(None))),
            ("rotation-lock maybe", None),
            (
                "switch lid on",
                send(Request::Switch {
                    switch: SwitchKind::Lid,
                    on: true,
                }),
            ),
            (
                "switch tablet-mode off",
                send(Request::Switch {
                    switch: SwitchKind::TabletMode,
                    on: false,
                }),
            ),
            ("switch dock on", None),
            ("light 120", send(Request::Light(120.0))),
            ("light bright", None),
            ("backlight", send(Request::Backlight(None))),
            ("backlight 40", send(Request::Backlight(Some(40)))),
            ("backlight dim", None),
            ("keyboard-backlight", send(Request::KeyboardBacklight(None))),
            (
                "keyboard-backlight 2",
                send(Request::KeyboardBacklight(Some(2))),
            ),
            ("keyboard-backlight bright", None),
            ("input-pad on", send(Request::InputPad(true))),
            ("input-pad off", send(Request::InputPad(false))),
            ("restart", Some(Command::Restart(Request::Restart))),
            (
                "restart ./subline-new",
                Some(Command::Restart(Request::RestartInto {
                    binary: abs("./subline-new"),
                })),
            ),
            ("restart a b", None),
            ("choose-share", Some(Command::ChooseShare { dmenu: false })),
            (
                "choose-share --dmenu",
                Some(Command::ChooseShare { dmenu: true }),
            ),
            ("choose-share --menu", None),
            ("pick-color", Some(Command::PickColor("hex".into()))),
            ("pick-color hsl", Some(Command::PickColor("hsl".into()))),
            ("pick-color cmyk", None),
            (
                "tutorial start",
                send(Request::Tutorial(TutorialCommand::Start(None))),
            ),
            (
                "tutorial start 2.3",
                send(Request::Tutorial(TutorialCommand::Start(Some(
                    "2.3".into(),
                )))),
            ),
            (
                "tutorial next",
                send(Request::Tutorial(TutorialCommand::Next)),
            ),
            (
                "tutorial stop",
                send(Request::Tutorial(TutorialCommand::Stop)),
            ),
            ("tutorial", None),
            ("app-shortcuts", send(Request::AppShortcuts)),
            (
                "app-shortcut-remove org.app quit",
                send(Request::AppShortcutRemove {
                    app_id: "org.app".into(),
                    id: "quit".into(),
                }),
            ),
            ("app-shortcut-remove org.app", None),
            ("shaders", send(Request::Shaders)),
            (
                "pen in 0.5 0.25",
                send(pen(PenKind::In, [0.5, 0.25], 0.0, false)),
            ),
            (
                "pen out 0 0",
                send(pen(PenKind::Out, [0.0, 0.0], 0.0, false)),
            ),
            (
                "pen motion 1 1 0.5",
                send(pen(PenKind::Motion, [1.0, 1.0], 0.5, false)),
            ),
            (
                "pen down 0.1 0.2 0.7 eraser",
                send(pen(PenKind::Down, [0.1, 0.2], 0.7, true)),
            ),
            (
                "pen up 0.1 0.2 eraser",
                send(pen(PenKind::Up, [0.1, 0.2], 0.0, true)),
            ),
            ("pen hover 0 0", None),
            ("pen down 0 0 high", None),
            ("pen down x 0", None),
            ("pen down 0", None),
            ("pen-tablet on", send(Request::PenTablet(true))),
            ("pen-tablet off", send(Request::PenTablet(false))),
            (
                "key up ctrl+v a",
                Some(Command::PressKeys(vec![
                    "up".into(),
                    "ctrl+v".into(),
                    "a".into(),
                ])),
            ),
            ("key", None),
            ("clipboard list", send(Request::ClipboardList)),
            ("clipboard clear", send(Request::ClipboardClear)),
            ("clipboard pick 2", send(Request::ClipboardPick(2))),
            ("clipboard pick", None),
            ("shot display", shot(ShotTarget::Display(None), None)),
            (
                "shot display DSI-1",
                shot(ShotTarget::Display(Some("DSI-1".into())), None),
            ),
            (
                "shot display DSI-1 s.png",
                shot(ShotTarget::Display(Some("DSI-1".into())), Some("s.png")),
            ),
            ("shot all", shot(ShotTarget::All, None)),
            ("shot window", shot(ShotTarget::Window(None), None)),
            (
                "shot window 9 w.png",
                shot(ShotTarget::Window(Some(9)), Some("w.png")),
            ),
            (
                "shot region DSI-1 1,2,30,40 r.png",
                shot(
                    ShotTarget::Region {
                        output: "DSI-1".into(),
                        rect: [1, 2, 30, 40],
                    },
                    Some("r.png"),
                ),
            ),
            ("shot region DSI-1 1,2,30", None),
            ("shot window nine", None),
            ("shot", None),
            ("frobnicate", None),
            ("", None),
        ]
    }

    fn argv(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn every_command_form_in_the_usage_parses_to_its_request_and_the_wrong_ones_are_refused() {
        for (line, expected) in table() {
            let parsed = parse(&argv(line)).ok();
            assert_eq!(parsed, expected, "subline msg {line}");
        }
    }

    #[test]
    fn the_usage_and_the_table_name_the_same_commands() {
        let in_usage: BTreeSet<&str> = USAGE
            .iter()
            .flat_map(|line| line.commands)
            .filter_map(|command| command.split(' ').next())
            .collect();
        let accepted: BTreeSet<String> = table()
            .into_iter()
            .filter(|(_, expected)| expected.is_some())
            .filter_map(|(line, _)| line.split(' ').next().map(str::to_owned))
            .collect();
        for word in &in_usage {
            assert!(
                accepted.contains(*word),
                "the usage names {word:?}, which no table row parses"
            );
        }
        for word in &accepted {
            assert!(
                in_usage.contains(word.as_str()),
                "the table parses {word:?}, which the usage does not name"
            );
        }
        assert!(in_usage.len() > 40, "{in_usage:?}");
    }

    /// The agent skill names only commands there are, and its whole commands parse.
    #[test]
    fn the_skill_for_agents_names_the_commands_there_are() {
        let files = [
            include_str!("../../../tools/agent/subline/SKILL.md"),
            include_str!("../../../tools/agent/subline/arrange.md"),
        ];
        let heads: Vec<&str> = USAGE
            .iter()
            .flat_map(|l| l.commands)
            .filter_map(|c| c.split_whitespace().next())
            .collect();
        let (mut named, mut parsed) = (0, 0);
        for skill in files {
            for (i, _) in skill.match_indices("subline msg ") {
                let rest = &skill[i + "subline msg ".len()..];
                let head: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                    .collect();
                assert!(heads.contains(&head.as_str()), "{head:?} is no command");
                named += 1;
            }
            let whole = skill.split('`').skip(1).step_by(2).filter(|span| {
                span.starts_with("subline msg ") && !span.contains(['<', '[', '$', '/'])
            });
            for span in whole {
                let args: Vec<String> =
                    span.split_whitespace().skip(2).map(str::to_owned).collect();
                assert!(parse(&args).is_ok(), "{span}");
                parsed += 1;
            }
        }
        assert!(named > 10, "{named}");
        assert!(parsed > 3, "{parsed}");
    }

    #[test]
    fn the_schemas_example_is_a_document_and_every_request_is_listed() {
        let schema = schema_json();
        let example: subline_ipc::Arrangement =
            serde_json::from_value(schema["example"].clone()).unwrap();
        assert_eq!(example.grids[0].cells[0].windows.len(), 2);
        let help = help_json();
        let requests = help["requests"].as_array().unwrap();
        let count: usize = USAGE.iter().map(|l| l.commands.len()).sum();
        assert_eq!(requests.len(), count);
        assert!(requests.iter().any(|r| {
            r["command"]
                .as_str()
                .unwrap()
                .starts_with("subline msg open ")
        }));
    }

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
