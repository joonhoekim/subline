//! Auto-rotate from iio-sensor-proxy's `monitor-sensor`, turning output and touch together.

use std::{
    io::Read,
    os::fd::AsFd,
    process::{Command, Stdio},
};

use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic};

use subline_gesture::TouchEvent;

use crate::{
    state::{State, Subline},
    transform::rotation_transform,
};

pub use subline_geom::Rotation;

pub fn to_screen(rotation: Rotation, event: TouchEvent) -> TouchEvent {
    match event {
        TouchEvent::Down { slot, x, y } => {
            let (x, y) = rotation.to_screen(x, y);
            TouchEvent::Down { slot, x, y }
        }
        TouchEvent::Motion { slot, x, y } => {
            let (x, y) = rotation.to_screen(x, y);
            TouchEvent::Motion { slot, x, y }
        }
        other => other,
    }
}

#[derive(Debug, Default)]
pub struct Turning {
    pub current: Rotation,
    pub lock: bool,
    pub sensor: Option<Rotation>,
    /// Rotations turn on screen (the backend can, and the setting says so): `set_rotation`
    /// leaves the turn to the frame.
    pub animate: bool,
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

pub fn watch(handle: &LoopHandle<'static, State>) -> std::io::Result<()> {
    // monitor-sensor prints through stdio, which a pipe would block-buffer.
    let mut command = Command::new("stdbuf");
    command.args(["-oL", "monitor-sensor", "--accel"]).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = crate::restart::helper(&mut command)?;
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
        if self.rotation.current == rotation && self.rotation.request.is_none() || !self.displays.list.iter().any(|s| s.builtin) {
            return;
        }
        self.wallpaper_ahead(rotation);
        if self.rotation.animate {
            self.rotation.request = Some(rotation);
            self.request_redraw();
        } else {
            self.apply_rotation(rotation);
        }
    }

    /// The background fitted for the turned panel while the turn plays, so it shows at once.
    fn wallpaper_ahead(&mut self, rotation: Rotation) {
        let Some(display) = self.displays.list.iter_mut().find(|s| s.builtin) else { return };
        let Some(mode) = display.output.current_mode() else { return };
        let size = rotation_transform(rotation).transform_size(mode.size);
        display.desk.wallpaper.prepare(&self.settings, &self.loop_handle, (size.w, size.h));
    }

    /// The built-in panel turned; a monitor never turns with the tablet.
    pub fn apply_rotation(&mut self, rotation: Rotation) {
        let Some(output) = self.displays.list.iter().find(|s| s.builtin).map(|s| s.output.clone()) else { return };
        if self.rotation.current == rotation && output.current_transform() == rotation_transform(rotation) {
            return;
        }
        output.change_current_state(None, Some(rotation_transform(rotation)), None, None);
        self.rotation.current = rotation;
        if let Some(head) = self.outputs.heads.iter_mut().find(|h| h.name == output.name()) {
            head.transform = rotation_transform(rotation);
        }
        self.relayout();
    }

    pub fn windows_settled(&self) -> bool {
        self.space.elements().filter(|w| !self.pip.has(w)).all(|w| {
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
