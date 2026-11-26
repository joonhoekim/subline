//! Virtual input devices through /dev/uinput, which reach the compositor the way the panel and a
//! keyboard do: kernel, udev, libinput.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const EV_SW: u16 = 0x05;
const SW_TABLET_MODE: u16 = 0x01;
const SYN_REPORT: u16 = 0;
const BTN_TOUCH: u16 = 0x14a;
const BTN_TOOL_PEN: u16 = 0x140;
const BTN_TOOL_RUBBER: u16 = 0x141;
const BTN_STYLUS: u16 = 0x14b;
const ABS_PRESSURE: u16 = 0x18;
const ABS_TILT_X: u16 = 0x1a;
const ABS_TILT_Y: u16 = 0x1b;
const PRESSURE_MAX: i32 = 4095;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const INPUT_PROP_DIRECT: u16 = 0x01;
const BUS_VIRTUAL: u16 = 0x06;
/// Every key up to KEY_MICMUTE.
const KEY_MAX_TYPED: u16 = 248;
pub const SLOTS: i32 = 10;

const fn ioc(dir: u64, ty: u8, nr: u8, size: usize) -> libc::c_ulong {
    ((dir << 30) | ((size as u64) << 16) | ((ty as u64) << 8) | nr as u64) as libc::c_ulong
}
const WRITE: u64 = 1;
const READ: u64 = 2;
const UI_DEV_CREATE: libc::c_ulong = ioc(0, b'U', 1, 0);
const UI_DEV_DESTROY: libc::c_ulong = ioc(0, b'U', 2, 0);
const UI_DEV_SETUP: libc::c_ulong = ioc(WRITE, b'U', 3, SETUP_SIZE);
const UI_ABS_SETUP: libc::c_ulong = ioc(WRITE, b'U', 4, 28);
const UI_SET_EVBIT: libc::c_ulong = ioc(WRITE, b'U', 100, 4);
const UI_SET_KEYBIT: libc::c_ulong = ioc(WRITE, b'U', 101, 4);
const UI_SET_ABSBIT: libc::c_ulong = ioc(WRITE, b'U', 103, 4);
const EVIOCGRAB: libc::c_ulong = ioc(WRITE, b'E', 0x90, 4);
const UI_SET_SWBIT: libc::c_ulong = ioc(WRITE, b'U', 109, 4);
const UI_SET_PROPBIT: libc::c_ulong = ioc(WRITE, b'U', 110, 4);
const fn ui_get_sysname(len: usize) -> libc::c_ulong {
    ioc(READ, b'U', 44, len)
}
const fn eviocgabs(abs: u16) -> libc::c_ulong {
    ioc(READ, b'E', 0x40 + abs as u8, 24)
}
const fn eviocgname(len: usize) -> libc::c_ulong {
    ioc(READ, b'E', 0x06, len)
}
const fn eviocgprop(len: usize) -> libc::c_ulong {
    ioc(READ, b'E', 0x09, len)
}
/// `struct uinput_setup`: input_id (4 × u16), name[80], ff_effects_max.
const SETUP_SIZE: usize = 92;

/// `struct input_absinfo`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AbsInfo {
    pub min: i32,
    pub max: i32,
    pub resolution: i32,
}

/// The touchscreen's axes: the panel's own when it is there, else the built-in display's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axes {
    pub x: AbsInfo,
    pub y: AbsInfo,
}

impl Axes {
    pub fn pixels(w: i32, h: i32) -> Self {
        Self {
            x: AbsInfo {
                min: 0,
                max: w - 1,
                resolution: 0,
            },
            y: AbsInfo {
                min: 0,
                max: h - 1,
                resolution: 0,
            },
        }
    }

    /// From native 0..1 to the device's units.
    pub fn at(&self, x: f64, y: f64) -> (i32, i32) {
        let along = |a: &AbsInfo, f: f64| {
            a.min + (f.clamp(0.0, 1.0) * (a.max - a.min) as f64).round() as i32
        };
        (along(&self.x, x), along(&self.y, y))
    }
}

fn ioctl_int(file: &File, request: libc::c_ulong, value: u16) -> io::Result<()> {
    // Safety: the uinput "set bit" ioctls take an int by value.
    if unsafe { libc::ioctl(file.as_raw_fd(), request, value as libc::c_int) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn ioctl_ptr(file: &File, request: libc::c_ulong, data: *mut u8) -> io::Result<()> {
    // Safety: callers pass a buffer of the size encoded in `request`.
    if unsafe { libc::ioctl(file.as_raw_fd(), request, data) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The first direct-touch multitouch device under /dev/input that is not ours: the panel.
pub fn panel_touchscreen() -> Option<(PathBuf, String, Axes)> {
    let mut paths: Vec<PathBuf> = fs::read_dir("/dev/input")
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("event"))
        })
        .collect();
    paths.sort();
    paths.into_iter().find_map(|path| {
        let file = File::open(&path).ok()?;
        let mut name = [0u8; 256];
        ioctl_ptr(&file, eviocgname(name.len()), name.as_mut_ptr()).ok()?;
        let name = String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(0)])
            .into_owned();
        if name.starts_with(NAME_PREFIX) {
            return None;
        }
        let mut props = [0u8; 8];
        ioctl_ptr(&file, eviocgprop(props.len()), props.as_mut_ptr()).ok()?;
        if props[0] & (1 << INPUT_PROP_DIRECT) == 0 {
            return None;
        }
        let abs = |code: u16| {
            let mut info = [0i32; 6];
            ioctl_ptr(&file, eviocgabs(code), info.as_mut_ptr().cast()).ok()?;
            (info[2] > info[1]).then_some(AbsInfo {
                min: info[1],
                max: info[2],
                resolution: info[5],
            })
        };
        Some((
            path.clone(),
            name,
            Axes {
                x: abs(ABS_MT_POSITION_X)?,
                y: abs(ABS_MT_POSITION_Y)?,
            },
        ))
    })
}

pub const NAME_PREFIX: &str = "subline-check";

pub struct Device {
    file: File,
    /// /dev/input/eventN, once udev has made it.
    pub node: Option<PathBuf>,
    pub name: String,
}

impl Device {
    fn open() -> io::Result<File> {
        OpenOptions::new().write(true).open("/dev/uinput")
    }

    fn create(file: File, name: &str) -> io::Result<Self> {
        let mut setup = [0u8; SETUP_SIZE];
        setup[0..2].copy_from_slice(&BUS_VIRTUAL.to_ne_bytes());
        setup[2..4].copy_from_slice(&0x5355u16.to_ne_bytes());
        setup[4..6].copy_from_slice(&0x0001u16.to_ne_bytes());
        setup[6..8].copy_from_slice(&1u16.to_ne_bytes());
        let bytes = name.as_bytes();
        setup[8..8 + bytes.len().min(79)].copy_from_slice(&bytes[..bytes.len().min(79)]);
        ioctl_ptr(&file, UI_DEV_SETUP, setup.as_mut_ptr())?;
        ioctl_ptr(&file, UI_DEV_CREATE, std::ptr::null_mut())?;
        let mut sysname = [0u8; 64];
        let node = ioctl_ptr(&file, ui_get_sysname(sysname.len()), sysname.as_mut_ptr())
            .ok()
            .and_then(|()| {
                let sysname = String::from_utf8_lossy(
                    &sysname[..sysname.iter().position(|&b| b == 0).unwrap_or(0)],
                )
                .into_owned();
                event_node(&Path::new("/sys/devices/virtual/input").join(sysname))
            });
        Ok(Self {
            file,
            node,
            name: name.to_owned(),
        })
    }

    /// Whether another program holds the device to itself (EVIOCGRAB), as key remappers (keyd,
    /// kanata) do with every keyboard: what is pressed then goes where they send it, the owner's
    /// session, not to the compositor it was meant for. Unknown (no node, not readable) is false.
    pub fn grabbed_elsewhere(&self) -> bool {
        let Some(file) = self.node.as_ref().and_then(|n| File::open(n).ok()) else {
            return false;
        };
        match ioctl_int(&file, EVIOCGRAB, 1) {
            Ok(()) => {
                let _ = ioctl_int(&file, EVIOCGRAB, 0);
                false
            }
            Err(e) => e.raw_os_error() == Some(libc::EBUSY),
        }
    }

    /// A multitouch screen (protocol B) with the given axes, direct: libinput takes it for a
    /// touchscreen and subline puts it on the built-in display, as it is not on USB.
    pub fn touchscreen(name: &str, axes: Axes) -> io::Result<Self> {
        let file = Self::open()?;
        ioctl_int(&file, UI_SET_EVBIT, EV_SYN)?;
        ioctl_int(&file, UI_SET_EVBIT, EV_KEY)?;
        ioctl_int(&file, UI_SET_KEYBIT, BTN_TOUCH)?;
        ioctl_int(&file, UI_SET_EVBIT, EV_ABS)?;
        ioctl_int(&file, UI_SET_PROPBIT, INPUT_PROP_DIRECT)?;
        let tracking = AbsInfo {
            min: 0,
            max: 65535,
            resolution: 0,
        };
        let slots = AbsInfo {
            min: 0,
            max: SLOTS - 1,
            resolution: 0,
        };
        for (code, info) in [
            (ABS_X, axes.x),
            (ABS_Y, axes.y),
            (ABS_MT_POSITION_X, axes.x),
            (ABS_MT_POSITION_Y, axes.y),
            (ABS_MT_SLOT, slots),
            (ABS_MT_TRACKING_ID, tracking),
        ] {
            ioctl_int(&file, UI_SET_ABSBIT, code)?;
            let mut setup = [0u8; 28];
            setup[0..2].copy_from_slice(&code.to_ne_bytes());
            for (i, v) in [0, info.min, info.max, 0, 0, info.resolution]
                .into_iter()
                .enumerate()
            {
                setup[4 + i * 4..8 + i * 4].copy_from_slice(&v.to_ne_bytes());
            }
            ioctl_ptr(&file, UI_ABS_SETUP, setup.as_mut_ptr())?;
        }
        Self::create(file, name)
    }

    /// A pen on the screen itself (direct) with pressure and tilt: libinput takes it for a tablet
    /// and subline puts it on the built-in display. libinput wants the axes' resolution.
    pub fn pen(name: &str, axes: Axes) -> io::Result<Self> {
        let file = Self::open()?;
        ioctl_int(&file, UI_SET_EVBIT, EV_SYN)?;
        ioctl_int(&file, UI_SET_EVBIT, EV_KEY)?;
        for key in [BTN_TOOL_PEN, BTN_TOOL_RUBBER, BTN_TOUCH, BTN_STYLUS] {
            ioctl_int(&file, UI_SET_KEYBIT, key)?;
        }
        ioctl_int(&file, UI_SET_EVBIT, EV_ABS)?;
        ioctl_int(&file, UI_SET_PROPBIT, INPUT_PROP_DIRECT)?;
        let with_resolution = |a: AbsInfo| AbsInfo {
            resolution: a.resolution.max(10),
            ..a
        };
        let tilt = AbsInfo {
            min: -9000,
            max: 9000,
            resolution: 5730,
        };
        let pressure = AbsInfo {
            min: 0,
            max: PRESSURE_MAX,
            resolution: 0,
        };
        for (code, info) in [
            (ABS_X, with_resolution(axes.x)),
            (ABS_Y, with_resolution(axes.y)),
            (ABS_PRESSURE, pressure),
            (ABS_TILT_X, tilt),
            (ABS_TILT_Y, tilt),
        ] {
            ioctl_int(&file, UI_SET_ABSBIT, code)?;
            let mut setup = [0u8; 28];
            setup[0..2].copy_from_slice(&code.to_ne_bytes());
            for (i, v) in [0, info.min, info.max, 0, 0, info.resolution]
                .into_iter()
                .enumerate()
            {
                setup[4 + i * 4..8 + i * 4].copy_from_slice(&v.to_ne_bytes());
            }
            ioctl_ptr(&file, UI_ABS_SETUP, setup.as_mut_ptr())?;
        }
        Self::create(file, name)
    }

    /// A keyboard with every key: libinput and subline take it for a physical keyboard.
    pub fn keyboard(name: &str) -> io::Result<Self> {
        let file = Self::open()?;
        ioctl_int(&file, UI_SET_EVBIT, EV_SYN)?;
        ioctl_int(&file, UI_SET_EVBIT, EV_KEY)?;
        for code in 1..=KEY_MAX_TYPED {
            ioctl_int(&file, UI_SET_KEYBIT, code)?;
        }
        Self::create(file, name)
    }

    /// A convertible's tablet-mode switch, turned `on` before anything can have opened it:
    /// libinput tells a switch that is on when it takes the device, and each turn after.
    pub fn tablet_switch(name: &str, on: bool) -> io::Result<Self> {
        let file = Self::open()?;
        ioctl_int(&file, UI_SET_EVBIT, EV_SYN)?;
        ioctl_int(&file, UI_SET_EVBIT, EV_SW)?;
        ioctl_int(&file, UI_SET_SWBIT, SW_TABLET_MODE)?;
        let mut device = Self::create(file, name)?;
        device.tablet_mode(on)?;
        Ok(device)
    }

    pub fn tablet_mode(&mut self, on: bool) -> io::Result<()> {
        self.emit(EV_SW, SW_TABLET_MODE, on as i32)?;
        self.syn()
    }

    pub fn emit(&mut self, ty: u16, code: u16, value: i32) -> io::Result<()> {
        // struct input_event: the kernel stamps the time.
        let mut event = [0u8; 24];
        event[16..18].copy_from_slice(&ty.to_ne_bytes());
        event[18..20].copy_from_slice(&code.to_ne_bytes());
        event[20..24].copy_from_slice(&value.to_ne_bytes());
        self.file.write_all(&event)
    }

    pub fn syn(&mut self) -> io::Result<()> {
        self.emit(EV_SYN, SYN_REPORT, 0)
    }

    pub fn key(&mut self, code: u16, pressed: bool) -> io::Result<()> {
        self.emit(EV_KEY, code, pressed as i32)?;
        self.syn()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = ioctl_ptr(&self.file, UI_DEV_DESTROY, std::ptr::null_mut());
    }
}

fn event_node(sys: &Path) -> Option<PathBuf> {
    for _ in 0..200 {
        if let Some(name) = fs::read_dir(sys)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .find(|n| n.starts_with("event"))
        {
            return Some(Path::new("/dev/input").join(name));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    None
}

/// Multitouch protocol B from finger events: slots kept, tracking ids handed out.
pub struct Touch {
    pub device: Device,
    pub axes: Axes,
    slot: i32,
    next_id: i32,
    down: [bool; SLOTS as usize],
}

impl Touch {
    pub fn new(device: Device, axes: Axes) -> Self {
        Self {
            device,
            axes,
            slot: -1,
            next_id: 1,
            down: [false; SLOTS as usize],
        }
    }

    fn select(&mut self, slot: u32) -> io::Result<i32> {
        let slot = (slot as i32).min(SLOTS - 1);
        if slot != self.slot {
            self.device.emit(EV_ABS, ABS_MT_SLOT, slot)?;
            self.slot = slot;
        }
        Ok(slot)
    }

    /// Native coordinates, 0..1 of the panel as it is mounted.
    pub fn down(&mut self, slot: u32, x: f64, y: f64) -> io::Result<()> {
        let s = self.select(slot)?;
        let first = !self.down.iter().any(|d| *d);
        self.device.emit(EV_ABS, ABS_MT_TRACKING_ID, self.next_id)?;
        self.next_id = self.next_id % 65535 + 1;
        self.down[s as usize] = true;
        self.position(x, y, s == self.lowest())?;
        if first {
            self.device.emit(EV_KEY, BTN_TOUCH, 1)?;
        }
        Ok(())
    }

    pub fn motion(&mut self, slot: u32, x: f64, y: f64) -> io::Result<()> {
        let s = self.select(slot)?;
        if !self.down[s as usize] {
            return Ok(());
        }
        self.position(x, y, s == self.lowest())
    }

    pub fn up(&mut self, slot: u32) -> io::Result<()> {
        let s = self.select(slot)?;
        if !self.down[s as usize] {
            return Ok(());
        }
        self.device.emit(EV_ABS, ABS_MT_TRACKING_ID, -1)?;
        self.down[s as usize] = false;
        if !self.down.iter().any(|d| *d) {
            self.device.emit(EV_KEY, BTN_TOUCH, 0)?;
        }
        Ok(())
    }

    /// Every finger lifted.
    pub fn cancel(&mut self) -> io::Result<()> {
        for s in 0..SLOTS {
            if self.down[s as usize] {
                self.up(s as u32)?;
            }
        }
        self.device.syn()
    }

    fn lowest(&self) -> i32 {
        self.down.iter().position(|d| *d).map_or(-1, |s| s as i32)
    }

    fn position(&mut self, x: f64, y: f64, single: bool) -> io::Result<()> {
        let (x, y) = self.axes.at(x, y);
        self.device.emit(EV_ABS, ABS_MT_POSITION_X, x)?;
        self.device.emit(EV_ABS, ABS_MT_POSITION_Y, y)?;
        if single {
            self.device.emit(EV_ABS, ABS_X, x)?;
            self.device.emit(EV_ABS, ABS_Y, y)?;
        }
        Ok(())
    }
}

/// A pen's reports from what it does: in range with either end, touching, moving.
pub struct Pen {
    pub device: Device,
    pub axes: Axes,
}

impl Pen {
    fn at(&mut self, x: f64, y: f64) -> io::Result<()> {
        let (x, y) = self.axes.at(x, y);
        self.device.emit(EV_ABS, ABS_X, x)?;
        self.device.emit(EV_ABS, ABS_Y, y)
    }

    /// Native coordinates, 0..1 of the panel as it is mounted.
    pub fn range(&mut self, x: f64, y: f64, eraser: bool, within: bool) -> io::Result<()> {
        self.at(x, y)?;
        self.device.emit(
            EV_KEY,
            if eraser {
                BTN_TOOL_RUBBER
            } else {
                BTN_TOOL_PEN
            },
            within as i32,
        )?;
        self.device.syn()
    }

    /// The tip pressed with `pressure` (0..1; none lifts it).
    pub fn tip(&mut self, x: f64, y: f64, pressure: f64) -> io::Result<()> {
        self.at(x, y)?;
        self.device.emit(
            EV_ABS,
            ABS_PRESSURE,
            (pressure.clamp(0.0, 1.0) * PRESSURE_MAX as f64) as i32,
        )?;
        self.device
            .emit(EV_KEY, BTN_TOUCH, (pressure > 0.0) as i32)?;
        self.device.syn()
    }

    pub fn motion(&mut self, x: f64, y: f64) -> io::Result<()> {
        self.at(x, y)?;
        self.device.syn()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_numbers_are_the_kernels() {
        assert_eq!(UI_DEV_CREATE, 0x5501);
        assert_eq!(UI_DEV_SETUP, 0x405c5503);
        assert_eq!(UI_ABS_SETUP, 0x401c5504);
        assert_eq!(UI_SET_EVBIT, 0x40045564);
        assert_eq!(UI_SET_PROPBIT, 0x4004556e);
        assert_eq!(eviocgabs(ABS_MT_POSITION_X), 0x80184575);
        assert_eq!(EVIOCGRAB, 0x40044590);
    }

    #[test]
    fn native_fractions_span_the_axes() {
        let axes = Axes {
            x: AbsInfo {
                min: 0,
                max: 19039,
                resolution: 0,
            },
            y: AbsInfo {
                min: 0,
                max: 30399,
                resolution: 0,
            },
        };
        assert_eq!(axes.at(0.0, 1.0), (0, 30399));
        assert_eq!(axes.at(0.5, 0.5), (9520, 15200));
        assert_eq!(axes.at(-1.0, 2.0), (0, 30399));
    }
}
