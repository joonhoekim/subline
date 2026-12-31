//! What a remote desktop server (wayvnc) makes to drive a session: a virtual pointer and a
//! virtual keyboard of its own, apart from any input method.

use std::{os::fd::AsFd, os::unix::net::UnixStream, path::Path};

use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_output::WlOutput, wl_pointer, wl_registry::WlRegistry, wl_seat::WlSeat},
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

pub struct State;

pub struct Remote {
    queue: EventQueue<State>,
    pub pointer: ZwlrVirtualPointerV1,
    pub keyboard: ZwpVirtualKeyboardV1,
    time: u32,
}

impl Remote {
    /// A pointer for the whole layout, or for the `nth` display the registry lists.
    pub fn connect(wayland: &Path, nth: Option<usize>) -> Self {
        let conn = Connection::from_socket(UnixStream::connect(wayland).unwrap()).unwrap();
        let (globals, mut queue) = registry_queue_init::<State>(&conn).unwrap();
        let qh = queue.handle();
        let seat: WlSeat = globals.bind(&qh, 1..=7, ()).unwrap();
        let manager: ZwlrVirtualPointerManagerV1 = globals
            .bind(&qh, 1..=2, ())
            .expect("zwlr_virtual_pointer_manager_v1");
        let pointer = match nth {
            None => manager.create_virtual_pointer(Some(&seat), &qh, ()),
            Some(n) => {
                let name = globals
                    .contents()
                    .clone_list()
                    .into_iter()
                    .filter(|g| g.interface == "wl_output")
                    .nth(n)
                    .expect("that display")
                    .name;
                let output: WlOutput = globals.registry().bind(name, 4, &qh, ());
                manager.create_virtual_pointer_with_output(Some(&seat), Some(&output), &qh, ())
            }
        };
        let keyboards: ZwpVirtualKeyboardManagerV1 = globals
            .bind(&qh, 1..=1, ())
            .expect("zwp_virtual_keyboard_manager_v1");
        let keyboard = keyboards.create_virtual_keyboard(&seat, &qh, ());
        // No keymap of its own: its keys are read with the seat's.
        let none = std::fs::File::open("/dev/null").unwrap();
        keyboard.keymap(0, none.as_fd(), 0);
        queue.roundtrip(&mut State).unwrap();
        Self {
            queue,
            pointer,
            keyboard,
            time: 0,
        }
    }

    fn tick(&mut self) -> u32 {
        self.time += 10;
        self.time
    }

    fn flush(&mut self) {
        self.queue.roundtrip(&mut State).unwrap();
    }

    /// To `x`, `y` of `w` × `h`.
    pub fn to(&mut self, (x, y): (u32, u32), (w, h): (u32, u32)) {
        let t = self.tick();
        self.pointer.motion_absolute(t, x, y, w, h);
        self.pointer.frame();
        self.flush();
    }

    pub fn by(&mut self, dx: f64, dy: f64) {
        let t = self.tick();
        self.pointer.motion(t, dx, dy);
        self.pointer.frame();
        self.flush();
    }

    pub fn button(&mut self, button: u32, state: wl_pointer::ButtonState) {
        let t = self.tick();
        self.pointer.button(t, button, state);
        self.pointer.frame();
        self.flush();
    }

    pub fn click(&mut self) {
        self.press(0x110);
    }

    /// An evdev button down and up.
    pub fn press(&mut self, button: u32) {
        self.button(button, wl_pointer::ButtonState::Pressed);
        self.button(button, wl_pointer::ButtonState::Released);
    }

    /// Evdev codes held down in order, then let go the other way.
    pub fn keys(&mut self, codes: &[u32]) {
        for &code in codes {
            let t = self.tick();
            self.keyboard.key(t, code, 1);
        }
        for &code in codes.iter().rev() {
            let t = self.tick();
            self.keyboard.key(t, code, 0);
        }
        self.flush();
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

macro_rules! ignore {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for State {
            fn event(_: &mut Self, _: &$t, _: <$t as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(
    WlSeat,
    WlOutput,
    ZwlrVirtualPointerManagerV1,
    ZwlrVirtualPointerV1,
    ZwpVirtualKeyboardManagerV1,
    ZwpVirtualKeyboardV1
);
