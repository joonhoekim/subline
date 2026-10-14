//! Input from the backends, by the kind of device: `process_input_event` only hands each event
//! on.

mod device_keys;
mod devices;
mod keyboard;
mod pointer;
mod switch;
mod tablet;
mod touch;
mod touchpad;

use smithay::{
    backend::input::{Event, InputBackend, InputEvent, PointerButtonEvent, PointerMotionEvent},
    utils::{Logical, Point},
};

use subline_gesture::TouchEvent;

pub use device_keys::DeviceKey;
pub use devices::scroll_factor;
pub use keyboard::{Keys, TextOwner, XKB_START};
pub use switch::Switches;
pub use touchpad::PadGestures;

use crate::state::Subline;

/// The pointer acting as a finger, apart from the touchscreen's slots.
const POINTER_SLOT: u32 = u32::MAX;

impl Subline {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        self.request_redraw();
        self.power_input();
        // With the screen off only keys count: the power key, or any key to wake it.
        if self.power.display_off && !matches!(event, InputEvent::Keyboard { .. }) {
            return;
        }
        match event {
            InputEvent::Keyboard { event } => self.on_key::<I>(event),
            InputEvent::PointerMotionAbsolute { event } => self.pointer_motion_absolute::<I>(event),
            InputEvent::PointerMotion { event } => self.pointer_by(event.delta(), event.delta_unaccel(), event.time()),
            InputEvent::PointerButton { event } => self.pointer_button(event.button_code(), event.state(), event.time()),
            InputEvent::PointerAxis { event } => self.pointer_axis_event::<I>(event),
            InputEvent::TouchDown { event } => self.touch_down::<I>(event),
            InputEvent::TouchMotion { event } => self.touch_motion::<I>(event),
            InputEvent::TouchUp { event } => self.touch_up::<I>(event),
            InputEvent::TouchFrame { event } => self.on_touch(event.time().micros(), TouchEvent::Frame),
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
            event @ (InputEvent::TabletToolAxis { .. } | InputEvent::TabletToolProximity { .. } | InputEvent::TabletToolTip { .. } | InputEvent::TabletToolButton { .. }) => {
                self.tablet_tool(event)
            }
            InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. } | InputEvent::Special(_) => {}
        }
    }

    /// A press gives the keyboard to what it lands on: a layer surface that takes keys when
    /// clicked, or the window. One on a layer surface never reaches the window under it.
    fn focus_at(&mut self, pos: Point<f64, Logical>) {
        if self.modal().is_some() {
            return;
        }
        let layer = |s: &Self, layers| s.layer_surface_under(pos, layers).and_then(|(surface, _)| s.layer_of(&surface)).map(|(_, l)| l);
        let on_layer = layer(self, crate::layers::ABOVE_WINDOWS).or_else(|| self.window_at(pos).is_none().then(|| layer(self, crate::layers::UNDER_WINDOWS)).flatten());
        let was = self.layer_focus.take();
        if let Some(layer) = on_layer {
            self.layer_focus = layer.can_receive_keyboard_focus().then(|| layer.wl_surface().clone()).or(was);
            self.keyboard_focus_update();
            return;
        }
        if let Some(window) = self.window_at(pos)
            && self.layout_mut().focus_window(&window)
        {
            self.relayout();
        } else if was.is_some() {
            self.keyboard_focus_update();
        }
    }
}
