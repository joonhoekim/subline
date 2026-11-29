# License and notices

## License

subline is free software under the GNU General Public License, version 3 or (at your option) any later version (GPL-3.0-or-later). The full text is in [LICENSE](LICENSE). The documentation and the website in this repository are under the same license.

## Trademarks

Lenovo and Legion are trademarks of Lenovo. Microsoft and Surface are trademarks of the Microsoft group of companies. Other product and company names are trademarks of their owners. They are used only to name the hardware subline runs on; subline is not affiliated with or endorsed by any of them.

## Built on

- [Smithay](https://github.com/Smithay/smithay) (MIT): the compositor library subline is built on, through a fork with a few changes ([docs/smithay-fork.md](docs/smithay-fork.md)).
- The other Rust dependencies and their licenses are listed in `Cargo.lock`; `cargo license` or a similar tool prints them.
- The website is built with open-source packages; their license texts are in `third-party-licenses.txt` on the site.

## Derived material

- `crates/compositor/tests/shaders/crt.frag` is derived from Maxim Samoliuk's Hyprland screen shader (MIT).
- `crates/hangul/tests/libhangul-vectors.jsonl` holds test vectors produced by running [libhangul](https://github.com/libhangul/libhangul) (LGPL-2.1) with `tools/hangul-vectors/`; the Hangul automaton is checked against them.

## Projects that informed the design

subline's design looked at these projects for ideas and for how others solved the same problems. Little was taken over as is, and what was has been changed to fit.

| Project | License | What it informed |
| --- | --- | --- |
| [niri](https://github.com/YaLTeR/niri) | GPL-3.0-or-later | finger-following gestures and spring animation, the overview, a JSON IPC, headless tests |
| [cosmic-comp](https://github.com/pop-os/cosmic-comp) | GPL-3.0-only | touch and gestures, tiling, session handling on Smithay |
| [Pinnacle](https://github.com/pinnacle-comp/pinnacle) | GPL-3.0-or-later | configuration and scripting on Smithay |
| [phoc](https://gitlab.gnome.org/World/Phosh/phoc) | GPL-3.0-or-later | a mobile, touch-first compositor: edge gestures, working with an on-screen keyboard |
| [squeekboard](https://gitlab.gnome.org/World/Phosh/squeekboard) | GPL-3.0-or-later | on-screen keyboard layouts, input-method and text-input |
| [libhangul](https://github.com/libhangul/libhangul) | LGPL-2.1 | the two-set Hangul automaton, as a reference and as test vectors |
| [xwayland-satellite](https://github.com/Supreeeme/xwayland-satellite) | MPL-2.0 | running X11 apps outside the compositor |
| [DankMaterialShell](https://github.com/AvengeMedia/DankMaterialShell) | MIT | how a desktop shell reads and writes system settings |
| [Hyprland](https://github.com/hyprwm/Hyprland) | BSD-3-Clause | the screen shader convention (uniform names) that subline's screen shaders accept |
| [wayland-protocols](https://gitlab.freedesktop.org/wayland/wayland-protocols) | MIT | the protocol texts |
