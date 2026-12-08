//! Auto-rotate from iio-sensor-proxy's accelerometer, turning output and touch together. The
//! proxy keeps an orientation between two edges and lying flat; here is when the panel follows
//! it: unlocked, and held as a tablet (`display.auto_rotate`).

use smithay::reexports::calloop::LoopHandle;

use subline_gesture::TouchEvent;

use crate::{
    state::{State, Subline},
    transform::rotation_transform,
};

pub use subline_geom::Rotation;

/// The rotations by quarter turns, as a session keeps the locked one.
pub const QUARTERS: [Rotation; 4] = [
    Rotation::Normal,
    Rotation::Rot90,
    Rotation::Rot180,
    Rotation::Rot270,
];
/// How long after the last finger lifts a turn held back for it is made.
const AFTER_TOUCH: std::time::Duration = std::time::Duration::from_millis(300);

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
    /// An accelerometer is there: the proxy said so, or a reading came.
    pub sensed: bool,
    /// Rotations turn on screen (the backend can, and the setting says so): `set_rotation`
    /// leaves the turn to the frame.
    pub animate: bool,
    /// A turn for the backend to capture the screen for and carry out.
    pub request: Option<Rotation>,
    /// A rotation animation is on screen; shell gestures wait.
    pub turning: bool,
    /// Claims and releases the accelerometer, where there is one.
    pub accel: Option<std::sync::mpsc::Sender<crate::providers::accel::Command>>,
    /// The sensor's turn waits for the fingers and the pen to lift.
    waiting: bool,
    /// `rotation_follows` as it last was.
    followed: bool,
}

/// The accelerometer's orientations into `sensor_rotation`; claimed by `rotation_sensor_follow`.
pub fn watch(
    handle: &LoopHandle<'static, State>,
) -> std::sync::mpsc::Sender<crate::providers::accel::Command> {
    use crate::providers::accel::Reading;
    let tx = crate::state::to_loop(handle, |state, reading| match reading {
        Reading::There(there) => state.rotation_sensed(there),
        Reading::Turned(rotation) => state.sensor_rotation(rotation),
    });
    crate::providers::accel::start(tx)
}

impl Subline {
    /// The device's accelerometer, followed from now. A check's instance beside the owner's
    /// session leaves the real sensor alone.
    pub fn rotation_sensor_watch(&mut self) {
        if std::env::var_os("SUBLINE_ACCELEROMETER").is_none_or(|v| v != "off") {
            self.rotation.accel = Some(watch(&self.loop_handle));
            self.rotation_sensor_follow();
        }
    }

    /// Whether display `display` turns with the accelerometer: only the built-in panel.
    pub fn turns(&self, display: usize) -> bool {
        self.displays.list.get(display).is_some_and(|d| d.builtin)
    }

    /// A touch on display `display` in its screen's terms: turned as the panel is, if it turns.
    pub fn turned_touch(&self, display: usize, event: TouchEvent) -> TouchEvent {
        if self.turns(display) {
            to_screen(self.rotation.current, event)
        } else {
            event
        }
    }

    /// Whether the rotation lock holds anything: a built-in panel, and an accelerometer to turn it.
    pub fn rotation_can_turn(&self) -> bool {
        self.rotation.sensed && self.displays.list.iter().any(|d| d.builtin)
    }

    fn rotation_sensed(&mut self, there: bool) {
        if std::mem::replace(&mut self.rotation.sensed, there) != there {
            self.request_redraw();
        }
    }

    /// Whether the accelerometer turns the built-in panel: unlocked, and as `display.auto_rotate`
    /// has it. A device with no tablet-mode switch cannot tell a keyboard to type on from one
    /// folded away, and is taken for a tablet.
    pub fn rotation_follows(&self) -> bool {
        !self.rotation.lock
            && match self.settings.choice("display.auto_rotate") {
                "always" => true,
                "never" => false,
                _ => !self.input.switches.tablet_switch || self.input.switches.tablet_mode,
            }
    }

    /// Where the built-in panel is to be turned, if anywhere: with the sensor while it follows,
    /// upright while a keyboard to type on (or the setting) holds it, as it is while locked.
    pub fn rotation_wanted(&self) -> Option<Rotation> {
        match (self.rotation.lock, self.rotation_follows()) {
            (true, _) => None,
            (false, true) => self.rotation.sensor,
            (false, false) => Some(Rotation::Normal),
        }
    }

    /// A reading that comes while the sensor is not followed (the claim let go a moment late, a
    /// check's hook) is dropped: followed again, the claim's own first reading turns the screen.
    pub fn sensor_rotation(&mut self, rotation: Rotation) {
        self.rotation_sensed(true);
        let follows = self.rotation_follows();
        tracing::debug!(?rotation, follows, "accelerometer");
        if follows {
            self.rotation.sensor = Some(rotation);
            self.rotation_turn();
        }
    }

    /// The panel turned to where it is wanted, once no finger and no pen is on it.
    fn rotation_turn(&mut self) {
        let Some(rotation) = self.rotation_wanted() else {
            return;
        };
        // Under a finger or a pen the screen stays as it is: a stroke, a key, a drag are not
        // turned in the middle.
        if !(self.touching() || self.pen_on_glass()) {
            self.set_rotation(rotation);
        } else if !std::mem::replace(&mut self.rotation.waiting, true) {
            use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
            let _ =
                self.loop_handle
                    .insert_source(Timer::from_duration(AFTER_TOUCH), |_, _, state| {
                        if state.touching() || state.pen_on_glass() {
                            return TimeoutAction::ToDuration(AFTER_TOUCH);
                        }
                        state.rotation.waiting = false;
                        if let Some(rotation) = state.rotation_wanted() {
                            state.set_rotation(rotation);
                        }
                        TimeoutAction::Drop
                    });
        }
    }

    /// What decides whether the sensor is followed changed (the tablet-mode switch, the setting):
    /// held, the panel goes upright and the sensor's last word is forgotten; followed again, the
    /// sensor is claimed and its first reading turns the screen.
    pub fn rotation_follow_changed(&mut self) {
        let follows = self.rotation_follows();
        if std::mem::replace(&mut self.rotation.followed, follows) == follows {
            return;
        }
        tracing::info!(
            follows,
            lock = self.rotation.lock,
            tablet_mode = self.input.switches.tablet_mode,
            "auto-rotate"
        );
        if !follows && !self.rotation.lock {
            self.rotation.sensor = None;
        }
        self.rotation_sensor_follow();
        self.rotation_turn();
    }

    /// The built-in panel turns, when it is on; off, it takes the sensor's turn when it comes on.
    pub fn set_rotation(&mut self, rotation: Rotation) {
        if self.rotation.current == rotation && self.rotation.request.is_none()
            || !self.displays.list.iter().any(|s| s.builtin)
        {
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
        let Some(display) = self.displays.list.iter_mut().find(|s| s.builtin) else {
            return;
        };
        let Some(mode) = display.output.current_mode() else {
            return;
        };
        let size = rotation_transform(rotation).transform_size(mode.size);
        display
            .desk
            .wallpaper
            .prepare(&self.settings, &self.loop_handle, (size.w, size.h));
    }

    /// The built-in panel turned; a monitor never turns with the tablet.
    pub fn apply_rotation(&mut self, rotation: Rotation) {
        let Some(output) = self
            .displays
            .list
            .iter()
            .find(|s| s.builtin)
            .map(|s| s.output.clone())
        else {
            return;
        };
        if self.rotation.current == rotation
            && output.current_transform() == rotation_transform(rotation)
        {
            return;
        }
        output.change_current_state(None, Some(rotation_transform(rotation)), None, None);
        self.rotation.current = rotation;
        if let Some(head) = self
            .outputs
            .heads
            .iter_mut()
            .find(|h| h.name == output.name())
        {
            head.transform = rotation_transform(rotation);
        }
        self.relayout();
    }

    pub fn windows_settled(&self) -> bool {
        self.space
            .elements()
            .filter(|w| !self.pip.has(w) && !self.drawers.has(w))
            .all(|w| {
                let toplevel = w.toplevel().unwrap();
                toplevel
                    .with_pending_state(|s| s.size)
                    .is_none_or(|size| w.geometry().size == size)
            })
    }

    pub fn toggle_rotation_lock(&mut self) {
        self.rotation_lock_set(!self.rotation.lock);
    }

    /// Unlocked, the sensor is claimed again and its first reading turns the screen; with a
    /// keyboard to type on holding the panel, it goes upright.
    pub fn rotation_lock_set(&mut self, lock: bool) {
        if std::mem::replace(&mut self.rotation.lock, lock) == lock {
            return;
        }
        self.rotation.followed = self.rotation_follows();
        self.rotation_sensor_follow();
        self.rotation_turn();
        self.session_changed();
    }

    /// The accelerometer is held only while it can turn the screen: on and followed.
    pub fn rotation_sensor_follow(&mut self) {
        let want = !self.power.display_off && self.rotation_follows();
        if let Some(accel) = &self.rotation.accel {
            let _ = accel.send(if want {
                crate::providers::accel::Command::Claim
            } else {
                crate::providers::accel::Command::Release
            });
        }
    }
}
