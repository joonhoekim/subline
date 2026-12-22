# Power

[← Design](../design.en.md)

This covers dimming and turning off the screen, the lock, sleep (suspend), the lid, the power key, inhibitors from apps, the battery and power saver. The lock screen itself is in [Lock and login screen](lock.en.md).

These are entangled. Closing the lid locks and sleeps, but an app playing a video inhibits turning off, and before sleeping the lock has to be on the screen. Attached separately, each would be changing the others' timers and conditions, so they are one state machine.

## State

There are three separate axes. One axis changes another only by the rules below.

| Axis | Values |
| --- | --- |
| Screen | On · dimmed · off |
| Lock | Unlocked · locking · locked |
| Sleep | Awake · going to sleep · asleep |

- **Dimmed** lowers the backlight to 40% of the brightness at that moment. It does not lower it below the brightness lower limit ([Screen color and ease of viewing](color.en.md)), and if it is already darker than that it stays as it is. The original brightness is remembered and restored.
- **Locking** lasts until the lock screen has been drawn once on every display (the same moment as `locked` of ext-session-lock).
- **Going to sleep** is the time from logind's `PrepareForSleep(true)` during which sleep is delayed until the lock is drawn.

## Events and rules

| Event | What is done |
| --- | --- |
| Input (key, touch, pointer) | If dimmed or off, the screen turns on. A touch while it is off and the key that woke it do not go to apps. The idle clock starts over. Releases and switches do not wake |
| A touch on a screen that is off | As `power.touch_wake` says: double tap (default), a single touch, or do not turn on. The default is double tap so that the screen does not turn on, and auto sleep is not put off each time, whenever it is touched in a bag or by the hand holding it. Keys, the mouse and the pen always turn it on |
| System keys (volume, brightness, media) | They do not wake a screen that is off. Volume and media keys work while it stays off (music goes on behind the screen). When it is on or dimmed they mean the user is there, like any key: the idle clock starts over, and the dim ends first and then the key works |
| Idle for `display.dim_after` | Dim. It is that long before turning off |
| Idle for `display.idle_off_min` | Turn off |
| `lock.after_off` after turning off | Lock. Turned on again within it, the device is used without a password |
| `lock.idle_off` on the lock screen | Turn off |
| Idle for `power.suspend_idle_min_battery` / `_ac` | Sleep. By default it sleeps only on battery (15 minutes). Plugged in, it does not sleep by default. The supplies (`online` in `power_supply`) say whether it is plugged in, and only where there are none does the battery discharging tell: with a charge limit or a heavy load it discharges while plugged in too. Plugging in or unplugging, the time counts from then |
| Short press of the power key | As `power.key` says: if on, turn off and lock (default, like a handheld device), turn off only, or sleep. If off, turn on |
| Lid closed | If another display is on, only the built-in panel turns off ([Multiple displays](multi-display.en.md)). If not, as `power.lid` says (default: lock and sleep). subline handles the lid, so logind's `handle-lid-switch` is inhibited |
| Lid opened | The built-in panel turns on. If locked, it is the lock screen |
| logind `PrepareForSleep(true)` | With `lock.on_sleep` it locks, holds a delay inhibitor until the lock is drawn, then turns the screen off and releases it |
| logind `PrepareForSleep(false)` | The screen turns on. The lock stays |
| logind `Lock` / `Unlock` | Lock / unlock if it is the built-in lock |
| Actions `lock`, `suspend` | Lock / sleep. There is no separate shortcut for locking: it is L in the [power menu](#power-menu) |
| Turning the screen off from outside (IPC `screen-power`) | Like the power key's turn off: turn off, and lock after `lock.after_off` |
| Battery below 15%, 5% while discharging | Notify once each. Charging starts the count over |
| Battery below `power.critical_percent` (default 3%) while discharging | Save the window arrangement, show a critical notification, and after 30 seconds do `power.critical_action` (default sleep). Plugging in the charger cancels it. If it is still low after waking, it sleeps again after 30 seconds |

Auto brightness does not move while the screen is dimmed or off ([Screen color and ease of viewing](color.en.md)).

### Inhibitors from apps

- idle-inhibit (visible surfaces only) and `idle` of the portal's Inhibit prevent dimming, turning off, locking after turning off and idle sleep. While locked there is no visible window, so neither prevents anything.
- Once everything that prevented it has let go, idle is counted again from then: the device does not turn off or sleep the moment a video ends, or between two videos. Locked while it is prevented, it counts from the lock. Only what was prevented starts over, so letting go of sleep alone leaves the time to turn the screen off as it was.
- The portal's `suspend` prevents only idle sleep, and does so while locked too. It does not prevent sleep from the power menu, the lid or logind.
- `logout` and `user-switch` are only recorded ([Portal](portal.en.md)).
- logind's other inhibitors (`sleep`, `shutdown` and so on) are kept by logind.

### logind's idle lock

While any program holds an `idle` inhibitor in logind (`systemd-inhibit --what=idle`), idle sleep is prevented. This is the way for an agent working in a terminal, a backup, or a daemon with no window.

- It prevents only idle sleep, and does so while locked too. The screen dims, turns off and locks as usual: work that goes on through the night does not leave the screen lit or unlocked. An app that wants the screen on too uses Wayland's idle-inhibit or `idle` of the portal's Inhibit.
- It does not prevent sleep from the power menu, the power key, the lid or logind, nor the sleep of an all but empty battery.
- A `delay` inhibitor does not count. `block` and `block-weak` are treated alike.
- Once it is let go, idle sleep is counted again from then.
- It is read only when logind says the inhibitors changed. Without logind, or once the system bus is gone, nothing is prevented.

### When the lock is turned off

Turning off `lock.enabled` stops only the locking that happens by itself (idle, power key, before sleep, lid). A lock asked for by name (the action `lock`, logind `Lock`) still locks.

### Going into and out of sleep

- **Turning off before sleeping**: the screen is turned off before the delay inhibitor is released. Before sleeping, systemd freezes the user session and the kernel syncs the disks (over a minute after a big build), and this keeps a lock that has just appeared from staying on a lit screen without answering input during that time.
- **A refused sleep**: when logind refuses sleep, "Could not sleep" and the reason are notified, and idle sleep is asked for again after 5 minutes.
- **Leaving the reason**: a decision to lock, sleep or turn off leaves its event, the idle time and the charger state in the log.
- If the session ends or restarts in place while dimmed, the brightness is restored first. This keeps the next session from taking the dimmed value as the chosen brightness.

## Power key

### The power key that wakes only wakes

A power key press while asleep and within 1.5 seconds after waking only wakes. This prevents the very key that woke the device, arriving before or right after the end of sleep is known, from turning the screen off again (or, with `power.key = suspend`, putting it back to sleep).

### logind's power key

`power.key_logind` decides whether to keep logind from handling the power key. The inhibitor (a `handle-power-key` block inhibitor) blocks both the short press and logind's long press (`HandlePowerKeyLongPress`).

| Value | What is done |
| --- | --- |
| `auto` (default) | Inhibit only when logind's `HandlePowerKey` is not `ignore` |
| `take` | Always inhibit |
| `leave` | Do not inhibit |

- On a device with `HandlePowerKey=ignore` and `HandlePowerKeyLongPress=poweroff`, `auto` does not inhibit, so the long press to power off stays with logind.
- On a device with logind's default (`poweroff`), `auto` inhibits: a short press does not power the device off and does only what `power.key` says, and logind does not power off on a long press either.
- When the setting changes it is decided again at once.

### Login screen

- **Power key**: a short press sleeps. The login screen has nothing to lock, so `power.key`'s turn off and lock is sleep too. Only with `off` does it just turn the screen off and on. The login screen has no idle sleep, so with only the screen off the battery keeps draining.
- **logind's power key**: it is inhibited as `power.key_logind` says, as in the session. If not inhibited, a short press powers off a device with logind's default (`poweroff`).
- It does not lock, and it does not dim or turn off when idle. The lid, shutdown and the session's `Lock` and `Unlock` are not listened to.
- It listens to `PrepareForSleep` so that the power key that wakes only wakes.

## Hold off lock and keep awake

Both are control center tiles and are also turned on and off by actions (`lock-hold`, `keep-awake`). They are simple toggles that last until the user turns them off. While one is on, an open padlock or a cup shows in the top bar.

Both are settings keys (`lock.hold`, `power.keep_awake`). The tiles and actions write them to the settings file, so they last across restarts and reboots. A development device restarts its session in place often, and a toggle that turned off each time would lose what it was turned on for.

**Hold off lock** is the same as turning off `lock.enabled`.

- It does not lock on idle, the power key, before sleep or the lid.
- A lock asked for by name (the lock tile, L in the power menu, the action `lock`, `loginctl lock-session`) locks, but the hold stays. With `lock.hold_ends_on_lock` on, that lock ends the hold.
- It cannot be turned on while locked. If, at the moment it is turned off, `lock.after_off` has passed since the screen turned off, it locks at once.
- The hold continues when the lid is closed or the device sleeps, and it wakes unlocked.

**Keep awake** prevents dimming, turning off, locking after turning off and idle sleep, like an app's idle-inhibit.

- While locked it still prevents idle sleep: a build goes on. The locked screen turns off as usual.
- It does not prevent the lid, the power key or a sleep asked for by name.
- A long press on the tile names what keeps the device awake now besides the switch, and why (the keep awake detail of the [control center](control-center.en.md)). The top bar shows the cup only while the switch is on.
- Once it is turned off, idle is counted again from then, as with an app's inhibitor.

## Power saver

The mode that raises power efficiency the most. The power saver tile of the control center turns it on and off.

- **One on state**: if power-profiles-daemon is there, its `power-saver` profile is power saver itself. The tile changes the profile, and a profile changed by another client is followed too. If it is not there, the shell has its own on state (it is off after a restart).
- **Device helpers are not called**: what a device does on its own, such as CPU and GPU limits or the panel's refresh rate, is done by that device's tool following the profile. subline stays independent of device-specific helpers.
- **What the shell does**: while it is on, the settings below are read as the power saver value regardless of the file. When it is turned off they return to the file's values (the file is not edited). Each item can be turned off.

| What is overridden | Power saver value | Config value that turns it off | Why |
| --- | --- | --- | --- |
| Resource monitor | Off | `power.saver_monitor` | It reads every 2 seconds and redraws the top bar. A panel that lowers its refresh rate only when the screen is still cannot go down to the low refresh rate |
| Motion | At least reduce (off stays off) | `power.saver_motion` | Springs finish sooner, so fewer frames are drawn. Apps are told too |
| Haptics | Off | `power.saver_haptics` | The vibration motor (key haptics too) |

- **Turning on by itself**: when the battery goes down to `power.saver_auto` (default 20%) or below while not charging, it turns on once and notifies. If it is turned off by hand during that discharge, it does not turn on again. Plugging in the charger turns off only what was turned on by itself.

### A power mode per power source

`power.profile_ac` and `power.profile_battery` choose the power mode (the profile of power-profiles-daemon) for when plugged in and when on battery. The default `keep` changes nothing.

- **When it is applied**: when the charger is plugged in or unplugged, when the session has started and first read the power source and the daemon, and when the chosen value for the current power source changes. What was changed by hand in between stays until the power source next changes.
- **A low battery comes first**: when unplugged with a low battery, the chosen mode is applied and then power saver turns on. When the charger is plugged in, that mode is applied if `power.profile_ac` is not `keep`, and if it is `keep` only a power saver that turned on by itself is turned off.
- Without power-profiles-daemon only `power-saver` means anything (it turns the shell's power saver on, and other values turn it off). A profile that the device does not offer is refused by the daemon and left in the log only.

## Power menu

### The keyboard's power menu

- Mod+Esc (the action `power-menu`) opens the control center as the power menu. Pressing it again closes it. The items are lock, sleep, log out, restart, power off and cancel.
- While the menu is shown, letters act directly: L lock, S sleep, X log out, R restart, P power off. Esc closes. The letters are the same as DankMaterialShell's. Pressed together with Mod, Ctrl or Alt, they are not the menu's.
- Lock and sleep act the moment they are pressed. What ends the session (log out, restart, power off) needs a long press, by touch or by letter: a fill rises for 0.5 seconds, and releasing early does nothing.
- If it was opened by keyboard (or a letter was pressed once), the key shape of each letter shows at the end of its button. Opened by touch, it does not show.

### The lock screen's power menu

This is so that a password does not have to be entered to put a locked device to sleep or power it off.

- A power button is placed at the top right of the built-in lock screen, below the status row (the shell draws it over the style and the user style). Pressing it opens sleep, restart and power off.
- All three need a 0.5 second long press. Leaving the row cancels. A tap does nothing. A finger on the button and the menu does not move the unlock panel.
- `lock.power_menu` turns it off. The default is on: anyone can put a locked device to sleep or power it off, but that can also be done by holding the power key.
- It is not there over an outside lock client or on the login screen.
