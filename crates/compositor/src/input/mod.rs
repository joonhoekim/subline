//! Input from the backends, by the kind of device: `process_input_event` only hands each event
//! on.

mod device_keys;
mod devices;
mod edge_continue;
mod keyboard;
mod lag;
mod mouse;
mod pan;
mod pointer;
mod switch;
mod synthetic;
mod tablet;
mod touch;
mod touchpad;

use smithay::{
    backend::input::{
        Event, InputBackend, InputEvent, InputTime, PointerButtonEvent, PointerMotionEvent,
    },
    utils::{Logical, Point},
};

use subline_gesture::TouchEvent;

pub use device_keys::DeviceKey;
pub use devices::scroll_factor;
pub use edge_continue::EdgeContinues;
pub use keyboard::{FieldTold, Keys, TextOwner};
pub use lag::Lag;
pub use switch::Switches;
pub use synthetic::SyntheticPen;
pub use tablet::Pen;
pub use touch::Touches;
pub use touchpad::PadGestures;

use crate::state::Subline;

/// What input keeps between events: the keys, the fingers, the pen, the devices and switches.
#[derive(Default)]
pub struct Input {
    pub keys: Keys,
    pub touches: Touches,
    /// The shell holds the pointer until release or cancellation (including a lock).
    pub shell_pointer: bool,
    /// While held, the pointer drags this window or, without one, acts as a finger.
    floating_grab: Option<pointer::FloatingGrab>,
    /// Buttons pressed during a window drag, whose releases belong to us even after cancellation.
    drag_buttons: Vec<u32>,
    /// Mouse buttons the pen holds where it is the pointer: (the pen's button or tip, the mouse's).
    pub pen: Pen,
    pub synthetic_pen: SyntheticPen,
    /// Input devices on the device; pointers are configured from the settings as they come and change.
    pub devices: Vec<smithay::reexports::input::Device>,
    /// The touchscreens among them, each with whether it is on USB (an external monitor's).
    pub touchscreens: Vec<(smithay::reexports::input::Device, bool)>,
    /// The touchscreen of the touch going down now.
    pub touch_device: Option<smithay::reexports::input::Device>,
    /// A keyboard with letter keys is connected (not the tablet's own buttons).
    pub keyboard_plugged: bool,
    /// One is plugged in and can be typed on: not folded away in tablet mode.
    pub keyboard_attached: bool,
    pub switches: Switches,
    pub touchpad: PadGestures,
    pub edge_continue: EdgeContinues,
    pub lag: Lag,
    /// Mouse buttons down that do what the settings give them.
    pub mouse_held: Vec<mouse::Held>,
    pan: Option<pan::Pan>,
}

/// Whether the event says the person is there: a press, a touch, the pointer moving. Lifts and
/// releases do not, nor the system's keys (the power key is the policy's), nor a switch (the lid
/// is its own).
fn wakes<I: InputBackend>(event: &InputEvent<I>) -> bool {
    use smithay::backend::input::{ButtonState, KeyState, KeyboardKeyEvent};
    match event {
        InputEvent::Keyboard { event } => {
            event.state() == KeyState::Pressed
                && DeviceKey::of(event.key_code().raw().saturating_sub(8)).is_none()
        }
        InputEvent::PointerButton { event } => event.state() == ButtonState::Pressed,
        InputEvent::PointerMotion { .. }
        | InputEvent::PointerMotionAbsolute { .. }
        | InputEvent::PointerAxis { .. }
        | InputEvent::TouchDown { .. }
        | InputEvent::TouchMotion { .. } => true,
        InputEvent::GestureSwipeBegin { .. }
        | InputEvent::GestureSwipeUpdate { .. }
        | InputEvent::GesturePinchBegin { .. }
        | InputEvent::GesturePinchUpdate { .. }
        | InputEvent::GestureHoldBegin { .. } => true,
        InputEvent::TabletToolAxis { .. }
        | InputEvent::TabletToolTip { .. }
        | InputEvent::TabletToolButton { .. } => true,
        _ => false,
    }
}

/// The pointer acting as a finger, apart from the touchscreen's slots.
pub(crate) const POINTER_SLOT: u32 = u32::MAX;

/// Two touches this close in time are a double tap on a screen that is off.
const DOUBLE_TAP: std::time::Duration = std::time::Duration::from_millis(500);

impl Subline {
    /// Now in microseconds on libinput's clock (the monotonic one): the time every input event
    /// made up here carries, so it falls in line with the devices' own.
    pub fn input_now(&self) -> u64 {
        self.monotonic().as_micros() as u64
    }

    /// Whether a touch may turn a screen that is off back on, as `power.touch_wake` says: any
    /// touch, the second of two taps, or none. What is no touch always may.
    fn touch_wakes<I: InputBackend>(&mut self, event: &InputEvent<I>) -> bool {
        let down = match event {
            InputEvent::TouchDown { .. } => true,
            InputEvent::TouchMotion { .. } => false,
            _ => return true,
        };
        match self.settings.choice("power.touch_wake") {
            "tap" => true,
            "double-tap" if down => {
                let now = std::time::Instant::now();
                self.power
                    .tapped_off
                    .replace(now)
                    .is_some_and(|before| now.duration_since(before) <= DOUBLE_TAP)
            }
            _ => false,
        }
    }

    /// Told only of libinput's events, which are stamped on the monotonic clock.
    fn input_lag<I: InputBackend>(&mut self, event: &InputEvent<I>) {
        if !self.caps.libinput {
            return;
        }
        let Some((micros, device)) = lag::stamp(event) else {
            return;
        };
        let lag = self
            .monotonic()
            .saturating_sub(std::time::Duration::from_micros(micros));
        match self.input.lag.heard(lag) {
            Some(lag::Told::Began) => {
                use smithay::backend::input::Device;
                tracing::warn!(
                    lag_ms = lag.as_millis() as u64,
                    device = device.name(),
                    "input read late: the main loop was held up"
                );
            }
            Some(lag::Told::Ended { worst, events }) => tracing::info!(
                worst_ms = worst.as_millis() as u64,
                events,
                "input caught up"
            ),
            None => {}
        }
    }

    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>)
    where
        I::Device: 'static,
    {
        self.input_lag(&event);
        // Keys, the pointer and fingers act where they are: those displays draw again, before and
        // after (the event may move to another), not every one there is.
        let local = matches!(
            event,
            InputEvent::Keyboard { .. }
                | InputEvent::PointerMotion { .. }
                | InputEvent::PointerMotionAbsolute { .. }
                | InputEvent::PointerButton { .. }
                | InputEvent::PointerAxis { .. }
                | InputEvent::TouchDown { .. }
                | InputEvent::TouchMotion { .. }
                | InputEvent::TouchUp { .. }
                | InputEvent::TouchFrame { .. }
        );
        // A pen over an app that takes it changes nothing the shell draws: it says when it does.
        let pen = matches!(
            event,
            InputEvent::TabletToolAxis { .. }
                | InputEvent::TabletToolProximity { .. }
                | InputEvent::TabletToolTip { .. }
                | InputEvent::TabletToolButton { .. }
        );
        if local {
            self.redraw_where_input_is();
        } else if !pen {
            self.request_redraw();
        }
        self.frames.input_heard();
        let off = self.power.display_off;
        if off {
            self.end_floating_grab();
            self.end_pan(None, InputTime::from_micros(self.input_now()));
        }
        if wakes(&event) && !(off && !self.touch_wakes(&event)) {
            self.power_input();
        } else {
            self.power_touched();
        }
        // What wakes the screen does nothing else: no touch reaches an app unseen. Keys still go
        // on, for the system's (the power key); a pen's nearness too, or it would wake the screen
        // out of reach until lifted away and back.
        if off
            && !matches!(
                event,
                InputEvent::Keyboard { .. } | InputEvent::TabletToolProximity { .. }
            )
        {
            return;
        }
        match event {
            InputEvent::Keyboard { event } => self.on_key::<I>(event, off),
            InputEvent::PointerMotionAbsolute { event } => {
                self.pointer_motion_absolute::<I>(event);
            }
            InputEvent::PointerMotion { event } => {
                let device = event.device();
                self.cursor_of_mouse(&devices::mouse_name(&device));
                if !self.pan_motion(&device, pan::Motion::By(event.delta()), event.time()) {
                    self.pointer_by(event.delta(), event.delta_unaccel(), event.time())
                }
            }
            InputEvent::PointerButton { event } => {
                self.mouse_button(
                    &event.device(),
                    event.button_code(),
                    event.state(),
                    event.time(),
                );
            }
            InputEvent::PointerAxis { event } => self.pointer_axis_event::<I>(event),
            InputEvent::TouchDown { event } => self.touch_down::<I>(event),
            InputEvent::TouchMotion { event } => self.touch_motion::<I>(event),
            InputEvent::TouchUp { event } => self.touch_up::<I>(event),
            InputEvent::TouchFrame { event } => {
                self.on_touch(event.time().micros(), TouchEvent::Frame)
            }
            InputEvent::TouchCancel { event } => self.touch_cancel::<I>(event),
            event @ (InputEvent::GestureSwipeBegin { .. }
            | InputEvent::GestureSwipeUpdate { .. }
            | InputEvent::GestureSwipeEnd { .. }
            | InputEvent::GesturePinchBegin { .. }
            | InputEvent::GesturePinchUpdate { .. }
            | InputEvent::GesturePinchEnd { .. }
            | InputEvent::GestureHoldBegin { .. }
            | InputEvent::GestureHoldEnd { .. }) => self.touchpad_gesture(event),
            event @ InputEvent::SwitchToggle { .. } => self.switch_toggle(event),
            event @ (InputEvent::TabletToolAxis { .. }
            | InputEvent::TabletToolProximity { .. }
            | InputEvent::TabletToolTip { .. }
            | InputEvent::TabletToolButton { .. }) => self.tablet_tool(event),
            InputEvent::DeviceAdded { .. }
            | InputEvent::DeviceRemoved { .. }
            | InputEvent::Special(_) => {}
        }
        if std::mem::take(&mut self.input.pen.redraw)
            && let Some(output) = self
                .touch_display_on(false)
                .map(|i| self.displays.list[i].output.clone())
        {
            self.queue_redraw(&output);
            self.redraw_where_input_is();
        } else if local {
            self.redraw_where_input_is();
        }
    }

    /// A press gives the keyboard to what it lands on: a layer surface that takes keys when
    /// clicked, or the window. One on a layer surface never reaches the window under it.
    fn focus_at(&mut self, pos: Point<f64, Logical>) {
        if self.modal().is_some() {
            return;
        }
        let pip = self.pip_at(pos);
        let drawer = if pip.is_some() {
            None
        } else {
            self.drawer_at(pos)
        };
        let drawn = drawer.and_then(|_| self.drawer_window_at(pos));
        if let Some(i) = self.home.drawer()
            && drawer.map(|(at, _)| at) != Some(i)
        {
            self.home_to(None);
            self.relayout();
        }
        if self.pip_take_keys(pip.clone()) | self.drawer_take_keys(drawn) {
            self.keyboard_focus_update();
        }
        if pip.is_some() {
            return;
        }
        if drawer.is_some() {
            if self.key_focus.layer.take().is_some() {
                self.keyboard_focus_update();
            }
            return;
        }
        let layer = |s: &Self, layers| {
            s.layer_surface_under(pos, layers)
                .and_then(|(surface, _)| s.layer_of(&surface))
                .map(|(_, l)| l)
        };
        let on_layer = layer(self, crate::layers::ABOVE_WINDOWS).or_else(|| {
            self.window_at(pos)
                .is_none()
                .then(|| layer(self, crate::layers::UNDER_WINDOWS))
                .flatten()
        });
        let was = self.key_focus.layer.take();
        if let Some(layer) = on_layer {
            self.key_focus.layer = layer
                .can_receive_keyboard_focus()
                .then(|| layer.wl_surface().clone())
                .or(was);
            self.keyboard_focus_update();
            return;
        }
        self.pressed_in = self.window_at(pos).and_then(|w| {
            let origin = self.surface_origin(&w)?;
            Some((w.clone(), (pos.y - origin.y as f64).round() as i32))
        });
        if let Some(tile) = self.tile_at(pos)
            && self.layout_mut().focus_tile(&tile)
        {
            self.relayout();
        } else if was.is_some() {
            self.keyboard_focus_update();
        }
    }
}
