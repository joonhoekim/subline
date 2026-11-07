//! Auto-rotate from iio-sensor-proxy's accelerometer, turning output and touch together.

use smithay::reexports::calloop::LoopHandle;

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
    /// Claims and releases the accelerometer, where there is one.
    pub accel: Option<std::sync::mpsc::Sender<crate::providers::accel::Command>>,
}

/// The accelerometer's orientations into `sensor_rotation`; claimed by `rotation_sensor_follow`.
pub fn watch(handle: &LoopHandle<'static, State>) -> std::sync::mpsc::Sender<crate::providers::accel::Command> {
    let tx = crate::state::to_loop(handle, |state, rotation| {
        state.sensor_rotation(rotation);
    });
    crate::providers::accel::start(tx)
}

/// Whether display `i` turns with the accelerometer: only the built-in panel, the first.
pub fn turns(display: usize) -> bool {
    display == 0
}

impl Subline {
    /// A touch on display `display` in its screen's terms: turned as the panel is, if it turns.
    pub fn turned_touch(&self, display: usize, event: TouchEvent) -> TouchEvent {
        if turns(display) { to_screen(self.rotation.current, event) } else { event }
    }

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

    /// Unlocked, the sensor is claimed again and its first reading turns the screen.
    pub fn toggle_rotation_lock(&mut self) {
        self.rotation.lock = !self.rotation.lock;
        self.rotation_sensor_follow();
    }

    /// The accelerometer is held only while it can turn the screen: on and unlocked.
    pub fn rotation_sensor_follow(&mut self) {
        let want = !self.power.display_off && !self.rotation.lock;
        if let Some(accel) = &self.rotation.accel {
            let _ = accel.send(if want { crate::providers::accel::Command::Claim } else { crate::providers::accel::Command::Release });
        }
    }
}
