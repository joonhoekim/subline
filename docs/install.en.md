# Install

[← Design](design.en.md)

subline hard-codes no panel, no touch device and no path, so it runs on other Linux devices too. There are two ways to install depending on the distribution, and in either one the only things built are the compositor (`subline`), the settings app (`subline-settings`) and the program that does the conversion of Japanese and Chinese (`subline-ime`). The conversion engines (mozc, librime) are the distribution's packages.

Installing and updating is `tools/session/install.sh` everywhere. The script identifies the distribution from `/etc/os-release` and follows that distribution's file (`install-debian.sh`, `install-nixos.sh`). On any other distribution it does nothing and stops.

- Both end by [restarting the live session in place](design/ipc.en.md) with the new binary.
- `install.sh --help` shows the commands for that device.
- Exit status 3 means it was installed but not fully applied (the session is still the old build, or on NixOS some units did not come up).

| | Getting the source | Install and update | Rolling back |
| --- | --- | --- | --- |
| Debian | `git pull` in the clone | The clone's `install.sh` (builds and installs) | `install.sh rollback` (the build from before the change) |
| NixOS | `nix flake update subline` in the system flake | `install.sh --flake <dir>` from the source that lock pins (`nixos-rebuild switch`) | `install.sh rollback` (the whole previous system generation) |

## Debian·Ubuntu

```sh
tools/session/install.sh            # build and install or replace, and restart the live session in place
tools/session/install.sh enable     # from the next boot, greetd instead of the current login manager (disable reverts)
```

**Install and update**

- The first install and an update are the same command. Run as your own user, it does `cargo build --release -p subline -p subline-settings -p subline-ime` and installs only what is needed with sudo. Run as root, it refuses.
- `--no-build` uses the last release build as it is, and `--no-restart` uses the new build from the next login.
- It replaces only the files that changed, and restarts the session only when the binary it runs has changed. A locked session comes up locked.
- It puts the binaries and `subline-session` in `/usr/local/bin`, and besides those the session entry, the portal configuration, PAM, and the udev rule ([Permission to read the touchpad](#permission-to-read-the-touchpad)). In `/usr/local/share/subline/ime` it puts symbolic links to the [conversion engines](#japanese-and-chinese).
- `/etc/greetd/config.toml` is written only on the first install (subline is the login screen, greetd's original is `config.toml.dist`). After that an update does not touch it even if it was edited by hand. If the repository's `greetd.toml` has changed, take it with `install.sh greeter subline`.

| What to do | Command |
| --- | --- |
| Back to before the last update | `install.sh rollback`: switches to the `*.prev` build the update left and restarts the session too. To go forward, `install.sh --no-build` |
| Change the login screen | `install.sh greeter tuigreet`, `install.sh greeter subline`. A config edited by hand is kept as `config.toml.bak.<time>` |
| Remove | `install.sh uninstall`: removes the installed files and `/var/lib/subline`, reverts the greetd config, and makes the machine boot into the login manager from before `enable` (GDM if there is no record). The greetd package, `~/.config/subline` and `~/.local/state/subline` are left |
| Test the script | `tools/session/install-selftest.sh`: runs all of the flows above from a new device, on an isolated overlay. The device's files and session stay as they are |

**What the build needs**

Rust 1.95 or newer (rustup) and:

```sh
sudo apt install pkg-config libinput-dev libgbm-dev libegl-dev libdrm-dev libxkbcommon-dev \
    libpixman-1-dev libseat-dev libudev-dev libwayland-dev libgtk-4-dev libadwaita-1-dev
```

It is the same list as `buildInputs` in `nix/package.nix`.

**What the session relies on**

The NixOS module declares the things below, but Debian has no such place, so they are installed separately. If one is installed because another package (such as GNOME) pulled it in, mark it as manually installed so that it is not removed along with that package (`apt-mark manual`).

| Package | Used for |
| --- | --- |
| `greetd` | The login screen (subline itself is the greeter). Without it the install does not start |
| `tuigreet` | The greeter to fall back to when the subline login screen does not come up |
| `polkitd`, `mate-polkit` | Asking for privileges. mate-polkit starts through XDG autostart (pulled in by the `subline-session.target` that subline starts) |
| `dbus-user-session` | The session bus |
| `network-manager` | Wi-Fi |
| `bluez` | Bluetooth |
| `pipewire`, `pipewire-pulse`, `wireplumber` | Sound. The settings app calls `pw-dump` and `wpctl` |
| `upower`, `power-profiles-daemon` | Battery, power mode |
| `rtkit` | Keeps input and frames ahead under load. Without it the session runs at the usual priority |
| `iio-sensor-proxy` | Automatic rotation |
| `accountsservice` | The user's name and picture |
| `cups`, `cups-pk-helper` | Printers ([Printers](design/printers.en.md)) |
| `xdg-desktop-portal`, `xdg-desktop-portal-gtk` | Portals for apps. `install.sh` puts subline's backend and the chooser configuration in place |
| `gnome-keyring` | The secret store |
| `xdg-user-dirs` | Where screenshots and recordings are saved |
| `xdg-utils` | Opening links from the settings app (`xdg-open`) |
| `xwayland` | X11 apps (started by xwayland-satellite) |
| `libglib2.0-bin`, `gsettings-desktop-schemas` | Telling GTK apps the accent color and the dark appearance (`gsettings`) |
| `xkb-data` | The list of keyboard layouts |
| `fonts-noto-cjk` | Hangul in the shell |
| `wf-recorder` | Screen recording. Without it the capture mode has only pictures |
| `libpulse0` | The key sound of the on-screen keyboard |

**What is built from source**

- `xdg-desktop-portal-wlr` 0.8 or newer (screenshots and screen sharing, [Portal](design/portal.en.md)): Debian 13 has 0.7.1, which has no window sharing. `tools/session/xdpw.sh` builds it from source and puts it in `/usr/local`. If the apt one is installed as well, there are two.
- `xwayland-satellite` (X11 apps): it is not in Debian 13, so it is built from source and put in `/usr/local/bin`.

Without cargo the install does not start, and anything else that is missing is reported in one line.

### Japanese and Chinese

`subline-ime` opens the engines of the packages below when it runs. Each language can be installed by itself, and a language whose engine is missing cannot be chosen. Installing a package later does not need `install.sh` to be run again.

```sh
sudo apt install mozc-server                                         # Japanese
sudo apt install librime1t64 libopencc-data rime-data-luna-pinyin    # pinyin (simplified, traditional)
sudo apt install rime-data-bopomofo rime-data-cangjie5               # bopomofo, Cangjie (on top of the above)
```

- Cantonese (jyutping) cannot be used: Debian 13 and Ubuntu 24.04 have no package of its schema.
- Input methods such as `ibus-mozc` or `ibus-rime` are not needed.
- `subline-ime --probe` converts something with each engine, and where that fails shows the reason, as JSON.

## NixOS

The repository's `flake.nix` provides the package (`packages.<system>.subline`), an overlay, a NixOS module and a development shell. It covers x86_64-linux and aarch64-linux and follows nixos-unstable (rust 1.95, edition 2024).

```nix
# inputs of flake.nix
subline = { url = "github:joonhoekim/subline"; inputs.nixpkgs.follows = "nixpkgs"; };

# system configuration
imports = [ inputs.subline.nixosModules.default ];
programs.subline = {
  enable = true;     # session entry, portals (gtk + gnome-keyring + wlr and subline's chooser), polkit agent, xwayland-satellite, wf-recorder, cups-pk-helper
  greeter = true;    # greetd's login screen is subline (turn off when using tuigreet or another)
  uwsm = false;      # a second session entry started through uwsm (subline-uwsm)
};
```

The package contains the conversion engines and dictionaries of Japanese and Chinese. To leave them out, use `programs.subline.package = inputs.subline.packages.<system>.subline.override { withEngines = false; };`. Those languages can then not be chosen.

**First time and update**

- First time: add the input and the module above to the system flake, run `nix flake lock`, then install with the same command as an update.
- Update: run `nix flake update subline` in the system flake, and call the script from the source that lock pins. The script and the build that gets installed are then the same commit.
  ```sh
  src=$(nix eval --impure --raw --expr '(builtins.getFlake "/path/to/flake").inputs.subline.outPath')
  sh "$src/tools/session/install.sh" --flake /path/to/flake   # nixos-rebuild switch --sudo, restart the session in place
  ```
- The build runs as the user and only the activation uses sudo. This is because the git credentials that fetch the input are the user's. What follows `--` goes to `nixos-rebuild`.
- Building from a working tree: leave the lock alone and call that tree's script.
  `sh ~/git/subline/tools/session/install.sh --flake DIR -- --override-input subline git+file://$HOME/git/subline`.
  `git+file` takes only the files git tracks (modified ones are taken without committing). A new file gets in only after `git add -N`. `path:` copies even `target/` into the store, so it is not used.

**Rolling back and options**

- `rollback` is `nixos-rebuild switch --rollback`, so the whole system generation goes back. The lock stays as it is, so the next switch installs the new subline again. To stay, revert the lock change in the system flake.
- The login screen, the login manager and removal are options of the module. The `greeter`, `enable` and `uninstall` commands tell which option to change and stop.

**Login screen**

- A switch does not restart greetd, so greetd keeps using the command it had when it started. That is why the `greeter` command uses the path of the current system (`/run/current-system/sw/bin/subline`) and not this build. After logging out, the next login screen and session are the new build.
- `greeter` turns off greetd's text greeter configuration and sets the greeter user's home to `/var/lib/greeter`. The last user and session and the display placement are kept there, and in nixpkgs' default `/var/empty` that fails silently.
- The session entry is the package's `share/wayland-sessions/subline.desktop`. Other login screens read it too.
- When started through uwsm, subline recognizes it and leaves passing on the environment to `uwsm finalize`. If another session manager has already done all of it, use `subline --drm --no-session-env` ([Session](design/session.en.md)).

**Build and tests**

- Smithay is a git dependency (the fork's `subline` branch, [The Smithay fork](smithay-fork.en.md)), so `outputHashes` in `nix/package.nix` holds the hash of that revision. When the Smithay revision in `Cargo.lock` is raised, the hash must change too: change it to `lib.fakeHash`, try a build, and put in the value nix reports.
- `nix flake check` builds the package and runs the tests of every crate except the compositor, the settings app and the check tool. The compositor's headless tests need a D-Bus daemon and sockets, and the settings app needs GTK, so they are not run in the nix build. The tests of `subline-ime` run with the real engines that go into the package.
- `nix develop` is a shell with the same libraries and `LD_LIBRARY_PATH` (EGL, wayland, xkbcommon). Inside it, `cargo build -p subline -p subline-settings -p subline-ime`. A `subline-ime` built this way is told the directory with the engines in `SUBLINE_IME_DATA`: `tools/dev/ime-data.sh` builds and prints it.

## The same everywhere

- `sl` is short for `subline`. Run `sl msg help` to list the IPC commands. The Debian installer leaves an existing `/usr/local/bin/sl` alone.
- Data is found by the XDG rules: apps, icons, sounds and the session list from `$XDG_DATA_DIRS`, the user list from NSS, time zones from `$TZDIR`.
- The terminal is `$TERMINAL` → `xdg-terminal-exec` → an installed known terminal ([Keyboard and shortcuts](design/keys.en.md)).
- Outside tools are found in PATH, and when one is missing only its feature is missing: xwayland-satellite (X11 apps), wf-recorder (screen recording), iio-sensor-proxy (automatic rotation), pw-play (sound), wpctl (volume), gsettings (accent color for apps).
- The accelerometer of iio-sensor-proxy is claimed only while the screen is on and not locked.
- The key sound of the on-screen keyboard opens `libpulse-simple.so.0` at run time and connects to the sound server (pipewire-pulse under PipeWire). Without it only the key sound is missing.
- The events of the calendar tab are only read, from the vdir in `$XDG_DATA_HOME/calendars`: one directory is one calendar, and `*.ics` files are the events. Google and CalDAV calendars are synchronized into it with [vdirsyncer](https://github.com/pimutils/vdirsyncer) (`type = "filesystem"`, `path = "~/.local/share/calendars/"`, `fileext = ".ics"`, name and color with `metasync = ["color", "displayname"]`). khal uses the same layout. Without the directory it is a calendar with no events.
- For remote access, [wayvnc](https://github.com/any1/wayvnc) is started inside the session. subline neither installs nor starts wayvnc, and authentication and encryption are wayvnc's configuration ([Remote access](design/remote.en.md)).

## Permission to read the touchpad

`touchpad.edge_continue` (scrolling that continues at the edge) reads the touchpad's event node directly ([Input ownership](design/input.en.md)). The permission is given with udev's `uaccess`: `71-subline-touchpad.rules` lets the user at the seat read only the touchpad (not the keyboard).

- The NixOS module installs that rule. After a switch, a touchpad that was already connected gets it only after it is reconnected or the machine is restarted.
- On Debian, `install.sh` installs it in `/etc/udev/rules.d/`, and when the rule has changed it makes udev read it again and rescans only the touchpads. `uninstall` removes the rule and does the same to take the permission back.
- Whether it can be read is seen in `contacts` of `subline msg inputs`, after turning the setting on.
