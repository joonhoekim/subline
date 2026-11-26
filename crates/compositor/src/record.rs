use std::{
    fs::{File, OpenOptions},
    io::{BufWriter, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::fs::OpenOptionsExt,
    },
    path::Path,
    time::{Duration, Instant},
};

use smithay::reexports::input::{
    DeviceCapability, Libinput, LibinputInterface,
    event::{
        Event,
        touch::{TouchEvent as LiTouch, TouchEventPosition, TouchEventSlot, TouchEventTrait},
    },
};
use subline_gesture::{Timed, TouchEvent, TraceHeader};

const USAGE: &str =
    "usage: subline record <out.jsonl> [--seconds S] [--gestures N] [--device /dev/input/eventN]
  stops after S seconds or after N gestures (all fingers lifted), whichever comes first";

struct Interface;

impl LibinputInterface for Interface {
    fn open_restricted(&mut self, path: &Path, flags: i32) -> Result<OwnedFd, i32> {
        OpenOptions::new()
            .custom_flags(flags)
            .read(true)
            .write(flags & libc::O_ACCMODE != libc::O_RDONLY)
            .open(path)
            .map(Into::into)
            .map_err(|e| e.raw_os_error().unwrap_or(libc::EIO))
    }

    fn close_restricted(&mut self, fd: OwnedFd) {
        drop(File::from(fd));
    }
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let (out, rest) = args
        .split_first()
        .filter(|(out, _)| !out.starts_with('-'))
        .ok_or(USAGE)?;
    let (mut seconds, mut gestures, mut device_path) = (None::<f64>, None::<usize>, None::<&str>);
    for pair in rest.chunks(2) {
        match pair {
            [k, v] if k == "--seconds" => seconds = Some(v.parse().map_err(|_| USAGE)?),
            [k, v] if k == "--gestures" => gestures = Some(v.parse().map_err(|_| USAGE)?),
            [k, v] if k == "--device" => device_path = Some(v),
            _ => return Err(USAGE.into()),
        }
    }
    let mut li = Libinput::new_from_path(Interface);
    let device = match device_path {
        Some(path) => li
            .path_add_device(path)
            .ok_or_else(|| format!("cannot open {path}"))?,
        None => find_touchscreen(&mut li).ok_or("no touchscreen under /dev/input")?,
    };
    let header = TraceHeader {
        subline_trace: TraceHeader::VERSION,
        device: device.name().into(),
        size_mm: device.size(),
        note: None,
    };
    eprintln!(
        "recording {} (size {:?} mm) to {out}",
        header.device, header.size_mm
    );

    let mut file = BufWriter::new(File::create(out)?);
    writeln!(file, "{}", serde_json::to_string(&header)?)?;

    let deadline = seconds.map(|s| Instant::now() + Duration::from_secs_f64(s));
    let (mut count, mut down, mut done) = (0usize, 0usize, 0usize);
    while gestures.is_none_or(|n| done < n) {
        let timeout_ms = match deadline {
            Some(d) => match d.checked_duration_since(Instant::now()) {
                Some(left) => left.as_millis().min(i32::MAX as u128) as i32,
                None => break,
            },
            None => -1,
        };
        let mut pfd = libc::pollfd {
            fd: li.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Safety: one valid pollfd for the duration of the call.
        if unsafe { libc::poll(&mut pfd, 1, timeout_ms) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        li.dispatch()?;
        for event in &mut li {
            let Event::Touch(touch) = event else { continue };
            let t_us = touch.time_usec();
            let event = match touch {
                LiTouch::Down(e) => TouchEvent::Down {
                    slot: e.slot().unwrap_or(0),
                    x: e.x_transformed(1),
                    y: e.y_transformed(1),
                },
                LiTouch::Motion(e) => TouchEvent::Motion {
                    slot: e.slot().unwrap_or(0),
                    x: e.x_transformed(1),
                    y: e.y_transformed(1),
                },
                LiTouch::Up(e) => TouchEvent::Up {
                    slot: e.slot().unwrap_or(0),
                },
                LiTouch::Frame(_) => TouchEvent::Frame,
                LiTouch::Cancel(_) => TouchEvent::Cancel,
                _ => continue,
            };
            writeln!(file, "{}", serde_json::to_string(&Timed { t_us, event })?)?;
            count += 1;
            match event {
                TouchEvent::Down { .. } => down += 1,
                TouchEvent::Up { .. } => down = down.saturating_sub(1),
                TouchEvent::Cancel => down = 0,
                TouchEvent::Frame => {
                    file.flush()?;
                    if down == 0 {
                        done += 1;
                        eprintln!("gesture {done}");
                    }
                }
                TouchEvent::Motion { .. } => {}
            }
        }
    }
    file.flush()?;
    eprintln!("{count} events, {done} gestures");
    Ok(())
}

fn find_touchscreen(li: &mut Libinput) -> Option<smithay::reexports::input::Device> {
    let mut paths: Vec<_> = std::fs::read_dir("/dev/input")
        .ok()?
        .filter_map(|e| e.ok()?.path().to_str().map(str::to_owned))
        .filter(|p| p.starts_with("/dev/input/event"))
        .collect();
    paths.sort();
    for path in paths {
        let Some(device) = li.path_add_device(&path) else {
            continue;
        };
        if device.has_capability(DeviceCapability::Touch) {
            return Some(device);
        }
        li.path_remove_device(device);
    }
    None
}
