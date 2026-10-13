//! Auto-rotate from iio-sensor-proxy's `monitor-sensor`, turning output and touch together.

use std::{
    io::Read,
    os::{fd::AsFd, unix::process::CommandExt},
    process::{Command, Stdio},
};

use smithay::{
    reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic},
    utils::Transform,
};

use subline_gesture::TouchEvent;

use crate::state::Subline;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    Normal,
    Rot90,
    Rot180,
    Rot270,
}

impl Rotation {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "0" => Self::Normal,
            "90" => Self::Rot90,
            "180" => Self::Rot180,
            "270" => Self::Rot270,
            _ => return None,
        })
    }

    fn apply(self, x: f64, y: f64) -> (f64, f64) {
        match self {
            Self::Normal => (x, y),
            Self::Rot90 => (1.0 - y, x),
            Self::Rot180 => (1.0 - x, 1.0 - y),
            Self::Rot270 => (y, 1.0 - x),
        }
    }

    pub fn to_screen(self, event: TouchEvent) -> TouchEvent {
        match event {
            TouchEvent::Down { slot, x, y } => {
                let (x, y) = self.apply(x, y);
                TouchEvent::Down { slot, x, y }
            }
            TouchEvent::Motion { slot, x, y } => {
                let (x, y) = self.apply(x, y);
                TouchEvent::Motion { slot, x, y }
            }
            other => other,
        }
    }
}

impl Rotation {
    /// Clockwise, in degrees.
    pub fn degrees(self) -> f32 {
        match self {
            Self::Normal => 0.0,
            Self::Rot90 => 90.0,
            Self::Rot180 => 180.0,
            Self::Rot270 => 270.0,
        }
    }

    pub fn output_transform(self) -> Transform {
        match self {
            Self::Normal => Transform::Normal,
            Self::Rot90 => Transform::_90,
            Self::Rot180 => Transform::_180,
            Self::Rot270 => Transform::_270,
        }
    }

    /// iio-sensor-proxy's names for which edge is up. `left-up` is landscape with the bottom
    /// (USB) port on top, seen on the device 2026-10-08.
    fn from_sensor(name: &str) -> Option<Self> {
        Some(match name {
            "normal" => Self::Normal,
            "left-up" => Self::Rot90,
            "bottom-up" => Self::Rot180,
            "right-up" => Self::Rot270,
            _ => return None,
        })
    }
}

#[derive(Debug, Default)]
pub struct Turning {
    pub current: Rotation,
    pub lock: bool,
    pub sensor: Option<Rotation>,
    /// The backend animates rotation: `set_rotation` leaves the turn to it.
    pub animate: bool,
    /// The backend can animate rotation (DRM); the setting decides whether it does.
    pub can_animate: bool,
    /// A turn for the backend to capture the screen for and carry out.
    pub request: Option<Rotation>,
    /// A rotation animation is on screen; shell gestures wait.
    pub turning: bool,
}

fn parse(line: &str) -> Option<Rotation> {
    let rest = line
        .split_once("orientation changed: ")
        .map(|(_, r)| r)
        .or_else(|| line.split_once("(orientation: ").map(|(_, r)| r))?;
    Rotation::from_sensor(rest.split([',', ')']).next()?.trim())
}

pub fn watch(handle: &LoopHandle<'static, Subline>) -> std::io::Result<()> {
    // monitor-sensor prints through stdio, which a pipe would block-buffer.
    let mut command = Command::new("stdbuf");
    command.args(["-oL", "monitor-sensor", "--accel"]).stdout(Stdio::piped()).stderr(Stdio::null());
    // Safety: prctl only marks this process; it is async-signal-safe. It dies with subline instead
    // of lingering under init when subline is killed.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().unwrap();
    smithay::reexports::rustix::io::ioctl_fionbio(stdout.as_fd(), true)?;
    let mut pending = String::new();
    handle
        .insert_source(Generic::new(stdout, Interest::READ, Mode::Level), move |_, stdout, state| {
            let _ = &child;
            let mut buf = [0u8; 1024];
            // Safety: the pipe is not dropped while the source is alive.
            match unsafe { stdout.get_mut() }.read(&mut buf) {
                Ok(0) => {
                    tracing::warn!("monitor-sensor exited; auto-rotate is off");
                    return Ok(PostAction::Remove);
                }
                Ok(n) => pending.push_str(&String::from_utf8_lossy(&buf[..n])),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(err) => return Err(err),
            }
            while let Some(end) = pending.find('\n') {
                let line: String = pending.drain(..=end).collect();
                if let Some(rotation) = parse(&line) {
                    state.sensor_rotation(rotation);
                }
            }
            Ok(PostAction::Continue)
        })
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(())
}

impl Subline {
    pub fn sensor_rotation(&mut self, rotation: Rotation) {
        tracing::debug!(?rotation, locked = self.rotation.lock, "accelerometer");
        self.rotation.sensor = Some(rotation);
        if !self.rotation.lock {
            self.set_rotation(rotation);
        }
    }

    /// The built-in panel turns, when it is on; off, it takes the sensor's turn when it comes on.
    pub fn set_rotation(&mut self, rotation: Rotation) {
        if self.rotation.current == rotation && self.rotation.request.is_none() || !self.screens.list.iter().any(|s| s.builtin) {
            return;
        }
        if self.rotation.animate {
            self.rotation.request = Some(rotation);
            self.request_redraw();
        } else {
            self.apply_rotation(rotation);
        }
    }

    /// The built-in panel turned; a monitor never turns with the tablet.
    pub fn apply_rotation(&mut self, rotation: Rotation) {
        let Some(output) = self.screens.list.iter().find(|s| s.builtin).map(|s| s.output.clone()) else { return };
        if self.rotation.current == rotation && output.current_transform() == rotation.output_transform() {
            return;
        }
        output.change_current_state(None, Some(rotation.output_transform()), None, None);
        self.rotation.current = rotation;
        if let Some(head) = self.outputs.heads.iter_mut().find(|h| h.name == output.name()) {
            head.transform = rotation.output_transform();
        }
        self.relayout();
    }

    pub fn windows_settled(&self) -> bool {
        self.space.elements().all(|w| {
            let toplevel = w.toplevel().unwrap();
            toplevel.with_pending_state(|s| s.size).is_none_or(|size| w.geometry().size == size)
        })
    }

    pub fn toggle_rotation_lock(&mut self) {
        self.rotation.lock = !self.rotation.lock;
        if !self.rotation.lock
            && let Some(rotation) = self.rotation.sensor
        {
            self.set_rotation(rotation);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_monitor_sensor_lines() {
        assert_eq!(parse("=== Has accelerometer (orientation: left-up, tilt: tilted-up)"), Some(Rotation::Rot90));
        assert_eq!(parse("    Accelerometer orientation changed: normal"), Some(Rotation::Normal));
        assert_eq!(parse("    Accelerometer orientation changed: right-up"), Some(Rotation::Rot270));
        assert_eq!(parse("    Tilt changed: vertical"), None);
        assert_eq!(parse("+++ iio-sensor-proxy appeared"), None);
    }
}
