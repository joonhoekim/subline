# Testing and verification

[← Design](design.en.md) · [Code structure](architecture.en.md)

This document states what to check a change with, and how to use those tools. The goal is to check every behavior without looking at it. The layers get closer to the real thing, and slower, going down. What cannot be checked yet is in [What cannot be checked yet](#what-cannot-be-checked-yet), together with a plan.

## Layers

| Layer | With what | Where | What it checks |
| --- | --- | --- | --- |
| Unit | `cargo test -p subline-<crate>`, the `#[cfg(test)]` of the compositor's modules | Anywhere | The calculations of the crates that do not depend on Smithay (calendar, check, color, config, countdown, cursor, desktop, geom, gesture, grid, hangul, hanja, i18n, ime, ipc, languages, layout, look, motion, osk-layout, power, services, sysinfo, tutorial, the pure part of settings) |
| headless | `cargo test -p subline` | Anywhere | Drives a real `subline --headless` over IPC and as Wayland clients. It draws with pixman, so the drawing path is covered too, and because it is a debug build `verify_invariants` runs |
| GPU headless | `SUBLINE_TEST_GPU=1 cargo nextest run -p subline` | Where there is a render node | GLES drawing, dmabuf, screen shaders, the rotation animation, damage tracking ([GPU headless](#gpu-headless)) |
| Portal end to end | `SUBLINE_TEST_XDPW=<xdpw binary> cargo test -p subline --test portal xdpw` | Where the session's PipeWire is | xdg-desktop-portal-wlr attaches to headless and produces the PipeWire video of the chosen window |
| Scene comparison | `tools/scenes.sh` | Two builds on the same machine | The pixels of a fixed set of scenes ([Scene comparison](#scene-comparison)) |
| Performance baseline | `tools/bench.sh` | The machine the baseline was made on | Frame cost, CPU time and memory per scenario ([Performance baseline](#performance-baseline)) |
| DRM (vkms) | `tools/drm-check.sh` | A kernel with vkms, beside the session | The real udev backend: KMS, hotplug, pageflip, DPMS, libinput, rotation, screencopy, lock, restart ([DRM check](#drm-check)) |
| VM | `tools/vm.sh` | Where nix and `/dev/kvm` are | NixOS in a window with the working tree's build as its login session: real KMS, libinput, logind, PAM and login screen, by hand ([VM](#a-vm-in-a-window-toolsvmsh)) |
| Real device, quiet stage | `tools/device-check.sh` | The device's live session | Read only: IPC, displays, input devices, screenshots, real clients, logs, CPU at rest ([Real device check](#real-device-check)) |
| Real device, driving stage | `tools/device-check.sh --intrusive` | The device's live session | uinput touch and keys, rotation, turning the screen off, switching VTs, lock, real apps |

## Stages

The workspace's tests (unit, headless) run in three stages. The stages choose which tests look at which paths; the other tools to run are in [What to run for what you changed](#what-to-run-for-what-you-changed).

| Stage | Command | What it runs |
| --- | --- | --- |
| While changing | `just check [REV]` | `cargo fmt --all --check`, clippy on the changed crates (any warning fails), the tests `just test-changed` chooses |
| The tests of the change | `just test-changed [REV]` | [The tests the changed paths choose](#the-tests-the-changed-paths-choose) |
| Before a commit | `just test` | Every crate's tests with [cargo nextest](#cargo-nextest), and the doc tests |

What has only passed `just test-changed` is not committed. `just test` catches the relations the table does not know.

### The tests the changed paths choose

`tools/test-changed.py` chooses from the working tree and the index against REV (`HEAD` by default), and the files git does not know yet. `tools/test-changed.py explain [REV]` shows what each path chose.

- A crate's path is chosen by cargo's dependencies: the tests of that crate and of the crates that depend on it.
- The compositor's integration tests are chosen by the rows of `tools/test-changed.toml`. The test files of the rows the path is in run, and the compositor's unit tests. When another crate's path is in a row too, only that row's tests run in the compositor.
- A compositor path in no row (a broad module such as `state.rs`, `tests/common/`) runs all of the compositor's tests. Changing a test file runs that file.
- A path outside the crates runs nothing if it is in the table's `nothing` (documents, device tools), and runs everything if it is in `everything` (`Cargo.lock`, the flake, the nextest settings) or not in the table.
- `tests/changed.rs` keeps the table from going stale: the table's test names and paths exist, and every test file is in a row or in `broad` (those that run only with everything). A new test file goes into the table.

### cargo nextest

`just test` and `just test-changed` start one process per test with [cargo nextest](https://nexte.st) and spread every crate's tests over the machine at once. The settings are `.config/nextest.toml`. `cargo test` runs the same tests too.

- Tests do not share a process's state. Temporary files and folders have the pid in their names.
- The DRM tests use one card, so they run one at a time in the test group `drm`.
- The longest tests and the GPU tests are in the test group `heavy`. They start first so they do not hold up the end of the run, and at most four run at once so the other tests still have the machine.
- A test that hangs is reported as slow every minute and ended after five.
- nextest does not run doc tests. `just test` runs them separately with `cargo test --workspace --doc`.

## What to run for what you changed

What to run in addition to the [stages](#stages)' tests.

| What changed | What to run |
| --- | --- |
| Drawing (GLES, dmabuf, shaders, rotation) | `SUBLINE_TEST_GPU=1 cargo nextest run -p subline` |
| A refactor of drawing or of a shell screen | `tools/scenes.sh --against <revision>`, zero difference |
| Drawing, frames, shell screens, data providers, IPC | `tools/bench.sh --only <what you changed>` |
| The udev backend, applying outputs, frame pacing, rotation, screenshots and screencopy, input device mapping, the input path | `tools/drm-check.sh` |
| A new image on the device | The steps in [After installing](#after-installing) |
| `tools/session/install*.sh` | [Testing the install scripts](#testing-the-install-scripts) |
| The injector | `tools/check/inject-selftest.sh` ([Injector](#injector)) |
| An action or a gesture | `crates/tutorial/steps.toml` and [Tests of the tour](#tests-of-the-tour) |

## Headless tests

`crates/compositor/tests/*.rs` are the tests, and the helpers live in `tests/common/`, once.

### How headless tests give the same result

A failure can be trusted only if the result does not change with the machine and how busy it is. When a test fails, find the cause (does it wait for time, is something of the machine being drawn) before running it again.

**Nothing of the machine is drawn.** The compositor under test (the environment of `common::isolated`):

- The clock is fixed at one moment with `SUBLINE_CLOCK` (Unix seconds) and `TZ=UTC`. `/sys` and `/proc` are read from a small, unchanging file tree at `SUBLINE_SYSINFO_ROOT`.
- Apps: 34 apps without icons in the test's `XDG_DATA_HOME` and `XDG_DATA_DIRS`. With 34, two are left on the last row of a portrait screen and its middle is empty, and the tests tap there as an empty spot. Only the icon theme is the machine's own.
- Services: headless does not start the D-Bus services or `wpctl`. A test that starts them (`tests/control.rs`) attaches, with `--system-services`, to a fake NetworkManager and BlueZ on its own bus (without `DBUS_SYSTEM_BUS_ADDRESS` they do not start). `SUBLINE_WPCTL=false`, `SUBLINE_PW_DUMP=false`, `SUBLINE_RFKILL`, an empty `SUBLINE_RECORDER` and `SUBLINE_SOUND_CMD` keep it away from the machine's sound, radios and recording. Sound effects are checked through the `feedback` event.
- Config: `common::BASE` is laid underneath. These are old values that keep tests with fixed pictures and positions from breaking every time a default changes, and when a test writes the same key the test's value wins. `SUBLINE_TEST_SET=section.key=value,…` runs the whole test suite with just one setting changed.
- The calendar reads only the test's `calendars` (`common::calendar::sample`). There is no libinput, so the compositor takes it that there is no physical keyboard (`--physical-keyboard`).

**Tests wait for what happened, not for time.** A busy machine can only get slower.

- Drawn: a test client says it has drawn only when the answer to `wl_display.sync` after the commit has arrived (`Synced`). A screenshot taken after that shows that buffer. `TestWindow::caught_up()` waits until every configure that was sent has been heard and the last one has been drawn.
- Long press: it presses until `long_presses_waiting` in the state becomes 0 (`Compositor::wait_held()`).
- Config: until `settings_reads` in the state increases (`Compositor::configure()`).
- Frames: it measures the time a fixed number took, not the number in a fixed time. The only thing compared with time is an upper bound (not faster than the refresh rate).
- IPC queries (state, outputs, perf status) do not cause a redraw. That is why "the other display stays still" can be checked.
- Keys: a key that is pressed and released is sent in one go with `Request::KeyTap`. Sent separately, the shell's key repeat can come in between. Only keys that are held down (Shift, Mod) use `Request::Key`.
- Moving pictures: not just the first frame, but every picture taken while it moves (`animating`) is checked to be between the starting position and the resting position. A picture taken late only weakens the test, it does not fail it.
- Fake services: before moving the state, wait until that call has arrived (`system.calls()`). A call that arrives late overwrites the state that was moved.
- The remaining `sleep`s only check that "nothing happens in the meantime". On a slow machine they simply pass.

These principles are verified by running the whole test suite dozens of times in a row beside a busy loop and another build. A test skipped because its environment is missing writes `<test>: skipped, <what is missing>` straight to stderr with `common::skipped` (libtest hides the output of tests that pass).

### What headless imitates

- Displays: `--headless=WxH[@scale],…` (the first is the main display), IPC `output-add`, `output-add-twin`, `output-remove`. It offers a few modes for mode switching, and the EDID follows the order of plugging in, so a monitor plugged in again is the same monitor. The physical size is taken to be the Y705 panel's, so touches recorded on the device fit as they are. vblank is a timer set to the period.
- Input: `replay` (a recorded trace), `pointer-motion`, `pointer-button`, `pointer-axis`, `key`, `device-key` (evdev codes: volume, brightness, microphone, media, power), and the check hooks below.
- The state is read with IPC `state` and asserted on. The source for the fields is `subline msg help` and `crates/ipc`.

### Check hooks

These are IPC requests that take the paths only a device has, without the hardware. The source for the list is `subline msg help`.

- `sensor <normal|left-up|bottom-up|right-up>`: the accelerometer's orientation. While the sensor is followed (`auto_rotate` in the state) the built-in panel turns. `rotation-lock`.
- `light <lux>` (illuminance), `backlight [value]` (read it or set it directly, also below the floor and to 0), `keyboard-backlight [value]`, `switch lid|tablet-mode on|off`, `screen on|off` (the power key's screen off).
- `touchpad {gesture, time_us}`: one touchpad gesture. `pad-scroll`, `pad-contacts` (headless only, the fingers' positions in mm): these take the edge continue path without a touchpad.
- `pen …`, `pen-tablet on|off`: a fake pen.
- `candidates` (headless only): shows candidates without a conversion engine. `{"strip": true}` keeps the strip's room over the on-screen keyboard, and `{"show": {"given": …, "language": "ja"}}` shows what an engine would give (`subline_ime::Candidates`, or `null` to take them away) with that language's shapes of Chinese characters. What is shown, and what the shell would ask the engine for, is in `candidates` of `state`.
- `power` (headless only): advancing the policy clock, imitating logind (`prepare-for-sleep`, `session-lock`, `session-unlock`), the charger, unlocking and breaking the built-in lock. Headless does not call PAM: `SUBLINE_TEST_PASSWORD` is the password (without it everything is wrong), and with `SUBLINE_TEST_CHECK_DIES` the checking thread dies without answering (it must end as wrong).
- `inputs` (devices and the display each one reaches), `home-apps`, `home-menu`, `home-buttons`, `home-found` (the positions of things to press), `close-window`, `focus-window` (only windows the check opened).
- The event `feedback {kind: sound|haptic, name, on}`: the sound effect and the haptic that are due. It checks the effects without sound.
- `idle_ms`, `screen_off`, `rotation_lock` in the state.

### Tests that leave pictures

With `SUBLINE_CHECK_SHOTS=<folder>` they leave pictures. This is for looks the developer checks by eye.

- `cargo test -p subline --test control`: the control center.
- `cargo test -p subline --test calendar -- --ignored`: the test calendar in ko and en.
- `cargo test -p subline --test text_size -- --ignored`: every shell screen at text sizes 1.0, 1.5 and 1.6, in portrait and landscape.

### Headless by hand: `tools/try.sh`

To look at how something appears or to type keys into it, use this instead of an ad hoc script. `start [WxH]` clears `SUBLINE_SOCKET` and `WAYLAND_DISPLAY` and starts headless in its own runtime, config and state directories, and the other subcommands address that socket by name: `key` (a key name, characters to type, a combination such as `ctrl+v`), `copy`, `msg`, `shot [file] [x,y,w,h]`, `run` (an app on a separate D-Bus), `env`, `log`, `stop`. The apps and icons are this machine's. The engines of Japanese and Chinese are used once [`tools/dev/ime-data.sh`](#tests-of-the-conversion-engines) has been run, or with `SUBLINE_IME_DATA` set.

If the environment has a live session's `SUBLINE_SOCKET`, a bare `subline msg` attaches to that session. For headless, use `try.sh msg`.

### A VM in a window: `tools/vm.sh`

For using a build by hand without restarting the session in use. NixOS in a QEMU window ([`nix/vm.nix`](../nix/vm.nix)) logs straight into the working tree's subline.

```sh
tools/vm.sh                       # build and start; one that runs restarts in place into the new build
tools/vm.sh --release --no-build  # the release build, the last one as it is
tools/vm.sh msg state             # subline msg inside it; there are ssh, shot and key too
tools/vm.sh stop                  # shut down; reset also deletes the disk (settings and home)
tools/vm.sh drm-check             # the DRM check in a VM without a window
```

- The first time downloads about 650 MB to make the VM. After that it is up some 20 seconds after the cargo build. The build is always done in the nix dev shell.
- While the pointer is over the window, keys go to the VM, Super included; off it they come back. Touch is passed on too, but a gesture that starts at the edge of the screen is taken by the session outside first. The VM's resolution follows the window's size.
- The user is `dev` and so is the password (for the lock screen). Where the host is NixOS, its apps are in home too. Settings and logins are the VM's own.
- ssh is reachable only on this computer's 127.0.0.1, with a key made for it.
- Its disk, key and logs are in `$XDG_STATE_HOME/subline/vm`, so they stay when `target` is deleted. Several checkouts share the one VM.
- Not there: sound, sensors, battery, backlight, pen. Frame pacing and latency also differ from the device, so the last look at how it feels is [on the device](#putting-a-build-into-my-session-without-installing).
- With its window on a screen without a GPU (a software renderer), QEMU may crash.

## GPU headless

`subline --headless[=…] --gpu[=/dev/dri/renderDN]` puts a GLES renderbuffer per display on a render node (the first `renderD*` by default) and draws with the same GPU stages as the device (shell elements, the rotation animation, screen shaders). A render node needs neither DRM master nor a seat, so it runs beside the session.

- The renderbuffer is the panel's pixels as they are, drawn with the output's rotation applied (the shape the CRTC reads).
- linux-dmabuf is offered on that node, so apps that draw with the GPU hand over buffers as on the device. The tests' `DmabufWindow` hands over a GBM buffer.
- In `perf`, render is the time spent issuing GL calls and submit is the time spent waiting for the GPU fence.
- IPC `screenshot` is the frame before the shader, drawn anew, and `--shown` is what the display's buffer holds now (the result of drawing over it per damage, after the shader). The two must be the same for damage tracking to be right ([Screen capture](design/capture.en.md)).

`tests/gpu.rs` checks that the GPU's and pixman's pictures are the same (99.5% within 3 per channel), dmabuf windows, where the shader sits, damage tracking (the buffer equals a newly drawn frame), and rotation. Without a render node it is skipped.

pixman truncates colors and the GPU rounds them, so the same color can differ by one step. Tests that compare pixels as they are allow that much.

## DRM check

`tools/drm-check.sh` starts a second `subline --drm` on a vkms virtual card and a separate seat (`seat-subline-check`), and goes through real KMS, hotplug, pageflip and libinput. It does not touch the session in use (seat0, the panel's card), its input or its sensors, and it makes no sound or vibration, so it can be run at any time and does not call the developer. It takes about 2 minutes. Run it after changing the kernel too. Where sudo is not to be had, or this computer's udev is to be left alone, `tools/vm.sh drm-check` runs it in a VM; the report is in `target/vm-check/share/out`. In the VM the vblank test may count too few frames while the computer is busy.

```sh
tools/drm-check.sh                # set up, test, clean up, report
tools/drm-check.sh --no-live      # without the whole driving stage
tools/drm-check.sh -- uinput      # a cargo test filter
tools/drm-check.sh setup          # only the card and the rules (to start it by hand), teardown removes them
```

- Setup: it puts udev rules, and a rule that gives the card and `/dev/uinput` to the user while it runs, in `/run/udev/rules.d` (this works on NixOS too). In the vkms configfs it makes a card with three CRTCs and three connectors: Virtual-1 is the built-in panel, and Virtual-2 and 3 are monitors that start unplugged and that the tests plug in without sudo. If the card is not on that seat, nothing is started.
- Starting: it opens the nodes directly with `LIBSEAT_BACKEND=noop`. The runtime directory, `HOME` and the session bus are the test's, the real accelerometer is not taken (`SUBLINE_ACCELEROMETER=off`), and the orientation is fed in with IPC `sensor`. `tests/drm.rs` is skipped without `SUBLINE_DRM_CHECK_CARD`.
- The kernel-side check is `sudo -n cat /sys/kernel/debug/dri/N/state`. If sudo does not work, only that is left out and reported.
- Results: `~/subline-checks/<time>-drm/report.md` (ok/FAILED and the measured values per test), `shots/`, `logs/` of the tests that failed, `live/report.md`.

| Test | Passes when |
| --- | --- |
| card and seat | Virtual-1 comes up as the built-in and main display. Nobody else has opened the card, and subline has not opened another card or seat0's input |
| vblank | Even a window with nothing new gets 90 to 130 frame callbacks in 2 seconds. With a GL window (`es2gears_wayland`), more than 110 flips in 2 seconds per output, and an interval (between kernel vblank times) is almost never under 8.4 ms or over 33.4 ms |
| gamma | Night light and the white point go to GAMMA_LUT, and grayscale goes through the shader. A gamma-control client's ramp becomes the LUT and a second client gets `failed` |
| hotplug | The monitor is to the right of the panel; when it is unplugged its grid comes to the panel and waits, and when it is plugged in again it gets the grid back. With three, three CRTCs |
| mirror | A mirror has no position and shows the same picture (mean difference under 4), and when only the monitor is left it draws the shell |
| modes | The KMS mode and the screenshot size; the same mode after replugging and in a new session |
| dpms | When off, the CRTC is off and there are 0 to 1 frames; when on, it draws again |
| readback | The IPC screenshot, the shell's screenshot and grim differ by a mean of 8 or less |
| sensor | The panel turns and the animation ends without errors, and the screenshots are the same at the upright size. The KMS mode stays as it was |
| tablet-mode | It notices a uinput switch that appears already on and follows the sensor. When off, the panel returns to its default orientation and does not turn |
| uinput | The check seat's touchscreen and keyboard are placed on the panel, an edge drag opens the panel, and typed characters go into the home search |
| pen | Every sample of the uinput pen is seen by a tablet-v2 window. It fails if p90 exceeds five frames |
| usb touch | It is placed on the display of `[touch] output`, and an edge there opens the panel |
| lock | It locks, the lock surface is drawn, and it unlocks |
| restart | The PID is the same, the panel comes back on, and the number of descriptors holding the card is the same as before. Frame callbacks and the notification name come back |
| live | The whole driving stage (`--isolated`, without vt, journal and traces) passes |

What depends on the machine: a remapper that grabs every keyboard also grabs the check seat's keyboard ([the remapper pitfall](#injector)). The `media` step of live needs mpv-mpris. On a machine where no GPU draws for vkms (llvmpipe), `idle-perf` and `perf` are skipped.

## Real device check

`tools/device-check.sh` builds `subline-check` (`crates/check`, not part of the package) and runs `subline-check live`. The socket is `$SUBLINE_SOCKET`, or else the newest `subline.*.sock` in `$XDG_RUNTIME_DIR`, and `WAYLAND_DISPLAY` and the pid are taken from its name. An agent connected over SSH uses it as it is.

```sh
tools/device-check.sh                                   # the quiet stage only
tools/device-check.sh --intrusive                       # through the driving stage, right away
tools/device-check.sh --intrusive --only home,rotation
tools/device-check.sh --intrusive --skip vt,lock
```

Results go to `~/subline-checks/<time>/`: `report.md`, `report.json`, screenshots per step, traces of the gestures that were injected (inject them again with `subline msg replay`), the JSON of the state and perf, `journal.txt`. An agent reads `report.md` and looks at the screenshots of the rows that failed. It asks the developer only what even the screenshots cannot tell. If anything failed, the exit status is 1.

### Quiet stage

It can be run at any time. The only things it changes are perf instrumentation turned on for a moment and a clipboard round trip (it puts the original clipboard contents back).

| Check | Passes when |
| --- | --- |
| version | The schema matches and the globals desktop clients rely on (session-lock, screencopy, idle-notify, foreign-toplevel, data-control, layer-shell, input-method) are there |
| state, outputs | Information. The mode and refresh rate of each display that is on |
| inputs | Every touchscreen reaches some display, and the built-in display is among them |
| screenshots | For each display, the size of the mode (swapped if rotated) and not a single color |
| grim | `grim -o` has the same size as the IPC screenshot and differs by a mean of 8 or less per channel |
| toplevels | There are as many foreign-toplevels as windows in the grids |
| swayidle | `swayidle -w timeout 3600 true` stays alive for 2 seconds |
| clipboard | wl-paste reads back exactly what wl-copy put in |
| session | `subline-session.target` and `graphical-session.target` are active and no autostart unit has failed |
| journal | The session log has no ERROR and no panic (only after the last `restarted`) |
| idle-perf | CPU at 5% or less over 10 seconds, and 30 frames or fewer when there is no window to draw. If the user touched the device meanwhile, information only |

### Driving stage

It runs as soon as it is called: it does not wait for the user to take their hands off the device. The gate (`gate`) only checks whether the check hooks are there. A locked session is unlocked through logind (`loginctl unlock-session`) and locked again at the end. logind cannot unlock an outside lock client (`lock.command`), so the gate closes. Touches and keys go in through the [injector](#injector), and each step is verified through the IPC state and events (`edge-ended`, `window-opened`) and leaves a screenshot.

| Step | What it does → what it checks |
| --- | --- |
| prepare | Closes open panels, switches to English input, turns on a screen that is off → fails if it cannot |
| inject | A uinput touchscreen and keyboard → libinput sees them and they reach the built-in display |
| home, overview, dock | Bottom edge 70, 40 and 15 mm → home (`edge-ended bottom home`), overview, dock |
| search | c a l c → the home icons become fewer, and a tap on an empty spot shows them all again |
| launch | Taps GNOME Calculator (or Clocks, Characters, Fonts if it is missing) → a new window, the cell view |
| mpv, media | `mpv --fs av://lavfi:testsrc`, F11 three times → fullscreen and tile alternate, and the media tab follows mpv |
| swipe | Three fingers left, then right → focus goes and comes back |
| panel, control-center | Drags from the middle and the right of the top edge, flipping through tabs → notifications → calendar → system, opening and closing |
| pinch | Four fingers pinching in → overview |
| long-press | The middle for 0.8 seconds → a screenshot only |
| traces | Recorded edge traces → home, dock. Traces are in fractions of the panel, so only when a portrait panel is in its default orientation |
| rotation | Turns with `sensor` and drags from the turned top edge → the output turns and touches in turned coordinates open the panel. Skipped under rotation lock |
| screen-power | Off for 2 seconds, then on → 0 to 1 frames while off |
| vt | Another VT for 2 seconds with `sudo chvt` → 0 to 1 frames while away, and it draws again on return |
| lock | The action `lock`, unlocking through logind, then `subline-check lock` → it locks with the built-in lock and unlocks. During a client lock, IPC shell actions are refused |
| perf | Slow frames are 5% or less. It also records the frames that went onto a plane |
| restore, relock | Back to the initial windows, view, panels, Hangul/English, screen and lock → the same as at the start. If `session.json` differs, it is recorded |

- VT switching is done only in the device's session: switching VTs under a test compositor takes away the screen in use. The perf criterion is also judged only in the device's session.
- mpv is told which output method to use. Left to itself, when the GPU does not work it falls back to the drm context and tries to take the panel directly.
- Off the device, run it against headless with `--via replay`. The same traces go in through IPC `replay` and the keys through IPC `key`, and only uinput is left out:

```sh
rt=$(mktemp -d); export XDG_RUNTIME_DIR=$rt XDG_CONFIG_HOME=$rt XDG_STATE_HOME=$rt
dbus-run-session -- sh -c 'subline --headless=1904x3040@2 --touch-rotation=0 --notifications --physical-keyboard & sleep 2;
  subline-check live --intrusive --via replay --skip vt --out /tmp/drive'
```

### Injector

`subline-check inject` creates a multitouch touchscreen (MT B, 10 slots, `INPUT_PROP_DIRECT`, the axes copied from the device's panel) and a keyboard through `/dev/uinput`. They are not USB, so subline places them on the built-in display as if they were the panel's.

- What it injects: recorded traces, synthesized gestures (written in fractions of the screen and in mm, and turned back by the rotation), key combinations, characters. `serve` answers each JSON line on standard input with `ok` and creates the devices only once.
- While a uinput keyboard exists, subline takes it that a physical keyboard is attached.
- Permissions: `tools/check/install.sh` installs a udev rule that lets the `input` group write to `/dev/uinput`. A group that already reads every key becomes able to inject them too. Without the rule it is started with `sudo -n`. On NixOS the rule is placed in `/run/udev/rules.d` and lasts until the next boot.
- Isolation: devices made with `--isolated` are put on `ID_SEAT=seat-subline-check` by the rule, so the session on seat0 does not open them. Adding `--usb` attaches `ID_BUS=usb`, so they are placed on `[touch] output` like a USB touch monitor. `subline-check live --isolated` puts the driving stage on the check seat.
- Self-test: `tools/check/inject-selftest.sh` creates isolated devices, confirms that the live subline has not opened them (it stops if it has), and then checks with `libinput debug-events` the position of a tap, the length of a trace (within 5%) and the order of keys.
- The remapper pitfall: kanata and keyd, which grab every keyboard (EVIOCGRAB), also grab the isolated keyboard and emit its keys again on seat0. Exclude `subline-check isolated keyboard` and `… usb keyboard` (`5355:0001`) in their config (kanata `linux-dev-names-exclude`, keyd `-5355:0001`). If this is left out, only the keys fail to arrive, and the self-test and the DRM check fail. If its keyboard has been grabbed (EBUSY), the injector does not type and stops with "held by another program": the keys do not leak into the session in use.

## Installing and restarting

### After installing

These are the steps after an agent has replaced the binary on the device.

1. `tools/session/install.sh` builds in release, replaces the binary, and right away [restarts the live session in place](#restart-in-place). A locked session comes up locked. Check that the last line is "runs the installed binary". If it went wrong, `install.sh rollback`.
2. If the restart does not work (a session from before this feature, or a failure that ended at the login screen), ask the developer to press Ctrl+Alt+Backspace and log in again. If [Without logging in](#without-logging-in) is enabled, the agent does it.
3. Once `subline msg version` answers, `tools/device-check.sh --intrusive`.
4. If it was a restart in place, go through the [table of checks](#what-to-check-after-a-restart).
5. Fix the failures in `report.md`.

On NixOS, `install.sh --flake <dir>` switches and then restarts the session with that system's binary ([Install](install.en.md)).

### Testing the install scripts

`tools/session/install-selftest.sh` covers `/usr`, `/etc` and `/var` with overlays in a mount and PID namespace, replaces `systemctl` and `udevadm` with versions that only record, and runs, starting from a new device (greetd's original config, GDM), the install, `enable`, an update that contains `[initial_session]`, `greeter`, `rollback` and `uninstall`. It does not touch the device's files or session.

- It covers only the Debian side (on any machine, `SUBLINE_INSTALL_DISTRO=debian`). Restarting the session is checked once on the device with `install.sh`.
- If you changed `install-nixos.sh`, install it on a NixOS machine with `install.sh --flake DIR -- --override-input subline git+file://$PWD`.

### Putting a build into my session without installing

`tools/dev/swap.sh` copies the release builds of the compositor, the settings app and `subline-ime` to `$XDG_STATE_HOME/subline/dev/<commit>[-dirty-<time>]/` and restarts the session in place with those files. It skips the install when checking the feel. It restarts the session in use, but it can be run at any time.

- Logging in again returns to what is installed. Even a broken build is undone by one login. Which image is running is known from `/proc/<pid>/exe`.
- If `subline-settings` is beside its binary, the session puts that directory at the front of PATH, so the settings app and `subline msg` are the same build too.
- On NixOS it puts the same rpath as the package (`SUBLINE_RPATH`) into the copies with `patchelf`, and wraps the settings app in a script that supplies the GSettings schemas (`SUBLINE_SCHEMAS`). Without these, libEGL is not found or the color chooser dialog crashes. `subline-ime` is wrapped in a script that supplies the engines' directory found by `tools/dev/ime-data.sh`. Called outside the development shell, it enters `nix develop` by itself.
- The session must know `restart <binary>`: install such a build once and log in again.
- `--no-build` uses the last build as it is. Called after `eval "$(tools/try.sh env)"`, it puts the build into that headless. Only three copies are kept.

### Restart in place

`subline msg restart` (the action `restart`) makes the compositor exec its own binary again in the same process. The PID stays the same, so the logind session, the scope and the place as greetd's child remain, and the login screen is not passed through.

1. It answers the request first and stops the loop. It writes the arrangement (`session.json`) right away.
2. It stops `subline-session.target` and waits up to 5 seconds. The services that belong to `graphical-session.target` end while the display still exists. The new image starts the target again.
3. It ends the helper (xwayland-satellite) with SIGTERM and waits up to 1 second. An exec is not a death, so left alone there would be two.
4. It detaches the Wayland socket and the IPC socket while they keep listening, and writes the state to hand over (the clipboard history, and for each window its client's process) into memory with no file name (memfd). The rest of the state is thrown away as at logout: it puts DRM back to how it was before starting (the console may show for a moment) and closes the seat (the logind backend waits for and receives `ReleaseControl`).
5. It sets close-on-exec on the descriptors other than the inherited ones and the two sockets, and execs the path `/proc/self/exe` pointed to, with the original command line and environment plus `SUBLINE_RESTARTED=<Wayland name>`, `SUBLINE_RESTARTED_SOCKETS` (the descriptors and files of the two sockets) and `SUBLINE_RESTARTED_CARRIED` (the descriptor of that memory). If an install replaced the file, it is the new file. If the teardown takes more than 5 seconds, another thread simply execs.
6. The new image keeps listening on the two sockets it was handed. It retries opening the seat for up to 10 seconds, and if the session is active and there is no pageflip within 15 seconds it exits, so the login screen appears instead of a black screen.
7. The clients that were connected are disconnected. Restoring the arrangement starts the apps again (except the apps of processes that reconnected by themselves), and because it is not a new login it returns to the grid, cell and focus that were showing, regardless of `grid.start`.

There are two reasons for handing over the sockets.

- **The file stays the same**: whoever holds the socket file as a file and not by name (a container that bind mounts the socket, Waydroid for example) can still connect after the restart.
- **There is no gap**: a client that connects during the restart is not refused; it waits and then attaches to the new image.

The new image checks that the socket it was handed is listening, that it is bound to that path, and that the file at the path is the file the handing side knew. If not, it closes it and binds again under the same name. When going to a binary that does not know how to hand over sockets, that binary binds again. In that case a connection from whoever holds the old file is not refused and waits without an answer. The lock file of the Wayland name (`.lock`) is not handed over, and the new image takes it again.

- `subline msg restart <binary>` goes to that file. It must be an absolute path, owned by the compositor's user or root, and neither the file nor its directory may be writable by others. Otherwise nothing happens.
- A locked session comes up locked (the old image tells with `SUBLINE_RESTARTED_LOCKED`). The lock is in place before the first IPC answer.

**The logind path** (the DRM check uses the noop backend and does not go through it): `ReleaseControl` releases the devices and puts the VT back in text mode, and the new image's `TakeControl` switches it to graphics again. If there is another controller, `TakeControl` is EBUSY, so the seat is closed before the exec, and if it could not be closed it is retried. The session is found by PID, so it is the same session, and the session's fifo is held by greetd's PAM process, so closing the descriptor does not end the session. A restart while on another VT comes up inactive and turns on when you return.

#### What to check after a restart

| Check | How |
| --- | --- |
| Same process, new binary | `pgrep -u $USER -x subline` is the same before and after, and `readlink /proc/<pid>/exe` has no "(deleted)" |
| Same login session | `loginctl show-session <id> -p State -p Active -p Type` gives `active`, `yes`, and the same Type as before |
| The seat was taken again | `session.log` has `restart: exec` and `restarted`, and does not have `the seat is not free yet` or `no frame shown`. The logind journal has no errors |
| The screen draws | 2 seconds after `perf on`, the frames in `perf status` are not 0, and `subline msg screenshot` shows the shell |
| Input | `subline msg inputs` is the same as before |
| One helper | One xwayland-satellite in `pgrep -P <pid> -a` |
| The apps came back | The windows in `state` are in the same places as in `session.json` |
| Environment | `WAYLAND_DISPLAY` in `systemctl --user show-environment` is the same and autostart came up again (`session` in `device-check`) |

Ask the developer only whether the flinger of the VT going to text and back is bothersome.

### Without logging in

When a restart in place does not work, the way to log in without hands is greetd's `[initial_session]`. When greetd starts, it starts the session once as that user without a password, and when that ends it shows the usual login screen.

```toml
[initial_session]
command = "subline-session"
user = "<user>"
```

If it is enabled, the agent ends the session (`loginctl terminate-session <id>`) and restarts greetd. The reason for ending the session first: if greetd is restarted while the session is alive, the old greetd process in charge of that session remains, and when the session ends it brings up one more login screen with the old config. The cost is that anyone who turns on the device gets that user's session, so the device's administrator decides whether to enable it, and agents do not change it. Logging in through greetd's socket needs the password, so it is not used.

### The device session's log and arrangement restore

- The first line of `~/.config/subline/rust_log` (for example `subline=debug`) is the device session's `RUST_LOG`. After creating or deleting it, log in again. The installed scripts are not edited.
- The session log is `~/.local/state/subline/session.log`. The log is written by its own thread, so frames do not stop when the journal is slow, and when the queue fills it leaves `log: N lines left out`.
- The output of apps the session launched is in the journal, not in the session log: `journalctl --user -t <program>` ([Output of launched apps](design/session.en.md#output-of-launched-apps)).
- The arrangement restore state is `~/.local/state/subline/session.json`. If apps keep reopening during tests, delete this file or set `session.restore = false`.

## Performance baseline

```sh
tools/bench.sh                    # every scenario once, exit status 1 if something got worse
tools/bench.sh --only overview,dock
tools/bench.sh --runs 5           # when rewriting the baseline after things settle
tools/bench.sh --update           # make this result the baseline
tools/bench.sh --list
```

The other flags (`--cpu`, `--dumps DIR`, `--no-pin`) are in the script's header. It calls `cargo bench -p subline --bench shell` (`crates/compositor/benches/shell.rs`) in release, and for each run it starts a new `subline --headless=1904x3040@2 --gpu` (the reference device's panel, portrait), warms up, turns `perf` on and measures.

The flow:

1. When you change something that touches performance, run only what you changed with `--only`, once.
2. If it fails, look at the parts (`part_*`) and the per-run values in the JSON in `perf/runs/`. The bench measures a failed scenario once more and judges again over all the runs.
3. If things you did not change are off too, the device's state (clock, heat, load) has changed. Instead of the baseline, measure in alternation with the tree before your change, using [`--against`](#alternating-two-builds---against). Where the time goes is seen with [`--profile`](#profile---profile) and the [raster counts](#what-a-frame-rasterized-anew).
4. If the cost changed on purpose, rewrite the baseline with `--update` and say in the commit message what moved and why.
5. Do not measure while another build is running.

### Scenarios

To give the same result, the apps on home are 60 fake `.desktop` files without icons, the windows are solid colors, and gestures are injected along fixed paths or from recorded traces, in real time. The compositor is pinned to the fastest CPU cluster, because CPU time splits into two groups depending on which core it lands on.

| Scenario | What it does |
| --- | --- |
| pen, pen-direct | A pen window on a 120 Hz display, a circle at 133 Hz for 3 seconds. Draws in the frame callback / draws per sample |
| idle | Four windows, at rest for 10 seconds. Catches busy loops |
| grid-cells | Windows in four cells, moving between the cells eight times |
| overview | Six windows, entering and leaving the overview four times |
| dock | Sixteen windows, bringing up the dock and dragging the overflowing dock sideways, twice |
| home | Home, dragging up and down, tapping the search field, typing "app 1" and deleting it |
| osk-home | In the home search field with the on-screen keyboard: Hangul, Shift, symbols, Hangul/English, English, deleting |
| osk-window | The same typing over a text-input window |
| osk-shader | The same typing with a shader skin that draws every frame (`tools/osk-skins/ripple` with `animate = "always"`) |
| panel-tabs | The panel, the system tab (refreshed every 3 seconds), media, notifications, closing |
| calendar | The test calendar, pushing the month four times, a day, back to today |
| notifications | 20 notifications, dragging the list |
| open-close | Opening and closing beside two windows, three times |
| fullscreen | Turning fullscreen on and off three times |
| two-displays | The panel and 2560x1440, video (dmabuf) on the monitor, the overview three times on the panel |
| screen-shader | The moving `tests/shaders/crt.frag` for 3 seconds, and the overview |
| tile-drag | Grabbing the line between two tiles, dragging it around and dropping it |
| video | A video window (dmabuf, every frame) for 3 seconds |

### Metrics and judgment

Measured per run: p50, p90, p99 and maximum of build, render, GPU wait and their sum (work), the number of frames, slow frames (work exceeded the refresh interval), late intervals, the mean per part, the second display's frames, the pen's sample → shown p90 (`pen_p90_ms`) and missed frames (`missed`), the raster counts and the content age (not judged), CPU time (the sum of `se.sum_exec_runtime` per thread), `VmRSS`, `VmHWM`.

Results go to `perf/runs/<host>-<time>.json` (not committed). The baseline is `perf/baseline/<host name>.json` (median, minimum and maximum per metric) and is separate for each machine. It belongs to that machine, so it is not put in git. On a new machine, create it with a first `--update`; without a baseline it only measures and does not judge. pixman (`--cpu`) uses `<host name>-cpu.json`.

The median is compared with the baseline's median, and exceeding the tolerance (the larger of the relative and the absolute) is a failure:

| Metric | Tolerance |
| --- | --- |
| work, build, render, GPU p90 | 15% or 0.5 ms |
| Pen p90 | 15% or 1.5 ms |
| CPU time | 15% or 30 ms |
| RSS | 10% or 8 MB |
| Number of frames | 25% or 10 |
| Slow frames, missed frames | 50% or 3 |

A scenario whose baseline has fewer than 30 frames (idle) is not judged on percentiles. In the table, `!` means worse, `+` means better, and spread is the widest swing among the runs. The device sometimes runs a whole round in a different clock state: that is why a failure is measured again, and if false failures are frequent, increase `--runs`.

### Alternating two builds: `--against`

```sh
tools/bench.sh --against REV [--runs N] [--only a,b]
```

- `tools/against.sh` checks REV out as the worktree `against/src` under the target directory, builds it in `against/target`, and keeps it for next time. The first time it borrows this tree's dependency builds. Scene comparison uses the same thing.
- The same bench binary starts the old and the new (including what is not committed) in alternation, and switches which side goes first on each run so that changes in the device fall evenly on both sides. `--runs` is per side and defaults to 3.
- The table shows the medians of the old and the new, the range and the percentage changed. The new is compared with the old using the same tolerances, and the baseline file is not touched. The values go to `perf/runs/…-against.json`.
- The scenarios are this tree's, so they do not run if they use IPC that REV does not know. Leave them out or pick a closer REV.

### Turning one setting on and off: `--with`

`tools/bench.sh --with section.key=value[,…] [--only a,b]` starts the same compositor in alternation with and without that setting and compares them in the same table as `--against`. Keys that a scenario wrote in its own config are not changed. Use it to measure on against off before deciding a default (for example `display.late_frame_callbacks` with `--only video,pen,pen-direct`).

### Profile: `--profile`

`tools/bench.sh --profile [--only a,b]` builds the compositor with the `profiling` profile (release with line-level debug info, `target/profiling/subline`), attaches `perf record -p` during the measured run, leaves the result in `perf/profiles/<scenario>.data`, and shows 15 functions each by self and by children. For more, `perf report -i …`.

- On a hybrid Intel CPU (`/sys/bus/event_source/devices/cpu_core`) only `-e cpu_core/cycles/u --call-graph lbr --user-callchains` works, so the compositor must be pinned to the big cores. Other machines use `cycles:u` and dwarf. The ranking uses `--no-inline`: inlined frames take the top without a name.
- An LBR chain is about 32 levels deep, so the children of outer functions are smaller than they really are. The table of numbers comes from a different build, so it is not judged.
- When measuring by hand, if function names are nonsense the binary may have been rebuilt after recording: perf reads the file at that path when it reports.

### What a frame rasterized anew

`Paint` caches the shell's text and shapes by content, so what has not changed is not rasterized again. If the cache key changes every frame (a panel whose width changes during an animation), the cache never hits. `perf` counts, by kind, what each build of the main display made anew: labels (text), shapes (rounded rectangles and outlines), glyphs (the top bar's status pictures), figures (the system tab's graphics), measures (measuring the size of text).

- `made anew in a build (cache misses)` in `perf status`: per kind, the p50, p90 and maximum per frame, the number of such frames, and the number made in slow frames. The dump has `"rasters"` per frame.
- If there are many in slow frames, that build is rasterizing. If nonzero frames come one after another, the cache key is changing every frame.
- What is outside the build (the timer that rasterizes keyboard characters ahead of time), other displays and icons are not counted. Frames that were baked again are counted separately as `re-baked frames`, and `home_bakes`, `cover_bakes` and `shape_bakes` in the state are the counts. `RUST_LOG=subline::home=debug` records the time spent in home per frame.

## Measuring frames and latency

### Frame instrumentation in a live session

Stutter is examined without logging in again. The cost while it is off is a few clock reads.

```sh
subline msg perf on
(reproduce)
subline msg perf status            # interval distribution, build/render percentiles, the parts that took long, slow frames and their culprits
subline msg perf dump ~/perf.jsonl # the last 2000 frames, JSON per line
subline msg perf off
subline msg perf overlay on|off    # the frame graph at the top right
```

- Overlay: green is within the refresh interval, yellow is over it, red is shown late.
- `missed frames` in `status` and the lines below it are the missed frames, the time it draws ahead, and the slack.
- Summarizing a dump:

```sh
jq -s 'map(.parts|to_entries[])|group_by(.key)|map({part:.[0].key,total_ms:(map(.value)|add/1000),worst_ms:(map(.value)|max/1000)})|sort_by(-.total_ms)' ~/perf.jsonl
```

- Variable refresh rate does not exist in headless or vkms, so it is checked only on the device (`vrr on|off` in `subline msg outputs`). For screen shaders, `subline msg shaders` shows the list and why any were left out.

### Direct scanout

Whether a window goes onto a plane without compositing is shown by `direct scanout (frames)` in `perf status`: frames that went onto a plane, frames drawn because the format did not match, frames that failed while being put on one. The perf step of `device-check` records it too. Headless has no planes, so it is always 0. Test with a fullscreen `mpv --fs --vo=gpu` (`--vo=dmabuf-wayland` cannot put software decoding on a dmabuf).

What to look at when it does not go onto a plane:

- While the view is moving (camera, cell, zoom) and while a screen shader is on, planes are not used. This is the intended behavior.
- The plane's rotation: if `rotation` in `drm_info` is only 0° and 180°, it cannot be used when the screen is at 90° or 270°.
- Only scanout candidates go onto an overlay. A window's own surface is a candidate and a popup is not.
- Format and modifier: the first frames fail, before the app receives dmabuf feedback that puts the plane's formats first and allocates again.
- Rejection by the kernel: turn on `echo 0x14 | sudo tee /sys/module/drm/parameters/debug` for just 1 to 2 seconds, then `dmesg` (set it to 0 when done).
- If a commit that changes the plane setup misses vblank, the interval widens to two periods: see it in the interval distribution.

### Until a window's content is shown

During `perf`, for each commit of a window it measures "commit → the vblank at which the frame containing that commit was shown". If the same window commits again before the frame goes out, the earlier one is counted as `replaced`.

- `content age` in `perf status` (p50, p90, p99, maximum, commits shown and commits replaced), `content_*` in the bench.
- A window that draws on every frame callback (`video`, `pen`) commits at the start of the period and the compositor picks it up at the end, so the content is almost one period old.
- Among commits that come from input, only the pen is traced back to the sample.
- Headless's vblank is a timer, so this value shows only when the compositor sends it out. The panel's transition, planes, VRR and the drawing time of a real toolkit are not visible. The number of frames of a window that draws slower than one period is checked by `rates_of_windows_that_take_long_to_draw` in `tests/pen.rs`.

### From pen to screen

The time until a pen sample is shown on the screen is measured the same way in three places ([Frames](design/frames.en.md)).

- A test client (`PenWindow` in `tests/common/pen.rs`; with `framed` it commits in the frame callback, otherwise per sample) measures "when it was sent → the vblank at which it was shown". The compositor measures the segments (event>read, read>flush, flush>commit, commit>shown).
- headless: the bench's `pen` and `pen-direct`. `tests/pen.rs` checks the behavior (cursor, a tablet that disappears, tilt).
- vkms: `pen` in the DRM check. The uinput pen goes through libinput, and the segment values are in the report's Notes.
- A running session: `subline-check pen [--framed|--direct] [--hz N] [--secs S] [--json]`. It draws a circle with IPC `pen` in a fullscreen window and measures on that panel and refresh rate. The digitizer and the hand are not involved.
- The response of the digitizer and the panel cannot be known. The distance between the pen tip and the line is filmed with a high-speed camera and judged by eye.
- For a window that draws in the frame callback, "half a period on average until the next callback + one period until it is shown" is the floor.

### What this layer cannot tell

- The panel's real pacing: high refresh rate pageflips, VRR, intervals the kernel stretches, planes. The real device's perf checks these.
- From finger to screen: `replay` does not go through libinput. Touch to display is measured with `presentation-time`.
- What is seen on the screen (color, ghosting), power, heat.
- The cost of real apps: the scenarios' windows are solid colors. A real app (`mpv --vo=gpu --gpu-context=wayland`) is attached to GPU headless and looked at by hand, and does not go into the baseline.

## Scene comparison

It checks that a refactor of drawing or of a shell screen did not change the screen. Committed reference pictures break from machine to machine (fonts and icons are the machine's), so there are none; instead the same scenes are captured on the same machine with an old revision and with this tree, and compared. About 2 minutes.

```sh
tools/scenes.sh --against main                  # main and this tree (including what is not committed)
tools/scenes.sh                                 # this tree twice: whether the scenes always come out the same
tools/scenes.sh --against main --only home,dock
tools/scenes.sh --list
```

`--no-gpu` is pixman only, `--gpu` is the render node only (the default is both).

- The scenes are `#[ignore]` tests in `tests/scenes.rs`. The compositor is chosen with `SUBLINE_BIN` and the GPU with `SUBLINE_TEST_GPU`. REV is built by `tools/against.sh` with the dev profile, so `verify_invariants` runs on both sides.
- The scenes are always this tree's. A scene that uses IPC the old compositor does not know becomes "missing in old". Pick a closer revision.
- A scene is saved after motion has stopped and the windows have drawn at their final size, when two pictures taken one after the other are the same.

Results go to `~/subline-checks/<time>-scenes/`: `old/`, `new/`, and for scenes that differ only, `diff/` (differing pixels in magenta) and `side/` (old, new and difference side by side), `report.md` (per scene, the number of differing pixels and the maximum and mean channel difference). If anything differs or is missing on one side, the exit status is 1.

- A refactor must give zero difference. If a look was changed on purpose, commit it separately from the refactor and show `side/` to the developer.
- If you changed a scene, run without `--against`. If the same binary gives different pictures, that scene did not wait for something (the clock, something that arrives late).
- What it does not see: motion, pacing and performance, the input path, screens that are not in a scene.

## CPU and RAM

The memory of a session left on for a long time and the CPU while at rest are measured separately from the bench.

- **`subline msg mem`** (`--json`): the process at that moment (`VmRSS`, `RssAnon`, `RssFile`, `VmHWM`, `[heap]`, font mappings, `drm-total-*` and `drm-resident-*` of the DRM fd), the count and bytes per kind of the pictures the shell baked, and the text, shape and icon caches. Offscreen textures and the swapchain are not counted.
- **A live session is read only**: `/proc/<pid>/status`, `smaps_rollup`, `se.sum_exec_runtime` per thread (the difference over 1 minute), `perf`. GPU memory is not in RSS: it is `drm-total-memory` in the fdinfo of the render node and card fds.
- **Repeating with headless**: start a release `--gpu` with the device's own things (`SUBLINE_SYSINFO_ROOT=/`, an empty `SUBLINE_CLOCK`) and repeat a step dozens of times to see whether it grows. If it does not grow with pixman and grows only with the GPU, it is on the driver's side. Record which Mesa it was.
- **Where it grew**: only on your own headless, `sudo gdb -p <pid> -batch -ex 'call (void)malloc_stats()' -ex 'call (int)malloc_trim(0)'`. glibc does not give back free pages below the top of the heap, so RSS not shrinking does not mean a leak. Leaking allocations are collected per stack with bpftrace uprobes on `malloc` and `free` (on machines that sign return addresses, heaptrack crashes). The number of GPU submissions is counted with `strace -e trace=ioctl`.
- The settings app is measured by starting it on headless with `dbus-run-session` (the GL renderer's share is compared against `GSK_RENDERER=cairo`).

### Under load

For when, during work that fills the CPU for a long time (a kernel build), the lock does not answer, a key is entered several times, or a short scroll is swallowed.

- `tools/check/under-load.py [--seconds 120] [--load cpu|io|both|none] [--terminal] [--pid PID]`: records the main thread every second (run queue wait, major faults, the `wchan` of the D state, PSI, `Dirty`, libinput's `lagging behind` and the `input read late` lines). `--load` starts stress-ng in `system.slice` as a build would be, and `none` measures a real build. `--terminal` starts the load in this terminal's cgroup, the one that shares the CPU with the session. Results go to `~/subline-checks/<time>-load/`.
- The compositor leaves `input read late` when libinput events are read more than 100 ms late, and `input caught up` when it catches up.
- Turn on alongside: `perf on`, `subline=debug,subline::input=trace` in `rust_log`, `journalctl -f -k -u systemd-logind`.
- What to do: type the same character, short scrolls, idle sleep, unlocking. For touch, compare `libinput record`, the compositor's trace, and what the app received (`WAYLAND_DEBUG=1`).
- Memory load can get the session killed by the OOM killer, so it is not applied artificially. CPU contention alone keeps the run queue wait to a few ms, so if hundreds of ms show up, suspect memory reclaim or blocking on dirty writeback.

## Diagnosis and tests by topic

### Input

- **The log of edge continue** (`touchpad.edge_continue`, [Input](design/input.en.md)): turned on and off without logging in again.

  ```sh
  subline msg pad-log on | status | dump ~/pad.jsonl | off
  ```

  `status` is one line per continued scroll: the distance to the edge, the speed, the time and distance, why it ended (`lifted`, `moved`, `more-fingers`, `libinput-stop`, `taken`), when the app heard the end and the scroll it received in the 200 ms before that (it must be close to 0 for the app not to fling). The dump records per line the fingers' reports (`frame`), the scroll that was sent (`axis`), the stop and the verdict (`rest`), and the end (`end`, `stop-*`). For "fast or slow", look at `speed` in `rest` and the amount in `continue`; for "it jumps", the `axis` around `end` and `late_px` in `stop-sent`; for "it does not start", `verdict` and `to_edge_mm` in `rest` (or `frame` if there is none); for "it ends by itself", `why` and `moved_mm` in `end`.
- **Whether the app flings on lift**: `tests/touchpad.rs` feeds the order in which the end is sent into rules ported from each toolkit's source (`gtk_throw`, `chromium_throw`, `firefox_throw`). With real apps, on a separately started headless, continue a scroll in a GTK4 app and in Chrome, lift, and compare the screens afterwards. Verdicts that depend on time are checked by the unit tests of `subline-gesture`.
- **Apps where the OSK does not appear or the window does not move out of the way**: `text_input` in `state` (app id, the number of text inputs, whether it is enabled, the cursor, purpose and hints, the amount lifted `lift`).
- **Key sounds**: `feedback {kind: sound, name: "key-<class>"}` per key.
- **Whether the mouse over a shell screen leaks to apps**: `tests/dock.rs`, `tests/notify.rs`, `tests/panel.rs` (the right button and the wheel do not go to the window, and Esc closes).
- **Touch recordings**: a trace left by `subline record` is injected again with headless `replay` and the verdicts are asserted.

### Windows and shell screens

- Windows whose size changes late: the late-drawing window in `tests/tiles.rs` (`Ask::Hold`/`Draw`).
- State reported from the same calculation as the drawing: `move_map`, `zoom` and `dips`, `top_bar_grids` and `top_bar_more`, `drawers` and `drawer_drop`, `pip`, `ongoing`.
- Whether the text on home is readable on a light background: `app_names_read_on_a_white_background` (WCAG 4.5:1).
- Timer: `timer { ms, sound, notify }` of IPC `countdown`. A missing `sound` or `notify` means on: so that it is not swayed by the tab's last choice.
- The scale in the control center: that it takes effect is checked by headless, and applying it to KMS by the DRM check.
- Remote: `tests/remote.rs`, and by hand, attach wayvnc to headless.
- Color picker: `tests/picker.rs`, and the color under a shader in `tests/gpu.rs`.
- Clipboard history: `tests/clipboard.rs`.
- Symbols and emoji: `tests/symbols.rs`; the order of what is found, the unit tests of `subline-symbols`.
- Hanja: `tests/hanja.rs`. The test window (`Typing`) stands for an app that tells its text, one that tells it late, one that does not, and a password field.
- Candidates: `tests/candidates.rs`. With the `candidates` request instead of an engine, it checks the list and the strip, pressing and turning pages, and the place by the shell's own fields. With `SUBLINE_CHECK_SHOTS=<directory>` the pictures taken are left there.
- The on-screen keyboard's languages: for the board files, the tests of `subline-osk-layout` check that each language's letters are all there, and `tests/osk_languages.rs` types on the real keyboard.
- Methods: the tests of `subline-languages`. A line of `tests/words/<table>.tsv` is the keys typed and the text that has to come out.

### Tests of the conversion engines

`subline-ime` has two kinds of tests.

- **The fake engine** (`crates/ime/tests/helper.rs`): starts `subline-ime --fake` and checks the shell's side of the connection (`Link`), the protocol, the time limits, what happens when it dies, and forgetting what was learned. It needs no engine. A letter is composed as a capital and gives three candidates, `1` to `3` choose, Space converts and Enter inserts. `!` kills the helper and `?` makes it stop answering. `crates/compositor/tests/engines.rs` checks the way through the compositor with the same engine: a headless compositor given a file in `SUBLINE_IME_FAKE` starts the fake engine, and what the engine is asked is written to that file.
- **The real engines** (`crates/ime/tests/engines.rs`): run with mozc and librime of the directory that `SUBLINE_IME_DATA` names. Without it they say that they are skipped, and with `SUBLINE_IME_ALL=1` they fail if any is missing.

```sh
SUBLINE_IME_DATA=$(tools/dev/ime-data.sh) cargo nextest run -p subline-ime
SUBLINE_IME_DATA=$(tools/dev/ime-data.sh) cargo test --release -p subline-ime --test engines -- --ignored --nocapture times
```

- `tools/dev/ime-data.sh` prints the directory with the engines: `SUBLINE_IME_DATA`, or else `target/ime-data` built with nix, or without nix `/usr/local/share/subline/ime`, which `install.sh` puts there.
- The second line measures how long each key takes to be answered (on an idle machine and with every core busy) and the memory.
- Whether the installed engines work, `subline-ime --probe` answers for each.

### Tests of the tour

When you change an action or a gesture, also change `crates/tutorial/steps.toml`. The `subline-tutorial` unit tests find actions missing from `Action::ALL`, and `tests/tutorial.rs` checks the flow:

- A step that has an action presses the bound key (`Request::Bindings`) and checks that the card shows that key. For an action without a key, it checks that the card shows another way and performs it through the action.
- A step without an action (returning from the overview, long press on a tile, Hangul/English) is done the way the user would do it.
- A step that needs several presses waits for the shell to settle after each press and checks the card's `met`.

### Screen and power

- Text size: unit tests measure with real fonts that the text on home and on the keyboard does not overlap at the ends of the size range.
- Reduce motion: the `subline_motion` unit tests, and in headless, whether `state` on the next frame is already at the end.
- The brightness floor: ratio → raw in the pure crate, and in headless (the fake backlight of `tests/power.rs` and `tests/edge.rs`) whether the slider and the keys stop at the floor and whether a value below the floor set over IPC goes back unless it is held.
- Screen color: `color` in `state` shows, per display, the path of the matrix (`ctm`, `lut`, `shader`, `none`), `curve`, `degamma`, `white` and `white_target`. That there is no modeset when night light is turned on and off is checked on the device with modeset tracing.
- Lock and power: `power` in `state` (the policy, the lock's owner, the unlock stage, the number of wrong attempts, the number of sleep requests) and `power` of the [check hooks](#check-hooks) ([Power](design/power.en.md), [Lock](design/lock.en.md)).

## The layers that check each behavior

| Area | Unit | headless | DRM (vkms) | Real device | What remains |
| --- | --- | --- | --- | --- | --- |
| Layout | Random operations | Randomized tests, `verify_invariants` | live | toplevels, opening and closing windows | |
| Gesture recognition | Replaying recordings | `replay` | uinput, live | uinput synthesized and recorded traces | Feel |
| Touch → display, touch rotation | Rotated coordinates | | Built-in, USB | inputs, uinput + `sensor` | Two touchscreens at once |
| Keys, shortcuts, Hangul | Dubeolsik vectors | `key`, input method | uinput, live | F11, home search | |
| Touchpad, edge continue | The times of verdicts | `touchpad`, `pad-*`, fling rules | | | Feel |
| Pen | | `tests/pen.rs`, bench | uinput pen | `subline-check pen` | Digitizer, panel response |
| Home, dock, overview, panel, control center | | State, screenshots, scenes | live | Gestures + state + screenshots | |
| The control center's commands | services | Fake services (`tests/control.rs`) | | | Real services |
| Long press menu, lifting a tile | | Partly (tiles) | | Screenshots only | Menu state over IPC |
| Fullscreen, media tab | | fullscreen, bus tests | live (mpv) | mpv, mpv-mpris | |
| Rotation and its animation | | `sensor`, GPU rotation | Output rotation, animation | `sensor` | iio-sensor-proxy |
| Screen off (DPMS) | | `screen` | CRTC `active` | Off and on, frames | The CRTC of the device's panel |
| VT switching | | | Skipped | `chvt` round trip | |
| Lock | Reading styles | lock | A locking client | Built-in lock, logind | Real PAM |
| Power policy, lid, power key | power | power | | `screen` | Real sleep and lid |
| Drag and drop | | dnd | | | Between real apps, fingers |
| Screen color | color | color, the shaders of gpu | CTM, GAMMA_LUT | | Color as seen by eye |
| Portal | | portal, xdpw | | | A real browser |
| Tray, picture-in-picture | Rule matching | tray, pip | | | Real apps |
| Haptics, sound effects | | `feedback` | Does not open the motor | `feedback` | Real output |
| Capture, screenshots | | capture, rotated outputs | IPC versus shell versus grim | grim versus IPC | |
| foreign-toplevel, data-control, idle-notify | | protocols | live | Real clients | |
| Hotplug, modes | Placement calculation | `output-add`, `output-remove` | Plugging and unplugging, mirror, modes | Modes | |
| Frame pacing, performance | | perf, frames, bench | Flip count and intervals | At rest and during the steps | |
| GPU drawing, dmabuf, shaders | Shader transforms | gpu, `SUBLINE_TEST_GPU=1` | | Real apps | |
| Choosing the card and the seat | | | Does not open another card or seat0 | | |
| Saving and restoring the session | | session | live | Comparing `session.json` | |
| Greeter, greetd | | greeter | | | Real PAM login |
| Restart in place | | restart | restart (noop) | [Table of checks](#what-to-check-after-a-restart) | |
| Settings app | The pure part | | | | The GTK screens |

## What cannot be checked yet

| What | Why not | Plan |
| --- | --- | --- |
| iio-sensor-proxy reading the accelerometer through to reporting it | The reference device's accelerometer comes through a sensor hub that is not IIO, and if the system proxy sees a fake accelerometer the screen in use may turn | The boundary is the orientation name subline receives: the DRM check feeds it in with `sensor`. Whether to check as far as the proxy is not decided ([Open questions](design/open-questions.en.md)) |
| The real output of the vibration and the speaker | It makes no sound (if the session changes during playback, the device's audio may stop). There is no way to read the motor's vibration | For sound effects, whether a stream appears and disappears in `pw-dump` on a null sink. For vibration, `feedback` and as far as a successful upload of the force-feedback effect |
| Feel (spring, fling, rubber band) | Feel is known only by using it | Inject a trace and compare the resulting position trajectory (latency, overshoot, settling time, fling distance) with that of a build whose feel was confirmed good |
| Long press menu, lifting a tile | They are not in the IPC state | Expose them in `state`. Until then, screenshots only |
| Whether the device's panel is really off | The real device check only sees that frames stopped | Read the debugfs `state` of the panel's card with `sudo -n` |
| Recorded traces on DRM | Traces are in portrait panel coordinates and vkms has no portrait mode | Headless `replay` and the driving stage check them |
| Two touchscreens at once | There is one recognizer | After splitting it per device, inject both with the injector |
| Real PAM login | It needs a password | The injector types into the greeter as a test user. Whether to have one is not decided ([Open questions](design/open-questions.en.md)) |
| The settings app's screens | There is no tool to drive a GTK app | On headless, find and press widgets with AT-SPI and leave screenshots |
| Bluetooth keyboard | It needs the device | Create a HID device with uhid and put it on the check seat |
| The flinger when DEGAMMA_LUT is emptied and filled | It differs per driver and vkms does not have it | Measure the flinger and the commit time on the device's panel. If it flingers, leave a straight LUT in place |
