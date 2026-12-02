# subline

an opinionated, touch-first Wayland desktop, after mainline

[한국어](README.ko.md) · [Website](https://joonhoekim.github.io/subline/)

subline is a touch-first desktop environment for Linux on Wayland. The compositor, the window manager and the shell (top bar, dock, home, overview, on-screen keyboard, lock screen) are one program, with a settings app beside it. It holds firm opinions on how a screen is shared: windows live on a grid of screen-sized cells and tile the cell they are in, nothing floats, and what you did not move stays where it was. Shell gestures follow the finger one to one and can be caught again mid-animation. It is built on [Smithay](https://github.com/Smithay/smithay) (Rust).

The name comes from mainlining. Once a device runs a mainline kernel, the user experience still has gaps to fill; besides the main line, a sub line is needed.

## Devices

It is made for an 8.8-inch tablet, the Lenovo Legion Tab Y700 (5th gen, Y705). It is also used on 2-in-1s like the Surface Pro, and on desktops with a keyboard, a mouse and several monitors.

## State

A personal, experimental project: one person builds it for their own devices. The config format and the IPC change without notice.

The documentation is in Korean. The places to start:

- [Design](docs/design.md): the principles and a map of the design documents
- [Architecture](docs/architecture.md): crates, the compositor's layers, the state model
- [Testing](docs/testing.md)
- [Install](docs/install.md): Debian/Ubuntu and NixOS
- [AGENTS.md](AGENTS.md): rules for agents working in this repository

## Build

Rust 1.95 or newer. On Debian or Ubuntu:

    sudo apt install pkg-config libinput-dev libgbm-dev libegl-dev libdrm-dev libxkbcommon-dev \
        libpixman-1-dev libseat-dev libudev-dev libwayland-dev libgtk-4-dev libadwaita-1-dev
    cargo build -p subline -p subline-settings

On NixOS, build with the repository's `flake.nix` (`nix build`), or run `cargo build` inside `nix develop`. Installing it as a session and adding it to the login screen is in [Install](docs/install.md).

Tests are `cargo test --workspace`. The compositor's tests start a real `subline --headless` and drive it over IPC and as Wayland clients.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE), and [NOTICE.md](NOTICE.md) for trademarks and the projects that informed the design.
