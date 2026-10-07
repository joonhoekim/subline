use smithay::reexports::wayland_server::Display;

fn main() {
    let display: Display<()> = Display::new().expect("wayland display");
    drop(display);
}
