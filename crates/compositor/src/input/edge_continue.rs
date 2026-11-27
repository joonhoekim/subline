//! A two-finger scroll resting at the touchpad's edge goes on (`subline-gesture`'s
//! `EdgeContinue`): libinput tells the scroll but not where the fingers are, so each touchpad's
//! event node is read beside it, never grabbed, and the scroll that goes on leaves as the
//! finger scroll before it did. `subline msg pad-log on` keeps what the fingers did, what was
//! decided and what the app was sent, for `status` and `dump`.

use std::{
    collections::VecDeque,
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
    time::Duration,
};

use smithay::{
    backend::input::{Axis, AxisSource, InputTime},
    input::pointer::AxisFrame,
    reexports::{
        calloop::{
            Interest, Mode, PostAction, RegistrationToken,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        input::Device,
    },
    utils::{Logical, Point},
};
use subline_gesture::{Contact, ContinueConfig, EdgeContinue, End, Note, Verdict};
use subline_ipc::{PadLogCommand, PadLogStatus, PadTrial};

use crate::state::Subline;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;
const BTN_LEFT: u16 = 0x110;
const BTN_MIDDLE: u16 = 0x112;
const BTN_TOOL_FINGER: u16 = 0x145;
const BTN_TOOL_QUINTTAP: u16 = 0x148;
const BTN_TOOL_DOUBLETAP: u16 = 0x14d;
const BTN_TOOL_TRIPLETAP: u16 = 0x14e;
const BTN_TOOL_QUADTAP: u16 = 0x14f;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const SLOTS: usize = 16;
/// `struct input_event` on 64-bit Linux: a timeval, then type, code and value.
const EVENT: usize = 24;

/// Apps throw the content on by how fast the scroll went just before its stop, each by a rule of
/// its own, so the stop of a scroll that went on by itself within `SETTLE_WINDOW_US` is kept
/// back and sent as fingers that rested would end one:
/// - `SETTLE_US` after the last scroll, when GTK (gtkeventcontrollerscroll.c, the scrolls of the
///   150 ms before the newest) and Firefox (apz.velocity_relevance_time_ms, 100) have none left;
/// - then `SETTLE_SCROLLS`, a frame each and `SETTLE_STEP_US` apart, which add up to nothing:
///   Chromium (wayland_event_source.cc, ComputeFlingVelocity) fits a line through the last
///   three scroll frames however old, and these are the three;
/// - then the stop `SETTLE_STOP_US` later, which Chromium takes for no throw at all when its
///   last pointer frame is more than 200 ms old.
const SETTLE_WINDOW_US: u64 = 200_000;
const SETTLE_US: u64 = 170_000;
const SETTLE_SCROLLS: [f64; 3] = [1.0 / 64.0, -2.0 / 64.0, 1.0 / 64.0];
const SETTLE_STEP_US: u64 = 8_000;
const SETTLE_STOP_US: u64 = 220_000;
/// A line of text, for the speed the settings tell in lines a second [logical px].
const LINE: f64 = 20.0;
const LOG_EVENTS: usize = 60_000;
const LOG_TRIALS: usize = 50;
/// The longest time an app weighs a throw by.
const LOG_LATE_US: u64 = 200_000;

/// One axis of a touchpad: where it begins, its units a mm and its length.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    min: i32,
    per_mm: f64,
    mm: f64,
}

/// The fingers on a touchpad, from its multitouch slots.
#[derive(Debug, Clone)]
struct Slots {
    ids: [i32; SLOTS],
    at: [(i32, i32); SLOTS],
    slot: usize,
    buttons: u8,
    /// How many fingers the touchpad says, which may be more than it has slots for.
    tool: u8,
    x: Span,
    y: Span,
}

impl Log {
    fn dump(&self, path: &Path) -> std::io::Result<()> {
        let mut out = std::io::BufWriter::new(File::create(path)?);
        for event in &self.events {
            writeln!(out, "{event}")?;
        }
        out.flush()
    }
}

impl Slots {
    fn new(x: Span, y: Span, slot: usize) -> Self {
        Self {
            ids: [-1; SLOTS],
            at: [(0, 0); SLOTS],
            slot: slot.min(SLOTS - 1),
            buttons: 0,
            tool: 0,
            x,
            y,
        }
    }

    /// One event; the end of a frame gives the fingers then, none while a button is down or
    /// more than two are on the pad.
    fn event(&mut self, kind: u16, code: u16, value: i32) -> Option<Vec<Contact>> {
        match (kind, code) {
            (EV_ABS, ABS_MT_SLOT) => self.slot = (value.max(0) as usize).min(SLOTS - 1),
            (EV_ABS, ABS_MT_TRACKING_ID) => self.ids[self.slot] = value,
            (EV_ABS, ABS_MT_POSITION_X) => self.at[self.slot].0 = value,
            (EV_ABS, ABS_MT_POSITION_Y) => self.at[self.slot].1 = value,
            (EV_KEY, BTN_LEFT..=BTN_MIDDLE) => {
                let bit = 1 << (code - BTN_LEFT);
                self.buttons = if value != 0 {
                    self.buttons | bit
                } else {
                    self.buttons & !bit
                };
            }
            (
                EV_KEY,
                BTN_TOOL_FINGER..=BTN_TOOL_QUINTTAP | BTN_TOOL_DOUBLETAP..=BTN_TOOL_QUADTAP,
            ) => {
                let fingers = match code {
                    BTN_TOOL_FINGER => 1,
                    BTN_TOOL_DOUBLETAP => 2,
                    BTN_TOOL_TRIPLETAP => 3,
                    BTN_TOOL_QUADTAP => 4,
                    _ => 5,
                };
                if value != 0 {
                    self.tool = fingers;
                } else if self.tool == fingers {
                    self.tool = 0;
                }
            }
            // The kernel dropped events: which fingers are down is not known until they lift.
            (EV_SYN, SYN_DROPPED) => self.ids = [-1; SLOTS],
            (EV_SYN, SYN_REPORT) => {
                if self.buttons != 0 || self.tool > 2 {
                    return Some(Vec::new());
                }
                let mm = |v: i32, span: Span| f64::from(v - span.min) / span.per_mm;
                return Some(
                    self.ids
                        .iter()
                        .zip(&self.at)
                        .filter(|(id, _)| **id >= 0)
                        .map(|(&id, &(x, y))| Contact {
                            id,
                            x: mm(x, self.x),
                            y: mm(y, self.y),
                        })
                        .collect(),
                );
            }
            _ => {}
        }
        None
    }

    fn size(&self) -> (f64, f64) {
        (self.x.mm, self.y.mm)
    }
}

/// `struct input_absinfo` of an axis: value, minimum, maximum, fuzz, flat, resolution.
fn absinfo(file: &File, axis: u16) -> std::io::Result<[i32; 6]> {
    let mut info = [0i32; 6];
    // EVIOCGABS(axis): _IOR('E', 0x40 + axis, struct input_absinfo).
    let request = 0x8000_0000 | (24 << 16) | (0x45 << 8) | (0x40 + libc::c_ulong::from(axis));
    // Safety: the ioctl writes one struct input_absinfo, six ints, which `info` holds.
    if unsafe { libc::ioctl(file.as_raw_fd(), request, info.as_mut_ptr()) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(info)
}

/// An axis from the kernel's range and resolution; a touchpad that tells no resolution is as
/// long as libinput says.
fn span(info: [i32; 6], mm: Option<f64>) -> Option<Span> {
    let [_, min, max, _, _, per_mm] = info;
    let range = f64::from(max - min);
    let per_mm = if per_mm > 0 {
        f64::from(per_mm)
    } else {
        range / mm.filter(|mm| *mm > 0.0)?
    };
    (range > 0.0).then_some(Span {
        min,
        per_mm,
        mm: range / per_mm,
    })
}

/// Opens a touchpad's event node to read beside libinput.
fn open(device: &Device) -> Result<(File, Slots), String> {
    // Safety: libinput's udev context is the one the device came from.
    let node = unsafe { device.udev_device() }
        .and_then(|d| d.devnode().map(|p| p.to_owned()))
        .ok_or("no event node")?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(&node)
        .map_err(|e| format!("{}: {e}", node.display()))?;
    let size = device.size();
    let axis = |code, mm: Option<f64>| {
        absinfo(&file, code)
            .ok()
            .and_then(|info| span(info, mm))
            .ok_or("no multitouch positions")
    };
    let x = axis(ABS_MT_POSITION_X, size.map(|s| s.0))?;
    let y = axis(ABS_MT_POSITION_Y, size.map(|s| s.1))?;
    let slot = absinfo(&file, ABS_MT_SLOT).map_or(0, |info| info[0].max(0) as usize);
    Ok((file, Slots::new(x, y, slot)))
}

struct Pad {
    id: u32,
    /// The touchpad read; none for one told over IPC.
    device: Option<Device>,
    /// The reading of its node; none when it could not be opened.
    source: Option<RegistrationToken>,
    slots: Option<Slots>,
    track: EdgeContinue,
}

/// A finger scroll's stop kept back until the scroll that went on has settled: when its next
/// step is due, and how many of `SETTLE_SCROLLS` are sent.
#[derive(Debug, Clone, Copy)]
struct Held {
    at: u64,
    axes: [bool; 2],
    step: usize,
}

/// What `pad-log` keeps: every event as a JSON line, and each scroll that went on in short.
#[derive(Default)]
struct Log {
    events: VecDeque<serde_json::Value>,
    trials: VecDeque<PadTrial>,
    /// What the app was sent of late: when, and how far.
    sent: VecDeque<(u64, f64)>,
}

impl Log {
    fn push(&mut self, at: u64, kind: &str, mut event: serde_json::Value) {
        event["ev"] = kind.into();
        event["t_ms"] = (at as f64 / 1000.0).into();
        if self.events.len() == LOG_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    fn axis(&mut self, at: u64, from: &str, by: (f64, f64)) {
        while self.sent.front().is_some_and(|s| s.0 + LOG_LATE_US < at) {
            self.sent.pop_front();
        }
        self.sent.push_back((at, by.0.hypot(by.1)));
        self.push(
            at,
            "axis",
            serde_json::json!({ "from": from, "dx": by.0, "dy": by.1 }),
        );
    }

    /// The app hears the stop: how long after the last scroll that went on, and how far it was
    /// sent in the time apps weigh a throw by.
    fn stop(&mut self, at: u64, went: Option<u64>, settled: bool) {
        let late = self
            .sent
            .iter()
            .filter(|s| s.0 + LOG_LATE_US >= at)
            .fold(0.0, |sum, s| sum + s.1);
        let after = went.map(|w| at.saturating_sub(w) / 1000);
        if let Some(trial) = self
            .trials
            .back_mut()
            .filter(|t| t.stop_after_ms.is_none() && t.end.is_some())
        {
            (trial.stop_after_ms, trial.late_px) = (after, late);
        }
        self.push(
            at,
            "stop-sent",
            serde_json::json!({ "after_ms": after, "late_px": late, "settled": settled }),
        );
    }

    fn note(&mut self, note: Note) {
        let mm = |v: f64| (v * 100.0).round() / 100.0;
        let places = |f: [(f64, f64); 2]| {
            serde_json::json!([[mm(f[0].0), mm(f[0].1)], [mm(f[1].0), mm(f[1].1)]])
        };
        match note {
            Note::Rest {
                at,
                since,
                fingers,
                vertical,
                to_edge,
                verdict,
            } => {
                let (told, speed) = match verdict {
                    Verdict::Goes { speed } => ("goes", Some(speed)),
                    Verdict::NoScroll => ("no-scroll", None),
                    Verdict::Outside => ("outside", None),
                };
                if let Some(speed) = speed {
                    if self.trials.len() == LOG_TRIALS {
                        self.trials.pop_front();
                    }
                    self.trials.push_back(PadTrial {
                        at_ms: at / 1000,
                        to_edge_mm: to_edge.unwrap_or_default(),
                        speed,
                        ran_ms: 0,
                        sent_px: 0.0,
                        end: None,
                        moved_mm: 0.0,
                        stop_after_ms: None,
                        late_px: 0.0,
                    });
                }
                let event = serde_json::json!({
                    "rested_ms": at.saturating_sub(since) / 1000, "fingers": places(fingers), "axis": if vertical { "y" } else { "x" },
                    "to_edge_mm": to_edge.map(mm), "verdict": told, "speed": speed,
                });
                self.push(at, "rest", event);
            }
            Note::End {
                at,
                why,
                fingers,
                moved,
                ran_us,
                sent,
            } => {
                let why = match why {
                    End::Lifted => "lifted",
                    End::Extra => "more-fingers",
                    End::Moved => "moved",
                    End::Stopped => "libinput-stop",
                    End::Taken => "taken",
                };
                if let Some(trial) = self.trials.back_mut().filter(|t| t.end.is_none()) {
                    (trial.ran_ms, trial.sent_px, trial.moved_mm, trial.end) =
                        (ran_us / 1000, sent, moved, Some(why.to_owned()));
                }
                self.push(at, "end", serde_json::json!({ "why": why, "fingers": fingers.map(places), "moved_mm": mm(moved), "ran_ms": ran_us / 1000, "sent": sent }));
            }
        }
    }
}

#[derive(Default)]
pub struct EdgeContinues {
    pads: Vec<Pad>,
    ids: u32,
    timer: Option<(RegistrationToken, u64)>,
    /// When the scroll last went on by itself, and which way.
    went: Option<(u64, (f64, f64))>,
    /// When the fingers last scrolled.
    scrolled: u64,
    /// What of it was too little for an event: the protocol's values are 1/256ths.
    carry: (f64, f64),
    held: Option<Held>,
    log: Option<Log>,
}

impl EdgeContinues {
    /// Whether a touchpad's fingers are read; none while nothing asks for them.
    pub fn reads(&self, device: &Device) -> Option<bool> {
        self.pads
            .iter()
            .find(|p| p.device.as_ref() == Some(device))
            .map(|p| p.source.is_some())
    }

    fn pad(
        &mut self,
        config: ContinueConfig,
        id: u32,
        device: Option<Device>,
        source: Option<RegistrationToken>,
        slots: Option<Slots>,
    ) -> &mut Pad {
        let mut track = EdgeContinue::new(config);
        track.noting(self.log.is_some());
        self.pads.push(Pad {
            id,
            device,
            source,
            slots,
            track,
        });
        self.pads.last_mut().unwrap()
    }

    fn frame(&mut self, at: u64, pad: u32, contacts: &[Contact]) {
        if let Some(log) = &mut self.log {
            let fingers: Vec<[f64; 2]> = contacts
                .iter()
                .map(|c| [(c.x * 100.0).round() / 100.0, (c.y * 100.0).round() / 100.0])
                .collect();
            log.push(
                at,
                "frame",
                serde_json::json!({ "pad": pad, "fingers": fingers }),
            );
        }
    }
}

fn config(s: &subline_config::Settings) -> Option<ContinueConfig> {
    s.flag("touchpad.edge_continue").then(|| ContinueConfig {
        edge_mm: s.number("touchpad.edge_continue_zone_mm"),
        speed: s.number("touchpad.edge_continue_lines_s") * LINE,
        delay_us: (s.number("touchpad.edge_continue_wait_ms") * 1000.0) as u64,
        leave_mm: s.number("touchpad.edge_continue_hold_mm"),
    })
}

impl Subline {
    /// libinput's clock, which the events beside these carry.
    fn input_now(&self) -> u64 {
        Duration::from(self.frames.clock.now()).as_micros() as u64
    }

    /// Reads every touchpad's fingers while `touchpad.edge_continue` is on, and none while off:
    /// then no node is opened at all. A touchpad that could not be read is tried again when the
    /// setting is turned on anew.
    pub fn edge_continue_configure(&mut self) {
        let Some(config) = config(&self.settings) else {
            for pad in std::mem::take(&mut self.input.edge_continue.pads) {
                if let Some(source) = pad.source {
                    self.loop_handle.remove(source);
                }
            }
            self.input.edge_continue.went = None;
            self.edge_continue_let_go();
            self.edge_continue_wake();
            return;
        };
        let devices = self.input.devices.clone();
        let (kept, gone): (Vec<Pad>, Vec<Pad>) = std::mem::take(&mut self.input.edge_continue.pads)
            .into_iter()
            .partition(|p| p.device.as_ref().is_none_or(|d| devices.contains(d)));
        self.input.edge_continue.pads = kept;
        for source in gone.into_iter().filter_map(|p| p.source) {
            self.loop_handle.remove(source);
        }
        for pad in &mut self.input.edge_continue.pads {
            pad.track.config = config;
        }
        for device in devices {
            if device.config_tap_finger_count() == 0
                || self.input.edge_continue.reads(&device).is_some()
            {
                continue;
            }
            self.input.edge_continue.ids += 1;
            let id = self.input.edge_continue.ids;
            let opened = open(&device).and_then(|(file, slots)| {
                let source = Generic::new(file, Interest::READ, Mode::Level);
                let token = self
                    .loop_handle
                    .insert_source(source, move |_, file, state| {
                        Ok(state.edge_continue_read(id, file))
                    })
                    .map_err(|e| e.to_string())?;
                Ok((token, slots))
            });
            let (source, slots) = match opened {
                Ok((token, slots)) => {
                    tracing::info!(name = %device.name(), size = ?slots.size(), "edge continuation: reading the touchpad");
                    (Some(token), Some(slots))
                }
                Err(err) => {
                    tracing::warn!(name = %device.name(), %err, "edge continuation: the touchpad's fingers cannot be read, so no scroll goes on at its edge");
                    (None, None)
                }
            };
            self.input
                .edge_continue
                .pad(config, id, Some(device), source, slots);
        }
        self.edge_continue_wake();
    }

    /// What the touchpad's node has to read, frame by frame.
    fn edge_continue_read(&mut self, id: u32, mut file: &File) -> PostAction {
        let mut buf = [0u8; EVENT * 64];
        loop {
            let n = match file.read(&mut buf) {
                Ok(n) if n >= EVENT => n,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                // Unplugged: libinput tells the device gone, which forgets the pad.
                _ => {
                    if let Some(pad) = self
                        .input
                        .edge_continue
                        .pads
                        .iter_mut()
                        .find(|p| p.id == id)
                    {
                        pad.source = None;
                    }
                    return PostAction::Remove;
                }
            };
            let now = self.input_now();
            for event in buf[..n].chunks_exact(EVENT) {
                let kind = u16::from_ne_bytes([event[16], event[17]]);
                let code = u16::from_ne_bytes([event[18], event[19]]);
                let value = i32::from_ne_bytes([event[20], event[21], event[22], event[23]]);
                let Some(pad) = self
                    .input
                    .edge_continue
                    .pads
                    .iter_mut()
                    .find(|p| p.id == id)
                else {
                    return PostAction::Remove;
                };
                let Some(slots) = &mut pad.slots else {
                    return PostAction::Remove;
                };
                if let Some(contacts) = slots.event(kind, code, value) {
                    pad.track.contacts(now, slots.size(), &contacts);
                    self.input.edge_continue.frame(now, id, &contacts);
                }
            }
        }
        self.edge_continue_wake();
        PostAction::Continue
    }

    /// Fingers on a touchpad of `size` mm, told over IPC instead of read from one.
    pub fn edge_continue_contacts(
        &mut self,
        size: (f64, f64),
        at: &[[f64; 2]],
    ) -> Result<(), String> {
        let config = config(&self.settings).ok_or("touchpad.edge_continue is off")?;
        let now = self.input_now();
        let pad = match self
            .input
            .edge_continue
            .pads
            .iter()
            .position(|p| p.device.is_none())
        {
            Some(i) => &mut self.input.edge_continue.pads[i],
            None => self.input.edge_continue.pad(config, 0, None, None, None),
        };
        let contacts: Vec<Contact> = at
            .iter()
            .enumerate()
            .map(|(i, &[x, y])| Contact { id: i as i32, x, y })
            .collect();
        pad.track.contacts(now, size, &contacts);
        self.input.edge_continue.frame(now, 0, &contacts);
        self.edge_continue_wake();
        Ok(())
    }

    /// A press, a pinch or a swipe has the touchpad, or the session went away: no scroll is
    /// left to go on.
    pub fn edge_continue_end(&mut self) {
        let now = self.input_now();
        for pad in &mut self.input.edge_continue.pads {
            pad.track.ended(now, End::Taken);
        }
        self.edge_continue_wake();
    }

    /// A finger scroll's frame on its way to the app: `delta` as it scrolls, `stopped` for the
    /// axes it ends. The stop of a scroll that just went on by itself waits until that has
    /// settled; fingers scrolling again before then scroll on in the scroll the app knows, which
    /// hears no stop between.
    pub fn finger_axis(
        &mut self,
        frame: AxisFrame,
        delta: Point<f64, Logical>,
        stopped: [bool; 2],
    ) {
        let now = self.input_now();
        if delta.x != 0.0 || delta.y != 0.0 {
            if self.input.edge_continue.held.take().is_some()
                && let Some(log) = &mut self.input.edge_continue.log
            {
                log.push(now, "stop-dropped", serde_json::json!({}));
            }
            self.input.edge_continue.scrolled = now;
            for pad in &mut self.input.edge_continue.pads {
                pad.track.scrolled(now, delta.x, delta.y);
            }
            if let Some(log) = &mut self.input.edge_continue.log {
                log.axis(now, "fingers", (delta.x, delta.y));
            }
        } else if stopped != [false; 2] {
            for pad in &mut self.input.edge_continue.pads {
                pad.track.ended(now, End::Stopped);
            }
            let went = self.input.edge_continue.went.map(|(at, _)| at);
            if let Some(went) = went.filter(|at| at + SETTLE_WINDOW_US > now) {
                let at = went.max(self.input.edge_continue.scrolled) + SETTLE_US;
                let held = self.input.edge_continue.held.get_or_insert(Held {
                    at,
                    axes: [false; 2],
                    step: 0,
                });
                held.axes = [held.axes[0] || stopped[0], held.axes[1] || stopped[1]];
                if let Some(log) = &mut self.input.edge_continue.log {
                    log.push(
                        now,
                        "stop-held",
                        serde_json::json!({ "until_ms": at as f64 / 1000.0 }),
                    );
                }
                self.edge_continue_wake();
                return;
            }
            if let Some(log) = &mut self.input.edge_continue.log {
                log.stop(now, went, false);
            }
        }
        self.edge_continue_wake();
        self.pointer_axis(frame, delta);
    }

    /// The next step of the stop kept back: a scroll too small to see, or the stop behind them.
    fn edge_continue_settle(&mut self) {
        let now = self.input_now();
        let Some(held) = &mut self.input.edge_continue.held else {
            return;
        };
        let way = self
            .input
            .edge_continue
            .went
            .map_or((0.0, 0.0), |(_, way)| way);
        if let Some(scroll) = SETTLE_SCROLLS.get(held.step).filter(|_| way != (0.0, 0.0)) {
            held.step += 1;
            held.at = now
                + if held.step == SETTLE_SCROLLS.len() {
                    SETTLE_STOP_US
                } else {
                    SETTLE_STEP_US
                };
            let along = |way: f64| {
                if way == 0.0 {
                    0.0
                } else {
                    way.signum() * scroll
                }
            };
            let by = (along(way.0), along(way.1));
            self.edge_continue_send(now, by, "settle");
        } else {
            self.edge_continue_let_go();
        }
        // Clients hear at the next frame, as they hear input.
        self.redraw_where_input_is();
    }

    /// Sends the stop kept back.
    fn edge_continue_let_go(&mut self) {
        let Some(held) = self.input.edge_continue.held.take() else {
            return;
        };
        let now = self.input_now();
        let went = self.input.edge_continue.went.take();
        if let Some(log) = &mut self.input.edge_continue.log {
            log.stop(now, went.map(|w| w.0), held.step == SETTLE_SCROLLS.len());
        }
        let mut frame = AxisFrame::new(InputTime::from_micros(now)).source(AxisSource::Finger);
        for (axis, stopped) in [Axis::Horizontal, Axis::Vertical]
            .into_iter()
            .zip(held.axes)
        {
            if stopped {
                frame = frame.stop(axis);
            }
        }
        self.pointer_axis(frame, Point::from((0.0, 0.0)));
    }

    fn edge_continue_send(&mut self, now: u64, by: (f64, f64), from: &str) {
        let mut frame = AxisFrame::new(InputTime::from_micros(now)).source(AxisSource::Finger);
        for (axis, amount) in [(Axis::Horizontal, by.0), (Axis::Vertical, by.1)] {
            if amount != 0.0 {
                frame = frame.value(axis, amount);
            }
        }
        if let Some(log) = &mut self.input.edge_continue.log {
            log.axis(now, from, by);
        }
        self.pointer_axis(frame, Point::from(by));
    }

    fn edge_continue_tick(&mut self) {
        let now = self.input_now();
        let mut by = self.input.edge_continue.carry;
        let mut went = false;
        for pad in &mut self.input.edge_continue.pads {
            if let Some((dx, dy)) = pad.track.tick(now) {
                by = (by.0 + dx, by.1 + dy);
                went = true;
            }
        }
        if went {
            let whole = (
                (by.0 * 256.0).trunc() / 256.0,
                (by.1 * 256.0).trunc() / 256.0,
            );
            self.input.edge_continue.carry = (by.0 - whole.0, by.1 - whole.1);
            self.input.edge_continue.went = Some((now, by));
            self.power_input();
            if whole != (0.0, 0.0) {
                self.edge_continue_send(now, whole, "continue");
                self.redraw_where_input_is();
            }
        }
        if self.input.edge_continue.held.is_some_and(|h| now >= h.at) {
            self.edge_continue_settle();
        }
        self.edge_continue_wake();
    }

    /// One timer for whatever is due first: a touchpad's next step or the stop kept back.
    fn edge_continue_wake(&mut self) {
        let this = &mut self.input.edge_continue;
        if !this.pads.iter().any(|p| p.track.going()) {
            this.carry = (0.0, 0.0);
        }
        if let Some(log) = &mut this.log {
            for pad in &mut this.pads {
                pad.track
                    .notes()
                    .into_iter()
                    .for_each(|note| log.note(note));
            }
        }
        let due = this
            .pads
            .iter()
            .filter_map(|p| p.track.deadline())
            .chain(this.held.map(|h| h.at))
            .min();
        if this.timer.map(|t| t.1) == due {
            return;
        }
        if let Some((token, _)) = this.timer.take() {
            self.loop_handle.remove(token);
        }
        let Some(due) = due else { return };
        let wait = Duration::from_micros(due.saturating_sub(self.input_now()));
        let timer = self
            .loop_handle
            .insert_source(Timer::from_duration(wait), |_, _, state| {
                state.input.edge_continue.timer = None;
                state.edge_continue_tick();
                TimeoutAction::Drop
            });
        self.input.edge_continue.timer = timer.ok().map(|token| (token, due));
    }

    /// `subline msg pad-log`: keeping costs nothing until `on`, which starts anew.
    pub fn pad_log_request(&mut self, command: PadLogCommand) -> Result<PadLogStatus, String> {
        let this = &mut self.input.edge_continue;
        match command {
            PadLogCommand::On => {
                let mut log = Log::default();
                let now = Duration::from(self.frames.clock.now()).as_micros() as u64;
                let pads: Vec<_> = this.pads.iter().map(|p| serde_json::json!({ "pad": p.id, "name": p.device.as_ref().map(|d| d.name().to_string()), "size_mm": p.slots.as_ref().map(Slots::size), "read": p.source.is_some() })).collect();
                let c = config(&self.settings);
                let told = c.map(|c| serde_json::json!({ "zone_mm": c.edge_mm, "speed": c.speed, "wait_ms": c.delay_us / 1000, "hold_mm": c.leave_mm }));
                log.push(now, "on", serde_json::json!({ "pads": pads, "config": told, "scroll_factor": super::scroll_factor(&self.settings, AxisSource::Finger) }));
                this.log = Some(log);
            }
            PadLogCommand::Off => this.log = None,
            PadLogCommand::Status => {}
            PadLogCommand::Dump { path } => this
                .log
                .as_ref()
                .ok_or("pad-log is off".to_owned())
                .and_then(|log| {
                    log.dump(&path)
                        .map_err(|e| format!("{}: {e}", path.display()))
                })?,
        }
        for pad in &mut this.pads {
            pad.track.noting(this.log.is_some());
        }
        Ok(PadLogStatus {
            on: this.log.is_some(),
            kept: this.log.as_ref().map_or(0, |l| l.events.len()),
            trials: this
                .log
                .as_ref()
                .map(|l| l.trials.iter().cloned().collect())
                .unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Type Cover's touchpad: 0..1924 by 0..1049, 20 units a mm.
    fn slots() -> Slots {
        let x = span([0, 0, 1924, 0, 0, 20], None).unwrap();
        let y = span([0, 0, 1049, 0, 0, 20], None).unwrap();
        Slots::new(x, y, 0)
    }

    fn feed(slots: &mut Slots, events: &[(u16, u16, i32)]) -> Option<Vec<Contact>> {
        events
            .iter()
            .filter_map(|&(kind, code, value)| slots.event(kind, code, value))
            .last()
    }

    #[test]
    fn the_slots_tell_the_fingers_in_mm() {
        let mut slots = slots();
        assert_eq!(slots.size(), (96.2, 52.45));
        let two = [
            (EV_ABS, ABS_MT_TRACKING_ID, 7),
            (EV_ABS, ABS_MT_POSITION_X, 800),
            (EV_ABS, ABS_MT_POSITION_Y, 1040),
            (EV_ABS, ABS_MT_SLOT, 1),
            (EV_ABS, ABS_MT_TRACKING_ID, 8),
            (EV_ABS, ABS_MT_POSITION_X, 1100),
            (EV_ABS, ABS_MT_POSITION_Y, 1020),
            (EV_KEY, BTN_TOOL_DOUBLETAP, 1),
            (EV_SYN, SYN_REPORT, 0),
        ];
        assert_eq!(
            feed(&mut slots, &two).unwrap(),
            [
                Contact {
                    id: 7,
                    x: 40.0,
                    y: 52.0
                },
                Contact {
                    id: 8,
                    x: 55.0,
                    y: 51.0
                }
            ]
        );
        assert_eq!(
            feed(
                &mut slots,
                &[(EV_KEY, BTN_LEFT, 1), (EV_SYN, SYN_REPORT, 0)]
            )
            .unwrap(),
            [],
            "a press"
        );
        assert_eq!(
            feed(
                &mut slots,
                &[(EV_KEY, BTN_LEFT, 0), (EV_SYN, SYN_REPORT, 0)]
            )
            .unwrap()
            .len(),
            2
        );
        let third = [
            (EV_KEY, BTN_TOOL_DOUBLETAP, 0),
            (EV_KEY, BTN_TOOL_TRIPLETAP, 1),
            (EV_SYN, SYN_REPORT, 0),
        ];
        assert_eq!(
            feed(&mut slots, &third).unwrap(),
            [],
            "more fingers than slots tell"
        );
        let lift = [
            (EV_KEY, BTN_TOOL_TRIPLETAP, 0),
            (EV_KEY, BTN_TOOL_FINGER, 1),
            (EV_ABS, ABS_MT_TRACKING_ID, -1),
            (EV_SYN, SYN_REPORT, 0),
        ];
        assert_eq!(
            feed(&mut slots, &lift).unwrap(),
            [Contact {
                id: 7,
                x: 40.0,
                y: 52.0
            }]
        );
        assert_eq!(
            feed(
                &mut slots,
                &[(EV_SYN, SYN_DROPPED, 0), (EV_SYN, SYN_REPORT, 0)]
            )
            .unwrap(),
            [],
            "events lost: nobody known to be down"
        );
    }

    #[test]
    fn a_touchpad_without_resolution_is_as_long_as_libinput_says() {
        assert_eq!(
            span([0, 0, 2000, 0, 0, 0], Some(100.0)),
            Some(Span {
                min: 0,
                per_mm: 20.0,
                mm: 100.0
            })
        );
        assert_eq!(span([0, 0, 2000, 0, 0, 0], None), None);
        assert_eq!(span([0, 5, 5, 0, 0, 10], None), None);
    }
}
