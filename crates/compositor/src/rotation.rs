//! Auto-rotate (11장): iio-sensor-proxy's accelerometer orientation, read through its
//! `monitor-sensor` tool, turns the output and the touch together unless rotation is locked.

use std::{
    io::Read,
    os::{fd::AsFd, unix::process::CommandExt},
    process::{Command, Stdio},
};

use smithay::{
    reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic},
    utils::Transform,
};

use crate::{gesture::TouchRotation, state::Subline};

impl TouchRotation {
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

/// The orientation named in one line of `monitor-sensor --accel` output.
fn parse(line: &str) -> Option<TouchRotation> {
    let rest = line
        .split_once("orientation changed: ")
        .map(|(_, r)| r)
        .or_else(|| line.split_once("(orientation: ").map(|(_, r)| r))?;
    TouchRotation::from_sensor(rest.split([',', ')']).next()?.trim())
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
    pub fn sensor_rotation(&mut self, rotation: TouchRotation) {
        tracing::debug!(?rotation, locked = self.rotation_lock, "accelerometer");
        self.sensor = Some(rotation);
        if !self.rotation_lock {
            self.set_rotation(rotation);
        }
    }

    /// Turns to `rotation`, through the backend's animation when it has one (11장).
    pub fn set_rotation(&mut self, rotation: TouchRotation) {
        if self.touch_rotation == rotation && self.rotation_request.is_none() {
            return;
        }
        if self.animate_rotation {
            self.rotation_request = Some(rotation);
            self.request_redraw();
        } else {
            self.apply_rotation(rotation);
        }
    }

    pub fn apply_rotation(&mut self, rotation: TouchRotation) {
        let Some(output) = self.space.outputs().next().cloned() else { return };
        if self.touch_rotation == rotation && output.current_transform() == rotation.output_transform() {
            return;
        }
        output.change_current_state(None, Some(rotation.output_transform()), None, None);
        self.touch_rotation = rotation;
        self.relayout();
    }

    /// Every window has drawn itself at the size it was last configured to.
    pub fn windows_settled(&self) -> bool {
        self.space.elements().all(|w| {
            let toplevel = w.toplevel().unwrap();
            toplevel.with_pending_state(|s| s.size).is_none_or(|size| w.geometry().size == size)
        })
    }

    pub fn toggle_rotation_lock(&mut self) {
        self.rotation_lock = !self.rotation_lock;
        if !self.rotation_lock
            && let Some(rotation) = self.sensor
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
        assert_eq!(parse("=== Has accelerometer (orientation: left-up, tilt: tilted-up)"), Some(TouchRotation::Rot90));
        assert_eq!(parse("    Accelerometer orientation changed: normal"), Some(TouchRotation::Normal));
        assert_eq!(parse("    Accelerometer orientation changed: right-up"), Some(TouchRotation::Rot270));
        assert_eq!(parse("    Tilt changed: vertical"), None);
        assert_eq!(parse("+++ iio-sensor-proxy appeared"), None);
    }
}
