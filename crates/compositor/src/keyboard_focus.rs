//! Who the keyboard is for, decided in one place: a lock over everything, then a layer surface
//! that asks for every key, then the shell's own text field, then a layer surface that was
//! clicked, then a picture in picture window pressed, then a drawer's window, then the focused window. When the keyboard moves, the pointer's focus is worked out
//! again where the cursor stands, without moving it; a press, the wheel and a lock work it out
//! even while the cursor is hidden, since the last touch may have left it on another surface.

use smithay::{
    backend::input::InputTime, input::pointer::MotionEvent,
    reexports::wayland_server::protocol::wl_surface::WlSurface, utils::SERIAL_COUNTER,
};

use crate::state::Subline;

/// What the keyboard's owner is worked out from besides the lock, the layers and the shell.
#[derive(Default)]
pub struct KeyFocus {
    /// The window of the display at hand's grid the keyboard goes to when nothing above it
    /// (a lock, a layer surface, a shell field) takes it.
    pub window: Option<WlSurface>,
    /// A layer surface that asks for keys once clicked, and was.
    pub layer: Option<WlSurface>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum KeyboardOwner {
    /// A lock client's surface on the display at hand (none while it has not made one).
    Lock(Option<WlSurface>),
    /// A layer surface with exclusive keyboard interactivity.
    Layer(WlSurface),
    /// The shell's text field (home search, the greeter's password); the window keeps the
    /// keyboard focus but the shell takes the keys.
    Field,
    /// An on-demand layer surface the user clicked.
    Clicked(WlSurface),
    Window(Option<WlSurface>),
}

impl KeyboardOwner {
    /// Keys go to a client surface that is not the focused window.
    pub fn is_layer(&self) -> bool {
        matches!(self, Self::Layer(_) | Self::Clicked(_))
    }
}

impl Subline {
    pub fn keyboard_owner(&self) -> KeyboardOwner {
        if self.lock.locked() {
            return KeyboardOwner::Lock(self.lock_keyboard_surface());
        }
        if let Some(surface) = self.layer_exclusive() {
            return KeyboardOwner::Layer(surface);
        }
        if self.field.is_some() {
            return KeyboardOwner::Field;
        }
        if let Some(surface) = self
            .key_focus
            .layer
            .as_ref()
            .filter(|s| self.layer_takes_keys(s))
        {
            return KeyboardOwner::Clicked(surface.clone());
        }
        if let Some(surface) = self
            .pip_keys_surface()
            .or_else(|| self.drawer_keys_surface())
        {
            return KeyboardOwner::Window(Some(surface));
        }
        KeyboardOwner::Window(self.key_focus.window.clone())
    }

    /// Gives wl_keyboard to whoever owns the keyboard now; if that changed, the pointer's focus
    /// follows what is under it.
    pub fn keyboard_focus_update(&mut self) {
        let focus = match self.keyboard_owner() {
            KeyboardOwner::Lock(s) | KeyboardOwner::Window(s) => s,
            KeyboardOwner::Layer(s) | KeyboardOwner::Clicked(s) => Some(s),
            KeyboardOwner::Field => self.key_focus.window.clone(),
        };
        let keyboard = self.keyboard();
        if keyboard.current_focus() != focus {
            // kitty takes no text once the keyboard left it.
            self.compose_flush();
            if self.field.is_none() {
                self.typed_into_over();
            }
            // Smithay holds the keyboard locked while it moves, and says nothing of a move to no
            // one: what else is to follow does so from here.
            keyboard.set_focus(self, focus.clone(), SERIAL_COUNTER.next_serial());
            // fcitx5 tells windows apart by these, and drops its word at a change heard after it
            // was activated.
            self.foreign_toplevels_refresh();
            self.text_input_focus(focus);
            self.attention_seen();
            self.pointer_refocus();
        }
    }

    /// The pointer's focus as the surface under the cursor now, which moving windows or a new
    /// keyboard focus may have changed under a still cursor. Not while the pointer is not in use.
    pub fn pointer_refocus(&mut self) {
        if self.cursor.visible {
            self.pointer_retarget();
        }
    }

    /// The pointer's focus as the surface under it now, shown or not: what a press, the wheel or
    /// a lock goes by. Not while a button is held (the press keeps its surface).
    pub fn pointer_retarget(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        if pointer.is_grabbed() || self.input.shell_pointer {
            return;
        }
        let location = pointer.current_location();
        let under = self.pointer_under(location);
        let time = InputTime::from_micros(self.input_now());
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
    }
}
