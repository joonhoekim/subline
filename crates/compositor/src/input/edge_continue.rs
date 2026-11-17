//! A two-finger scroll resting at the touchpad's edge goes on (`subline-gesture`'s
//! `EdgeContinue`): libinput tells the scroll but not where the fingers are, so each touchpad's
//! event node is read beside it, never grabbed, and the scroll that goes on leaves as the
//! finger scroll before it did.

use std::{
    fs::{File, OpenOptions},
    io::Read,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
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
use subline_gesture::{Contact, ContinueConfig, Curve, EdgeContinue};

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

/// Apps throw the content on by how fast the scroll went just before its stop. A stop this long
/// after the last scroll that went on by itself, behind one scroll too small to see, reads as
/// fingers that rested before they lifted: GTK counts the last 150 ms.
const SETTLE_US: u64 = 160_000;
const SETTLE_SCROLL: f64 = 1.0 / 64.0;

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

impl Slots {
    fn new(x: Span, y: Span, slot: usize) -> Self {
        Self { ids: [-1; SLOTS], at: [(0, 0); SLOTS], slot: slot.min(SLOTS - 1), buttons: 0, tool: 0, x, y }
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
                self.buttons = if value != 0 { self.buttons | bit } else { self.buttons & !bit };
            }
            (EV_KEY, BTN_TOOL_FINGER..=BTN_TOOL_QUINTTAP | BTN_TOOL_DOUBLETAP..=BTN_TOOL_QUADTAP) => {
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
                return Some(self.ids.iter().zip(&self.at).filter(|(id, _)| **id >= 0).map(|(&id, &(x, y))| Contact { id, x: mm(x, self.x), y: mm(y, self.y) }).collect());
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
    let per_mm = if per_mm > 0 { f64::from(per_mm) } else { range / mm.filter(|mm| *mm > 0.0)? };
    (range > 0.0).then_some(Span { min, per_mm, mm: range / per_mm })
}

/// Opens a touchpad's event node to read beside libinput.
fn open(device: &Device) -> Result<(File, Slots), String> {
    // Safety: libinput's udev context is the one the device came from.
    let node = unsafe { device.udev_device() }.and_then(|d| d.devnode().map(|p| p.to_owned())).ok_or("no event node")?;
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(&node).map_err(|e| format!("{}: {e}", node.display()))?;
    let size = device.size();
    let axis = |code, mm: Option<f64>| absinfo(&file, code).ok().and_then(|info| span(info, mm)).ok_or("no multitouch positions");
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

/// A finger scroll's stop kept back until the scroll that went on has settled.
#[derive(Debug, Clone, Copy)]
struct Held {
    at: u64,
    axes: [bool; 2],
}

#[derive(Default)]
pub struct EdgeContinues {
    pads: Vec<Pad>,
    ids: u32,
    timer: Option<(RegistrationToken, u64)>,
    /// When the scroll last went on by itself, and which way.
    went: Option<(u64, (f64, f64))>,
    held: Option<Held>,
}

impl EdgeContinues {
    /// Whether a touchpad's fingers are read; none while nothing asks for them.
    pub fn reads(&self, device: &Device) -> Option<bool> {
        self.pads.iter().find(|p| p.device.as_ref() == Some(device)).map(|p| p.source.is_some())
    }
}

fn config(s: &subline_config::Settings) -> Option<ContinueConfig> {
    s.flag("touchpad.edge_continue").then(|| ContinueConfig {
        edge_mm: s.number("touchpad.edge_continue_mm"),
        speed: s.number("touchpad.edge_continue_speed"),
        curve: Curve::named(s.choice("touchpad.edge_continue_curve")),
        still_mm: s.number("touchpad.edge_continue_still_mm"),
        delay_us: (s.number("touchpad.edge_continue_delay_ms") * 1000.0) as u64,
        rate: s.number("touchpad.edge_continue_rate"),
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
            for pad in std::mem::take(&mut self.edge_continue.pads) {
                if let Some(source) = pad.source {
                    self.loop_handle.remove(source);
                }
            }
            self.edge_continue.went = None;
            self.edge_continue_let_go(false);
            self.edge_continue_wake();
            return;
        };
        let devices = self.input_devices.clone();
        let (kept, gone): (Vec<Pad>, Vec<Pad>) = std::mem::take(&mut self.edge_continue.pads).into_iter().partition(|p| p.device.as_ref().is_none_or(|d| devices.contains(d)));
        self.edge_continue.pads = kept;
        for source in gone.into_iter().filter_map(|p| p.source) {
            self.loop_handle.remove(source);
        }
        for pad in &mut self.edge_continue.pads {
            pad.track.config = config;
        }
        for device in devices {
            if device.config_tap_finger_count() == 0 || self.edge_continue.reads(&device).is_some() {
                continue;
            }
            self.edge_continue.ids += 1;
            let id = self.edge_continue.ids;
            let opened = open(&device).and_then(|(file, slots)| {
                let source = Generic::new(file, Interest::READ, Mode::Level);
                let token = self.loop_handle.insert_source(source, move |_, file, state| Ok(state.edge_continue_read(id, file))).map_err(|e| e.to_string())?;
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
            self.edge_continue.pads.push(Pad { id, device: Some(device), source, slots, track: EdgeContinue::new(config) });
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
                    if let Some(pad) = self.edge_continue.pads.iter_mut().find(|p| p.id == id) {
                        pad.source = None;
                    }
                    return PostAction::Remove;
                }
            };
            let now = self.input_now();
            let Some(pad) = self.edge_continue.pads.iter_mut().find(|p| p.id == id) else { return PostAction::Remove };
            let Some(slots) = &mut pad.slots else { return PostAction::Remove };
            for event in buf[..n].chunks_exact(EVENT) {
                let kind = u16::from_ne_bytes([event[16], event[17]]);
                let code = u16::from_ne_bytes([event[18], event[19]]);
                let value = i32::from_ne_bytes([event[20], event[21], event[22], event[23]]);
                if let Some(contacts) = slots.event(kind, code, value) {
                    pad.track.contacts(now, slots.size(), &contacts);
                }
            }
        }
        self.edge_continue_wake();
        PostAction::Continue
    }

    /// Fingers on a touchpad of `size` mm, told over IPC instead of read from one.
    pub fn edge_continue_contacts(&mut self, size: (f64, f64), at: &[[f64; 2]]) -> Result<(), String> {
        let config = config(&self.settings).ok_or("touchpad.edge_continue is off")?;
        let now = self.input_now();
        let pads = &mut self.edge_continue.pads;
        let pad = match pads.iter().position(|p| p.device.is_none()) {
            Some(i) => &mut pads[i],
            None => {
                pads.push(Pad { id: 0, device: None, source: None, slots: None, track: EdgeContinue::new(config) });
                pads.last_mut().unwrap()
            }
        };
        let contacts: Vec<Contact> = at.iter().enumerate().map(|(i, &[x, y])| Contact { id: i as i32, x, y }).collect();
        pad.track.contacts(now, size, &contacts);
        self.edge_continue_wake();
        Ok(())
    }

    /// A press, a pinch or a swipe has the touchpad, or the session went away: no scroll is
    /// left to go on.
    pub fn edge_continue_end(&mut self) {
        for pad in &mut self.edge_continue.pads {
            pad.track.ended();
        }
        self.edge_continue_wake();
    }

    /// A finger scroll's frame on its way to the app: `delta` as it scrolls, `stopped` for the
    /// axes it ends. The stop of a scroll that just went on by itself waits until that has
    /// settled.
    pub fn finger_axis(&mut self, frame: AxisFrame, delta: Point<f64, Logical>, stopped: [bool; 2]) {
        if delta.x != 0.0 || delta.y != 0.0 {
            self.edge_continue_let_go(false);
            for pad in &mut self.edge_continue.pads {
                pad.track.scrolled(delta.x, delta.y);
            }
        } else if stopped != [false; 2] {
            for pad in &mut self.edge_continue.pads {
                pad.track.ended();
            }
            let settles = self.edge_continue.went.map(|(at, _)| at + SETTLE_US).filter(|at| *at > self.input_now());
            if let Some(at) = settles {
                let held = self.edge_continue.held.get_or_insert(Held { at, axes: [false; 2] });
                held.axes = [held.axes[0] || stopped[0], held.axes[1] || stopped[1]];
                self.edge_continue_wake();
                return;
            }
        }
        self.edge_continue_wake();
        self.pointer_axis(frame, delta);
    }

    /// Sends the stop kept back, behind the scroll too small to see when it `settled`.
    fn edge_continue_let_go(&mut self, settled: bool) {
        let Some(held) = self.edge_continue.held.take() else { return };
        let time = InputTime::from_micros(self.input_now());
        if settled && let Some((_, way)) = self.edge_continue.went.take() {
            let by = Point::from((way.0.signum() * SETTLE_SCROLL * f64::from(way.0 != 0.0), way.1.signum() * SETTLE_SCROLL * f64::from(way.1 != 0.0)));
            self.edge_continue_send(time, by);
        }
        let mut frame = AxisFrame::new(time).source(AxisSource::Finger);
        for (axis, stopped) in [Axis::Horizontal, Axis::Vertical].into_iter().zip(held.axes) {
            if stopped {
                frame = frame.stop(axis);
            }
        }
        self.pointer_axis(frame, Point::from((0.0, 0.0)));
        // Clients hear at the next frame, as they hear input.
        self.redraw_where_input_is();
    }

    fn edge_continue_send(&mut self, time: InputTime, by: Point<f64, Logical>) {
        let mut frame = AxisFrame::new(time).source(AxisSource::Finger);
        for (axis, amount) in [(Axis::Horizontal, by.x), (Axis::Vertical, by.y)] {
            if amount != 0.0 {
                frame = frame.value(axis, amount);
            }
        }
        self.pointer_axis(frame, by);
    }

    fn edge_continue_tick(&mut self) {
        let now = self.input_now();
        let mut by = (0.0, 0.0);
        for pad in &mut self.edge_continue.pads {
            if let Some((dx, dy)) = pad.track.tick(now) {
                by = (by.0 + dx, by.1 + dy);
            }
        }
        if by != (0.0, 0.0) {
            let factor = super::scroll_factor(&self.settings, AxisSource::Finger);
            self.edge_continue.went = Some((now, by));
            self.power_input();
            self.edge_continue_send(InputTime::from_micros(now), Point::from((by.0 * factor, by.1 * factor)));
            self.redraw_where_input_is();
        }
        if self.edge_continue.held.is_some_and(|h| now >= h.at) {
            self.edge_continue_let_go(true);
        }
        self.edge_continue_wake();
    }

    /// One timer for whatever is due first: a touchpad's next step or the stop kept back.
    fn edge_continue_wake(&mut self) {
        let due = self.edge_continue.pads.iter().filter_map(|p| p.track.deadline()).chain(self.edge_continue.held.map(|h| h.at)).min();
        if self.edge_continue.timer.map(|t| t.1) == due {
            return;
        }
        if let Some((token, _)) = self.edge_continue.timer.take() {
            self.loop_handle.remove(token);
        }
        let Some(due) = due else { return };
        let wait = Duration::from_micros(due.saturating_sub(self.input_now()));
        let timer = self.loop_handle.insert_source(Timer::from_duration(wait), |_, _, state| {
            state.edge_continue.timer = None;
            state.edge_continue_tick();
            TimeoutAction::Drop
        });
        self.edge_continue.timer = timer.ok().map(|token| (token, due));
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
        events.iter().filter_map(|&(kind, code, value)| slots.event(kind, code, value)).last()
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
        assert_eq!(feed(&mut slots, &two).unwrap(), [Contact { id: 7, x: 40.0, y: 52.0 }, Contact { id: 8, x: 55.0, y: 51.0 }]);
        assert_eq!(feed(&mut slots, &[(EV_KEY, BTN_LEFT, 1), (EV_SYN, SYN_REPORT, 0)]).unwrap(), [], "a press");
        assert_eq!(feed(&mut slots, &[(EV_KEY, BTN_LEFT, 0), (EV_SYN, SYN_REPORT, 0)]).unwrap().len(), 2);
        let third = [(EV_KEY, BTN_TOOL_DOUBLETAP, 0), (EV_KEY, BTN_TOOL_TRIPLETAP, 1), (EV_SYN, SYN_REPORT, 0)];
        assert_eq!(feed(&mut slots, &third).unwrap(), [], "more fingers than slots tell");
        let lift = [(EV_KEY, BTN_TOOL_TRIPLETAP, 0), (EV_KEY, BTN_TOOL_FINGER, 1), (EV_ABS, ABS_MT_TRACKING_ID, -1), (EV_SYN, SYN_REPORT, 0)];
        assert_eq!(feed(&mut slots, &lift).unwrap(), [Contact { id: 7, x: 40.0, y: 52.0 }]);
        assert_eq!(feed(&mut slots, &[(EV_SYN, SYN_DROPPED, 0), (EV_SYN, SYN_REPORT, 0)]).unwrap(), [], "events lost: nobody known to be down");
    }

    #[test]
    fn a_touchpad_without_resolution_is_as_long_as_libinput_says() {
        assert_eq!(span([0, 0, 2000, 0, 0, 0], Some(100.0)), Some(Span { min: 0, per_mm: 20.0, mm: 100.0 }));
        assert_eq!(span([0, 0, 2000, 0, 0, 0], None), None);
        assert_eq!(span([0, 5, 5, 0, 0, 10], None), None);
    }
}
