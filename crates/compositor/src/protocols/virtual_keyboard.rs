//! zwp_virtual_keyboard_v1: keys a client makes up, above all those an input method gives back
//! to the app. They go straight to the focused app, past shortcuts and the input method's grab,
//! read with the seat's keymap.

use smithay::{
    backend::input::{Event, InputEvent, KeyboardKeyEvent},
    utils::SERIAL_COUNTER,
    wayland::virtual_keyboard::{VirtualKeyboardBackend, VirtualKeyboardDevice, VirtualKeyboardHandler, VirtualKeyboardSpecialEvent},
};

use crate::state::Subline;

impl VirtualKeyboardHandler for Subline {
    fn process_virtual_keyboard_event(&mut self, event: InputEvent<VirtualKeyboardBackend>) {
        match event {
            InputEvent::Keyboard { event } => {
                let keyboard = self.keyboard();
                // The modifiers go with every key: the seat's may have changed without the app
                // hearing, while the keys that changed them went to the input method.
                keyboard.input_forward(self, event.key_code(), event.state(), SERIAL_COUNTER.next_serial(), event.time(), true);
            }
            InputEvent::DeviceAdded { device } | InputEvent::Special(VirtualKeyboardSpecialEvent::KeymapChanged { device }) => {
                self.virtual_keymap_check(&device);
            }
            _ => {}
        }
    }
}

impl Subline {
    /// A keyboard's own keymap is not sent on to the app: its keys are read with the seat's.
    fn virtual_keymap_check(&mut self, device: &VirtualKeyboardDevice) {
        let Some(theirs) = device.keymap() else { return };
        let keyboard = self.keyboard();
        let ours = keyboard.with_xkb_state(self, |context| context.xkb().lock().unwrap().keymap_as_string());
        if *theirs != *ours {
            tracing::warn!("virtual keyboard with a keymap of its own: its keys are read with the seat's");
        }
    }
}
