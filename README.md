<p align="center"><img src="tools/icons/subline.svg" width="112" alt=""></p>

# subline

an opinionated, touch-first Wayland desktop, after mainline

[한국어](README.ko.md) · [Website](https://joonhoekim.github.io/subline/)

subline is a desktop for Linux tablets and 2-in-1s. Windows tile a grid of screen-sized cells, and every shell gesture follows your finger. The compositor, the window manager and the shell are one program, built on [Smithay](https://github.com/Smithay/smithay) (Rust).

## What it is like

<p align="center"><img src="docs/figures/grid.svg" width="30%" alt="A 3×3 grid of cells; the middle one, on screen, is split into two tiles."> <img src="docs/figures/swipe.svg" width="30%" alt="Three fingers drag the next cell in from the right."> <img src="docs/figures/one-program.en.svg" width="30%" alt="Shell, window manager and compositor stacked in one program, with the settings app beside it."></p>

- **Windows on a grid.** The screen is one cell of a grid, 3×3 by default. A new window splits the cell you are in; nothing floats, and the other cells stay as they were. [Why a grid](docs/design/why-grid.en.md)
- **Gestures that follow the finger.** Three fingers pull the next cell in one to one; let go halfway and it springs back, so a glance costs nothing. Four fingers zoom out to the overview. Frequent actions start where the thumbs reach while both hands hold the device. [Gestures](docs/design/gestures.en.md)
- **One program.** Top bar, dock, home, overview, on-screen keyboard (with Hangul), lock screen and notifications are drawn by the compositor itself, so they share one gesture recognizer. A settings app sits beside it, and every action is also a key binding and an IPC command (`subline msg`).

The principles behind these, and what decides when they conflict, are in [Design](docs/design.en.md).

## Why it exists

It began with an 8.8-inch Android tablet brought up on a mainline Linux kernel. Hyprland, GNOME and KDE are fine desktops, but in two hands none felt as easy as iPadOS or Android, and copying a mobile OS would not suit Linux apps, which keep running and want a window manager more than a split view. A grid that starts in the middle grew from there into a desktop of its own: besides the main line, a sub line. The story is in [Story](docs/story.en.md). On macOS, the same grid of cells comes as [rift-grid](https://github.com/joonhoekim/rift-grid), a fork of rift.

## Status

A personal, experimental project. The config format and the IPC change without notice, and the documentation is written in Korean, with an English translation beside each document (`x.md` and `x.en.md`). The places to start:

- [Install](docs/install.en.md): Debian/Ubuntu and NixOS
- [Design](docs/design.en.md): the principles and a map of the design documents
- [Architecture](docs/architecture.en.md): crates, the compositor's layers, the state model
- [Testing](docs/testing.en.md): what to check a change with
- [AGENTS.md](AGENTS.md): rules for agents working in this repository

## Build

Rust 1.95 or newer. On Debian or Ubuntu:

    sudo apt install pkg-config libinput-dev libgbm-dev libegl-dev libdrm-dev libxkbcommon-dev \
        libpixman-1-dev libseat-dev libudev-dev libwayland-dev libgtk-4-dev libadwaita-1-dev
    cargo build -p subline -p subline-settings

On NixOS, build with the repository's `flake.nix` (`nix build`), or run `cargo build` inside `nix develop`. Installing it as a session and adding it to the login screen is in [Install](docs/install.en.md).

Tests are `cargo test --workspace`. The compositor's tests start a real `subline --headless` and drive it over IPC and as Wayland clients.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE), and [NOTICE.md](NOTICE.md) for trademarks and the projects that informed the design.
