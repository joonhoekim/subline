# Session

[← Design](../design.en.md)

This covers how the subline session fits together with D-Bus, systemd, portals and autostart, and what is looked up where so as not to rely on a distribution. Installing is in [Install](../install.en.md).

## Session environment

A subline session has `XDG_CURRENT_DESKTOP=subline`. In a `--drm` session, who sets up the outside environment is one of three.

| Launched by | What subline does |
| --- | --- |
| Usual (greetd, a login manager) | subline acts as the session manager: it passes `WAYLAND_DISPLAY`, `DISPLAY` and `XDG_CURRENT_DESKTOP` to the D-Bus and systemd activation environment, stops the previous desktop's portals, and starts `subline-session.target` (which pulls in `xdg-desktop-autostart.target`) |
| uwsm (the cgroup is `wayland-wm@….service` or there is a `UWSM_` variable) | Only calls `uwsm finalize`. Autostart, portals and the cleanup at the end are left to uwsm's graphical-session |
| `--no-session-env` | Nothing outside the process is touched. The launcher does everything |

`XDG_CURRENT_DESKTOP` and `DISPLAY` inside the process, and xwayland-satellite, are the same in all three cases.

A `--drm` session also exports `QT_WAYLAND_RECONNECT=1`. When a Qt app loses its connection to the compositor, it connects to the same socket again instead of exiting. [Restart in place](../testing.en.md#restart-in-place) passes the socket on listening, so that app survives and presents its windows again, and [arrangement restore](grid.en.md) does not run that app again.

### Services that belong to the display

A user service that needs a display to run is tied to `graphical-session.target` (`PartOf=`). subline stops that target on logout, and on [restart in place](../testing.en.md#restart-in-place) stops it and starts it again in the new image.

- A restart keeps the login session and only cuts the clients' connections. A service whose process remains after the connection is cut (containers, daemons) has to be tied to the target to go down and come up with it.
- An app that has a window does not need to be tied. It exits when the connection is cut, and arrangement restore launches it again.
- subline does nothing separately for each service. Any cleanup needed goes in that service's unit (`ExecStop=`).

## Output of launched apps

The standard output and standard error of apps the session launched go to the journal. The session log is a file with no limit on its size, so one app that prints errors without end can fill the disk. The journal limits the rate of writing and the total size.

| What | Behavior |
| --- | --- |
| Covered | Apps opened from home and the dock, commands run by shortcuts and `open`, apps arrangement restore launches again, commands given at startup, `lock.command` |
| Name | The command's program name is the journal's identifier: `journalctl --user -t <program>` |
| A system without a journal | The output is discarded. It does not fall back to the session log |
| subline itself and the tools it runs (xwayland-satellite, the screen recorder) | Write to the session log as before |
| Headless instances and those on a separate seat | Keep what they launched next to their own output. Tests read that output, and it is not written to the developer's journal |

- An app starts connected directly to the journal's stream socket. subline does not pass the output on, so it is not cut by a [restart in place](../testing.en.md#restart-in-place).
- Programs run from a terminal have their output taken by the terminal, apps started by D-Bus or systemd by those.
- An app's standard output and standard error are a socket, not a file. As with systemd services, a script that opens `/dev/stderr` or `/dev/stdout` again by path (`echo … >/dev/stderr`) fails on that line. Use `>&2`.

## The shell is inside the compositor

What handles the pixels of windows (home, overview, picture-in-picture, rotation) and what follows a finger 1:1 would be one frame late across a process boundary and could not see window textures. So the shell is kept inside the compositor, and for outside shells (such as quickshell and Waybar) the door is left open with layer-shell and the shell composition.

### Shell composition

When used together with an outside shell, the pieces of subline's shell are turned off separately. All are on by default.

| Setting | When off |
| --- | --- |
| `shell.top_bar` | The top bar is not drawn and its height is not taken out of the area for windows. Panels come out from the top side (below the layer's exclusive zone) |
| `shell.dock` | The dock does not come out (bottom drag, home, shortcut) |
| `shell.osk` | The on-screen keyboard does not come up |
| `shell.edges` | The shell does not take touches at the top, bottom and right ends and sends them to apps and layer surfaces |
| `notifications.server` | The bus name of the notification server is released so that another notification daemon can take it |

### Turn on only one

Where an outside shell and subline handle the same thing, only one is turned on.

- **Night light**: with both subline's night light and the outside shell's gamma-control on, they overlap on a display that has a LUT.
- **Idle and lock**: to use an outside lock, connect it with `lock.command` ([Lock and login screen](lock.en.md)).
- **Notifications**: while subline has the name, the outside shell cannot register.
- **Background**: when the outside shell has a background layer, it is shown instead of the wallpaper. The blur of an empty cell is subline's wallpaper blurred, so two different pictures can be seen.

## What it relies on

- **Portals**: the file chooser and the like are the GTK backend, and secrets are gnome-keyring (`subline-portals.conf`). The portals subline handles itself are in [Portal](portal.en.md).
- **polkit authentication agent**: GNOME's is inside GNOME Shell and cannot be used, so another agent that is autostarted (such as mate-polkit) is used.
- **Keyring**: opened by greetd's PAM.
- **X11 apps**: if xwayland-satellite is on PATH, it launches Xwayland and hands the apps over as ordinary windows. subline itself has no X11 window manager.

## No distribution is assumed

Paths and distribution-specific commands are not hard-coded: things are found through XDG variables, PATH and NSS. A session that runs on only one distribution cannot move to another device.

| What | Where it is looked up |
| --- | --- |
| Session list (login screen) | Each `wayland-sessions` in `$XDG_DATA_DIRS`. A file of the same name in an earlier directory wins |
| Users | NSS (`getpwent`) |
| The last place for icons | `pixmaps` in `$XDG_DATA_DIRS` |
| Time zone names | `$TZDIR` → `/usr/share/zoneinfo` → `/etc/zoneinfo` |
| Journal | journald's stream socket `/run/systemd/journal/stdout` (the place systemd defines). Without it, the [output of launched apps](#output-of-launched-apps) is discarded |
| Outside tools (xwayland-satellite, pw-play, gsettings, wpctl) | PATH. Without one, only that feature is missing |
| Sensors (accelerometer, ambient light) | iio-sensor-proxy over the system bus |
