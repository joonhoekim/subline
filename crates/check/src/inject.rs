//! `subline-check inject`: touches and keys through uinput, with the timing they were recorded or
//! built with.

use std::{
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use subline_gesture::{TouchEvent, Trace};

use crate::uinput::{Axes, Device, NAME_PREFIX, Pen, Touch};

pub const USAGE: &str = "usage: subline-check inject [--isolated [--usb]] [--axes WxH] <what>
  what: serve                      commands as JSON lines on stdin, a reply line each
        trace <file.jsonl>...      recorded traces (native panel coordinates), in real time
        tap X Y | long-press X Y MS | swipe FINGERS X0 Y0 X1 Y1 MS | edge top|bottom|left|right ALONG MM MS [REST_MS]
        pinch FINGERS X Y FROM_MM TO_MM MS
                                   X, Y are fractions of the built-in display as seen (IPC outputs gives its turn)
        text STRING | key COMBO     e.g. key alt+F11
  --isolated  names the devices so the udev rule (tools/check/install.sh) puts them on a seat of
              their own: no session takes them, only a reader opened on the node
  --usb       names them so the DRM check's rule (tools/drm-check.sh) says they are on USB:
              subline maps the touchscreen as a USB touch monitor's (`[touch] output`)
  --axes      the touchscreen's axes when there is no panel to copy them from";

/// What `serve` reads, one per line.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Command {
    /// A trace file, played with its own timing.
    Play(PathBuf),
    /// Keys as `key` takes them, one combo each, pressed and released in turn.
    Keys(Vec<String>),
    Text(String),
    /// A pen tablet made (it is made by the first stroke otherwise) or taken away, as an input
    /// daemon that starts over does with its own.
    PenDevice(bool),
    /// A pen's stroke in real time: in range at the first point, down, through the points (0..1
    /// of the panel as mounted) `hz` a second, up, and out of range unless it `stays`.
    PenStroke {
        points: Vec<(f64, f64)>,
        hz: f64,
        #[serde(default)]
        eraser: bool,
        #[serde(default)]
        stays: bool,
    },
    /// A convertible's tablet-mode switch turned on (the keyboard folded away or taken off) or
    /// off; the first makes the switch, already turned so.
    TabletMode(bool),
}

/// What `serve` says first: where its devices are.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ready {
    pub touch: String,
    pub touch_node: Option<PathBuf>,
    pub keyboard: String,
    pub keyboard_node: Option<PathBuf>,
    /// The panel the axes were copied from.
    pub like: Option<String>,
}

pub struct Injector {
    pub touch: Touch,
    pub keyboard: Device,
    pub like: Option<String>,
    pen: Option<Pen>,
    tablet_switch: Option<Device>,
    prefix: String,
    axes: Axes,
}

impl Injector {
    pub fn new(isolated: bool, usb: bool, axes: Option<Axes>) -> io::Result<Self> {
        let prefix = match (isolated, usb) {
            (true, true) => format!("{NAME_PREFIX} isolated usb"),
            (true, false) => format!("{NAME_PREFIX} isolated"),
            (false, _) => NAME_PREFIX.to_owned(),
        };
        let panel = crate::uinput::panel_touchscreen();
        let like = panel
            .as_ref()
            .map(|(path, name, _)| format!("{name} ({})", path.display()));
        let axes = panel
            .map(|(_, _, axes)| axes)
            .or(axes)
            .unwrap_or(Axes::pixels(1904, 3040));
        let touch = Touch::new(
            Device::touchscreen(&format!("{prefix} touchscreen"), axes)?,
            axes,
        );
        let keyboard = Device::keyboard(&format!("{prefix} keyboard"))?;
        Ok(Self {
            touch,
            keyboard,
            like,
            pen: None,
            tablet_switch: None,
            prefix,
            axes,
        })
    }

    pub fn ready(&self) -> Ready {
        Ready {
            touch: self.touch.device.name.clone(),
            touch_node: self.touch.device.node.clone(),
            keyboard: self.keyboard.name.clone(),
            keyboard_node: self.keyboard.node.clone(),
            like: self.like.clone(),
        }
    }

    pub fn play(&mut self, trace: &Trace) -> io::Result<()> {
        let Some(first) = trace.events.first().map(|e| e.t_us) else {
            return Ok(());
        };
        let start = Instant::now();
        let mut pending = false;
        for timed in &trace.events {
            let due = start + Duration::from_micros(timed.t_us.saturating_sub(first));
            if let Some(wait) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            }
            match timed.event {
                TouchEvent::Down { slot, x, y } => self.touch.down(slot, x, y)?,
                TouchEvent::Motion { slot, x, y } => self.touch.motion(slot, x, y)?,
                TouchEvent::Up { slot } => self.touch.up(slot)?,
                TouchEvent::Frame => {
                    self.touch.device.syn()?;
                    pending = false;
                    continue;
                }
                TouchEvent::Cancel => self.touch.cancel()?,
            }
            pending = true;
        }
        if pending {
            self.touch.device.syn()?;
        }
        // A trace cut short leaves no finger down.
        self.touch.cancel()
    }

    pub fn combo(&mut self, combo: &str) -> io::Result<()> {
        if self.keyboard.grabbed_elsewhere() {
            return Err(io::Error::other(format!(
                "{} is held by another program (a key remapper such as keyd or kanata grabs every keyboard): its keys would go to the session it serves, not here. Leave out vendor:product 5355:0001 there",
                self.keyboard.name
            )));
        }
        let codes = combo
            .split('+')
            .map(|k| {
                key_code(k).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, format!("no key {k}"))
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        for &code in &codes {
            self.keyboard.key(code, true)?;
            std::thread::sleep(Duration::from_millis(25));
        }
        for &code in codes.iter().rev() {
            self.keyboard.key(code, false)?;
            std::thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    }

    pub fn text(&mut self, text: &str) -> io::Result<()> {
        for c in text.chars() {
            let combo = char_combo(c).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, format!("cannot type {c:?}"))
            })?;
            self.combo(&combo)?;
        }
        Ok(())
    }

    /// The pen's tablet, made if it is not there; libinput is given a moment to take a new one.
    fn pen(&mut self) -> io::Result<&mut Pen> {
        if self.pen.is_none() {
            self.pen = Some(Pen {
                device: Device::pen(&format!("{} pen", self.prefix), self.axes)?,
                axes: self.axes,
            });
            std::thread::sleep(Duration::from_millis(500));
        }
        Ok(self.pen.as_mut().unwrap())
    }

    pub fn pen_stroke(
        &mut self,
        points: &[(f64, f64)],
        hz: f64,
        eraser: bool,
        stays: bool,
    ) -> io::Result<()> {
        let Some(&(x, y)) = points.first() else {
            return Ok(());
        };
        let pen = self.pen()?;
        pen.range(x, y, eraser, true)?;
        std::thread::sleep(Duration::from_millis(30));
        pen.tip(x, y, 0.5)?;
        let start = Instant::now();
        for (i, &(x, y)) in points.iter().enumerate().skip(1) {
            if let Some(wait) = Duration::from_secs_f64(i as f64 / hz).checked_sub(start.elapsed())
            {
                std::thread::sleep(wait);
            }
            pen.motion(x, y)?;
        }
        let (x, y) = points[points.len() - 1];
        std::thread::sleep(Duration::from_millis(30));
        pen.tip(x, y, 0.0)?;
        if !stays {
            std::thread::sleep(Duration::from_millis(30));
            pen.range(x, y, eraser, false)?;
        }
        Ok(())
    }

    pub fn run(&mut self, command: &Command) -> io::Result<()> {
        match command {
            Command::PenDevice(true) => self.pen().map(|_| ()),
            Command::PenDevice(false) => {
                self.pen = None;
                Ok(())
            }
            Command::PenStroke {
                points,
                hz,
                eraser,
                stays,
            } => self.pen_stroke(points, *hz, *eraser, *stays),
            Command::TabletMode(on) => match &mut self.tablet_switch {
                Some(switch) => switch.tablet_mode(*on),
                None => {
                    self.tablet_switch = Some(Device::tablet_switch(
                        &format!("{} tablet mode switch", self.prefix),
                        *on,
                    )?);
                    Ok(())
                }
            },
            Command::Play(path) => self.play(&Trace::read(path)?),
            Command::Keys(combos) => combos.iter().try_for_each(|c| self.combo(c)),
            Command::Text(text) => self.text(text),
        }
    }
}

/// Evdev codes by the names xkb and humans use.
pub fn key_code(name: &str) -> Option<u16> {
    let lower = name.to_ascii_lowercase();
    const ROWS: [(&str, u16); 4] = [
        ("1234567890", 2),
        ("qwertyuiop", 16),
        ("asdfghjkl", 30),
        ("zxcvbnm", 44),
    ];
    if lower.chars().count() == 1 {
        let c = lower.chars().next()?;
        for (row, first) in ROWS {
            if let Some(i) = row.find(c) {
                return Some(first + i as u16);
            }
        }
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return match n {
            1..=10 => Some(58 + n),
            11 => Some(87),
            12 => Some(88),
            _ => None,
        };
    }
    Some(match lower.as_str() {
        "esc" | "escape" => 1,
        "minus" | "-" => 12,
        "equal" | "=" => 13,
        "backspace" => 14,
        "tab" => 15,
        "enter" | "return" => 28,
        "ctrl" | "control" => 29,
        "semicolon" | ";" => 39,
        "apostrophe" | "'" => 40,
        "shift" => 42,
        "comma" | "," => 51,
        "dot" | "period" | "." => 52,
        "slash" | "/" => 53,
        "alt" => 56,
        "ralt" | "rightalt" | "altgr" => 100,
        "hangul" => 122,
        "space" => 57,
        "home" => 102,
        "up" => 103,
        "pageup" => 104,
        "left" => 105,
        "right" => 106,
        "end" => 107,
        "down" => 108,
        "pagedown" => 109,
        "delete" => 111,
        "super" | "mod" | "meta" => 125,
        _ => return None,
    })
}

fn char_combo(c: char) -> Option<String> {
    Some(match c {
        ' ' => "space".into(),
        '\n' => "enter".into(),
        '+' => "shift+equal".into(),
        c if c.is_ascii_uppercase() => format!("shift+{}", c.to_ascii_lowercase()),
        c if key_code(&c.to_string()).is_some() => c.to_string(),
        _ => return None,
    })
}

fn parse_axes(s: &str) -> Option<Axes> {
    let (w, h) = s.split_once('x')?;
    Some(Axes::pixels(w.parse().ok()?, h.parse().ok()?))
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = args.to_vec();
    let (mut isolated, mut usb, mut axes) = (false, false, None);
    while let Some(flag) = args.first().filter(|a| a.starts_with("--")).cloned() {
        args.remove(0);
        match flag.as_str() {
            "--isolated" => isolated = true,
            "--usb" => usb = true,
            "--axes" if !args.is_empty() => axes = Some(parse_axes(&args.remove(0)).ok_or(USAGE)?),
            _ => return Err(USAGE.into()),
        }
    }
    // A device on USB without the isolated seat would land on the live session.
    if usb && !isolated {
        return Err(USAGE.into());
    }
    let mut injector = Injector::new(isolated, usb, axes)?;
    if args.first().map(String::as_str) == Some("serve") {
        return serve(&mut injector);
    }
    let ready = injector.ready();
    eprintln!(
        "touch {} at {:?}, keyboard at {:?}",
        ready.touch, ready.touch_node, ready.keyboard_node
    );
    if !isolated {
        crate::live::wait_for_inputs(&ready, Duration::from_secs(5));
    } else {
        std::thread::sleep(Duration::from_secs(1));
    }
    let f = |s: &String| s.parse::<f64>().map_err(|_| USAGE);
    let n = |s: &String| s.parse::<u64>().map_err(|_| USAGE);
    let screen = || {
        crate::live::panel_screen().unwrap_or(crate::gestures::Screen::new(
            [0, 0, 952, 1520],
            [0, 0],
            "normal",
        ))
    };
    use crate::gestures::{self as g, Edge};
    match args.as_slice() {
        [cmd, files @ ..] if cmd == "trace" && !files.is_empty() => {
            for file in files {
                injector.play(&Trace::read(Path::new(file))?)?;
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        [cmd, x, y] if cmd == "tap" => injector.play(&g::tap(screen(), (f(x)?, f(y)?)))?,
        [cmd, x, y, ms] if cmd == "long-press" => {
            injector.play(&g::long_press(screen(), (f(x)?, f(y)?), n(ms)?))?
        }
        [cmd, fingers, x0, y0, x1, y1, ms] if cmd == "swipe" => injector.play(&g::swipe(
            screen(),
            n(fingers)? as usize,
            (f(x0)?, f(y0)?),
            (f(x1)?, f(y1)?),
            n(ms)?,
            0,
        ))?,
        [cmd, edge, along, mm, ms, rest @ ..] if cmd == "edge" && rest.len() <= 1 => {
            let edge = match edge.as_str() {
                "top" => Edge::Top,
                "bottom" => Edge::Bottom,
                "left" => Edge::Left,
                "right" => Edge::Right,
                _ => return Err(USAGE.into()),
            };
            let rest = rest.first().map(n).transpose()?.unwrap_or(0);
            injector.play(&g::edge(screen(), edge, f(along)?, f(mm)?, n(ms)?, rest))?
        }
        [cmd, fingers, x, y, from, to, ms] if cmd == "pinch" => injector.play(&g::pinch(
            screen(),
            n(fingers)? as usize,
            (f(x)?, f(y)?),
            f(from)?,
            f(to)?,
            n(ms)?,
            0,
        ))?,
        [cmd, text] if cmd == "text" => injector.text(text)?,
        [cmd, combo] if cmd == "key" => injector.combo(combo)?,
        _ => return Err(USAGE.into()),
    }
    // Let the last events reach their reader before the device goes.
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}

fn serve(injector: &mut Injector) -> Result<(), Box<dyn std::error::Error>> {
    let mut out = io::stdout().lock();
    writeln!(out, "{}", serde_json::to_string(&injector.ready())?)?;
    out.flush()?;
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Command>(&line) {
            Ok(command) => injector
                .run(&command)
                .map_or_else(|e| format!("error: {e}"), |()| "ok".into()),
            Err(e) => format!("error: {e}"),
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_by_name() {
        assert_eq!(key_code("a"), Some(30));
        assert_eq!(key_code("F11"), Some(87));
        assert_eq!(key_code("f1"), Some(59));
        assert_eq!(key_code("Enter"), Some(28));
        assert_eq!(key_code("0"), Some(11));
        assert_eq!(key_code("m"), Some(50));
        assert_eq!(key_code("nope"), None);
        assert_eq!(char_combo('C').as_deref(), Some("shift+c"));
        assert_eq!(char_combo('+').as_deref(), Some("shift+equal"));
        assert_eq!(char_combo('한'), None);
    }

    #[test]
    fn commands_on_the_wire() {
        assert_eq!(
            serde_json::to_string(&Command::Keys(vec!["alt+F11".into()])).unwrap(),
            r#"{"keys":["alt+F11"]}"#
        );
        assert!(matches!(
            serde_json::from_str::<Command>(r#"{"play":"/tmp/x.jsonl"}"#).unwrap(),
            Command::Play(_)
        ));
    }
}
