# Top bar

[← Design](../design.en.md)

This covers the thin bar at the top of the screen and the pull down from the edge above it. The content of the panels that come out is in [Notification center](notifications.en.md) and [Control center](control-center.en.md).

## Three zones

The top bar is divided into three groups, and a pull down from the top edge opens a different thing depending on the zone where it started.

![The top bar is divided into three. On the left are the home circle and the mini grid, in the center window icons and badges, on the right status pictures and the clock. Pulling down from the left opens the overview, from the center the notification center, and from the right the control center.](../figures/top-bar.en.svg)

| Zone | Top bar content | On pull down | On tap |
| --- | --- | --- | --- |
| Left | Home circle, grid numbers, mini grid | By distance the overview, and further the whole | Per element ("Targets on the left" below) |
| Center | The current cell's window icons, the ongoing chip, the notification count | [Notification center](notifications.en.md) | Goes to that window. The badges and the chip open the notification center |
| Right | Resource monitor, status marks, clipboard button, sound · Bluetooth · Wi-Fi · battery, clock | [Control center](control-center.en.md) | Control center. The SSH mark opens the list of logins ("SSH mark" below) |

- The zones of the drag are the edge zones ([Gestures](gestures.en.md)) `top.left`, `top.center` and `top.right`. The zone is decided by the x where the finger landed and does not change during the drag. The boundaries are the `top` edge's boundary ratios, thirds by default.
- A tap is received by the top bar's elements, not by the zones. What is visible is the target.
- A tap is a top edge touch released within the movement threshold ([Input ownership](input.en.md)). The top bar is low, so the height that takes taps is more generous than the top bar.
- The top is out of the thumb's reach ([principle 8](../design.en.md#principles)), so dividing it into three costs the thumb nothing. Entering home, which is frequent, is handled by the [bottom edge](bottom-edge.en.md).

### Hidden top bar

- Over a [fullscreen](fullscreen.en.md) window the top bar hides. The pull down stays as it is, and while a panel is coming out the top bar shows along with it. The height that takes the drag is the edge width.
- A hidden top bar does not take taps. Tapping the top side opens none of home, a window or the control center. What is visible is the target.
- There is no setting for hiding the top bar and bringing it out. An app that needs the whole screen uses fullscreen (F11).

### Reserved space and other shells

- While the top bar is visible it reserves space at the top of the screen (exclusive zone). This keeps it from covering the apps' upper UI.
- With `shell.top_bar` off, the top bar is neither drawn nor reserved. This is for using another shell's bar. Even then the top edge drag follows `shell.edges`, and, as with a hidden top bar, taps are not taken.
- If a layer-shell bar anchors to the top side while the top bar is on, that bar sits below the top bar and the reservation is the sum of the two. Panels come out below that ([Wayland protocols](protocols.en.md)).

## Left: home and the grid

### Home circle and mini grid

- The mark at the left end is a circle. Normally only its outline is drawn, and it is filled while home (the app grid) is showing on that display. While an empty cell's cover is showing in place of home, it is an outline.
- The app list is not shown separately over apps. The circle goes to home, and the drag is the overview ([principle 3](../design.en.md#principles), separation of roles).
- Next to the circle the grid ([Grid and cells](grid.en.md)) is drawn small. Each cell is a small square (7 px or less, 2 px apart) in its place, with the current cell painted bright, cells with windows at medium brightness, and empty cells dark. No numbers are written.

### All grids of the display

When `top_bar.grid_map` is `all` (the default) and two or more grids belong to the display, a number label and a mini grid for each grid are placed side by side in order of number. `current` shows only those of the current grid.

- The number label of the grid now showing is filled bright. The mini grids of other grids have no bright cell for the current cell.
- If the display has only one grid, only the mini grid shows. If other displays have grids too, the number label is added ([Multiple displays](multi-display.en.md)).
- From the circle to the end of the left group does not exceed a third of the display's width. On overflow the other grids keep only their number labels, and if it still overflows, only as many as fit are kept and the remaining count is written in a single "+k" label. The current grid always shows its number and mini grid.

### Targets on the left

In the left zone, taps and mouse presses use the same targets.

| Element | On press |
| --- | --- |
| Circle | Home. Pressed in home, it goes back (the same as Mod+Space) |
| Mini grid | Overview |
| The current grid's number | The whole, one step further back ([Overview](overview.en.md)). The overview if there is no separate whole |
| Another grid's number or mini grid | Shows that grid on this display (the same action as Mod+number. In the overview it stays in the overview) |
| "+k" | The same as the current grid's number |

- Pressing the element of the screen that is open leaves that screen for the cell view. Pressing the mini grid in the whole comes one step in, to the overview.
- A target is the full height of the top bar, and is divided from neighboring elements at the middle of the space between them. The circle's reaches from the screen's end, and the last element's to 5 px past its end.
- Pressing elsewhere in the left zone does nothing. Home is also reached from the bottom edge, so there is no reason for a wide target that differs from what is visible.

### Stages of the left drag

A single pull down gesture in the left zone has stages by distance, like the [bottom edge](bottom-edge.en.md).

| Stage | Distance at release | Result |
| --- | --- | --- |
| Cancel | Under about 10 mm | The screen it started on, unchanged |
| Overview | About 10 to 50 mm | Overview |
| Whole | About 50 mm or more | The whole grid ([Overview](overview.en.md)) |

- The decision is made by the distance when the finger lifts. A fast fling downward (`gesture.flick_mm_s`) is the deepest stage, and a fast return upward is a cancel. Decisions by time, such as a pause, are not used.
- A grid with no separate whole (a small grid that fits entirely at the overview's zoom, a grid with `overview.fit` on) has no second stage. Whether dragged far or flung, it is the overview.
- Starting from the cell view, the screen recedes continuously with the finger. The windows shrink into their places in the grid, reaching the overview's zoom at about 30 mm and then the whole at about 70 mm. Beyond that it recedes no further. Starting from the overview, it stays as it is up to 30 mm and then recedes to the whole. Starting from the whole or from home, the screen stays as it is during the drag.
- The stages are the same regardless of the screen it started on. Even with no windows (home), they are the overview and the whole of an empty grid.
- Each time a stage boundary is crossed (on the way back too) a haptic tick is given ([Gestures](gestures.en.md)). On release it continues from what is showing now to the decided stage ([Common interaction](interaction.en.md)).
- The drag is touch only. The mouse presses the targets above.

## Center: the current cell's windows

- The dock is shortcuts for opening apps, and cannot tell which windows are placed in the current cell. The grid is normally not visible ([Grid and cells](grid.en.md)), so the place that always shows this is the top bar's center.
- The current cell's windows are placed as small icons in their order within the cell, and the focused window is highlighted. A tap goes to that window.
- The place for managing open windows (closing, rearranging) is the overview. The top bar shows position and only moves.
- When there are too many windows to fit, they are shown cut around the focused window, with marks at both ends that there are more.
- The icons can be turned off in the config. With them off the center is empty, but the pull down and the badges below stay as they are.

### Badges

- **Notification count**: when there are notifications, a small round badge with the count is placed after the icons. Pressing it opens the notification center on the notifications tab.
- **Attention dot**: when a tray item, or a window whose icon is not showing in the top bar, asks for attention, a small amber dot is placed after that. Pressing it opens the notifications tab if there is a window that asked for attention, and the tray tab if not. When a window whose icon is showing in the top bar asks, the same dot is placed at the top right of that icon ([Notification center](notifications.en.md)).
- **Ongoing chip**: when there is a timer, the stopwatch or a progress notification, one chip appears before the count badge ([Notification center](notifications.en.md)).
- The icons and badges are centered as one group. They fade as far as the notification center has come out but keep their places: this keeps the top bar from moving during the pull down.

## Right: status

The right group is, from the left, the resource monitor, the status marks, the input language's short name (with two [languages](languages.en.md#switching) or more), the clipboard button (when clipboard history is on), sound, Bluetooth, Wi-Fi, the battery picture and percentage, and the clock. The pictures follow the common shapes of mobile OSes and GNOME, and are drawn by the shell without an icon theme. This is so that they look the same on every machine. They are redrawn only when the state changes.

### Pictures that are always there

- **Battery**: the inside of a horizontal cell shape is filled from the left by the amount remaining. When charging, the fill is green and a bolt is laid over it. When it is plugged into a charger but not charging (full, charge limit), a hollow bolt is laid over it. At 15 % or less without a charger (the first stage of the battery warning) the fill is red. A machine without a battery has neither the picture nor the %.
- **Wi-Fi**: a fan pointing down. When connected, a bright fan is drawn over a dimmed fan by the signal strength (0 to 4 bars), and all four bars if the strength is unknown. When it is on but not connected it is the outline only, and when connecting it is a dimmed fan with three dots. When it is off or there is no device, it hides.
- **Bluetooth**: when off it hides, when on it is the rune, and when a device is connected dots are added at both sides of the rune.
- **Sound**: a speaker and three waves. As many waves are bright as the volume's third, and when muted there is an × in place of the waves. No number is written: an OSD shows when it changes. If the volume cannot be read, it hides. Brightness is not put up: the screen itself is that indicator.

### Status marks

Small pictures shown only while that state holds (the SSH mark can also show dimmed with no login). The criteria for choosing them are things that cause trouble when left on and forgotten, and things that explain why the screen looks the way it does.

| Order | Mark | Can it be turned off |
| --- | --- | --- |
| 1 | Screen recording (red dot) | Always shown |
| 2 | Remote desktop | Always shown |
| 3 | SSH login (the letters 'SSH') | Always shown while someone is logged in. `top_bar.ssh` while nobody is |
| 4 | Airplane mode | Always shown |
| 5 | Do not disturb (struck-through bell) | `quiet` |
| 6 | Hold off lock (open padlock) | `lock_held` |
| 7 | Keep awake (coffee cup) | `awake` |
| 8 | Microphone muted | `mic` |
| 9 | Power saver (leaf) | `saver` |
| 10 | Hotspot | `hotspot` |
| 11 | VPN (shield) | `vpn` |

- Those that can be turned off, and the sound picture (`volume`), are not shown when removed from `top_bar.marks`. The default is all of them.
- A mark that has a tile is the same picture as the tile ([Control center](control-center.en.md)). Wi-Fi and Bluetooth have a different picture per state, so they are separate.
- There are no marks for screen color (grayscale, inversion, white point, night light) or performance mode. Whether to put them up is not decided ([Open questions](open-questions.en.md)).

### SSH mark

A small mark reading 'SSH' sits beside the remote desktop mark. It is yellow while a session logged in to this machine from another machine is there, and the look's faint text color while none is. What counts as a login is in [Remote access](remote.en.md#ssh-logins).

- `top_bar.ssh` is the mark while nobody is logged in: `always` (default) shows it dimmed, `connected` hides it. The dimmed mark is the place to see the past logins.
- Pressing the mark opens a menu under it with one row per login. A row is the time of the login, the user and the host it came from (`15:21 jh@192.168.0.5`). A login from before today has the date in front.
- Under the logins there now, a heading and up to eight [past logins](remote.en.md#past-logins), the newest first. How long each lasted is at the end of its row (`15:21 jh@192.168.0.5 · 12 min`). With nobody logged in only the past logins show. When the display is short of room, the logins there now come first.
- The menu is read only. Pressing a row does nothing, and there is no button to disconnect.
- Pressing outside the menu or pressing Esc closes it. Pressing the mark again closes it too. While the menu is open, its rows follow the logins as they come and go. When every login has ended only the past ones are left, and with `connected` the mark and the menu go away together.
- Locking closes the menu, and the lock screen has neither the mark nor the menu.
- A finger can pick this mark too. This mark and the input language are the only things on the right a finger can pick ("Mouse and wheel on the right" below). The target is wider than the mark, to the minimum size a finger presses.

### Resource monitor

With `top_bar.monitor` (on by default) on, a small picture and a number per item are placed at the very front of the right group.

| Item | Picture | Value |
| --- | --- | --- |
| CPU | Chip | Total usage and the hottest processor sensor (`23% 48°`) |
| RAM | Memory module | The used share, based on `MemAvailable` |
| DISK | Cylinder | The used share of the root file system. When another disk is at 90 % or more and fuller than the root, that disk's share |
| Net | (the arrows are the picture) | Upload and download per second over all interfaces that are up, up to four characters (`↑12K ↓1.3M`) |
| GPU | Card with a fan | Usage of the busiest GPU. Hidden if there is no way to measure it |

- Names are shown as pictures, not written as text. The items to show are `top_bar.monitor_items`.
- A number is written in the middle of a slot as wide as the common widest value (`99%`, `999K`). The pictures and the ends of the items do not move when the number changes. When it reaches three digits (`100%`), only that item widens.
- `top_bar.monitor_frame` is the frame: `none`, per item (`each`), or `group` (the default), which puts all of them in one with dividing lines between.
- If the right group exceeds 40 % of the display's width, items are removed from the back. The SSH mark's width is not counted: a login coming or going does not change which items show.
- It is not read when the screen is off or locked, or when the top bar is covered on every display. It is turned off during power saver (`power.saver_monitor`, [Power](power.en.md)).

The top bar and the notification center's System tab use the same measurements.

GPU usage:

- Where the kernel tells the usage directly (amdgpu, devfreq on some SoCs), that is used. Otherwise the time the processes used the GPU's engines is added up, and the busiest kind of engine is the usage. The first value comes with the second sample.
- Only processes this user may look into are counted. What other users' processes, or processes that forbid reading, use is missing.
- A newly started process that uses the GPU is counted within a few seconds, and one that was already running and newly opens the GPU, within a minute. This is to reduce the cost of going through the open files of every process.
- A discrete GPU that is asleep counts as 0 % and is not read, because reading would wake it.
- When the GPU is left out of the top bar's items and the System tab is not visible either, the GPU is not read.

List of disks:

- It holds the file systems on this machine's disks, one per device, with the root first and the rest in path order. When the same device is mounted in several places, it is shown by the shortest path. ZFS is one per pool, and its used amount is the sum over the mounted datasets.
- The used share is of what the user can write: used ÷ (used + available). Even when blocks are reserved for the system, it is 100 % when nothing is left.
- Network and remote file systems are left out, because asking for their space hangs when the server does not answer. Read-only images (squashfs, ISO) are left out too.
- A boot partition (`/boot`, `/efi`) is not where the user keeps files, so it is listed only when it is at 90 % or more. A boot partition that is automounted is not listed: asking for its space would keep it mounted.

### Mouse and wheel on the right

A finger belongs to the zone: a tap in the right zone is the control center everywhere but on the SSH mark and the input language. A finger cannot pick one picture in a 32 px strip. Those two have no place in the control center, so they give a finger a target too. The mouse can pick one picture, so it opens the place that changes it.

| Pressed with the mouse | What opens |
| --- | --- |
| Sound, microphone muted | The control center's Sound detail |
| Wi-Fi, hotspot, Bluetooth, VPN | Its own detail |
| Battery, power saver | The Power detail |
| SSH mark | The menu of logins ("SSH mark" above) |
| Input language | Goes to the next language |
| Other status marks | Control center |
| Resource monitor | The notification center's system tab (the control center if that tab is turned off) |
| Clipboard button | [Clipboard history](clipboard.en.md) |
| Clock | The notification center's calendar tab (the control center if that tab is turned off) |

- Nothing but the input language is changed directly in the top bar. The pictures are small and easy to press by mistake, and this makes the mouse arrive at the same place as what the finger does. If the same place is already open, it goes inside it.
- Over the sound and microphone muted pictures, the wheel changes the volume one step (5 %) at a time and the OSD appears as with the volume keys. Rolling up makes it louder. A touchpad's fine scrolling is taken as one step per 60 ms.

## Physics of the panels coming out

The control center and the notification center come out from under the top bar like a sheet of paper being pulled down ([principle 2](../design.en.md#principles)).

- During the drag the panel's bottom end follows the finger 1:1. Dragged further after it is fully out, it stretches only a little.
- On release, the distance it would travel further at the release speed is added (projection). If it is more than a third out it goes all the way, and otherwise it goes back in. The same holds when pushing the panel up and in.
- A touch outside puts the panel away.
- The panels are opaque. Translucency without blur is not used, because the text under the panel shows through between the panel's text and gets read.
- If another panel is called while one is out (shortcut, a badge in the top bar), the new panel comes out after the one that was out has gone in. The panels do not jump while being swapped.
- Touching a moving panel stops it, and it goes on with a spring that takes over the hand's velocity ([Common interaction](interaction.en.md)).

## Multiple displays

- There is one top bar per display, showing that display's grids.
- The control center and the notification center also open per display. A top edge gesture opens on the display that was touched, and pressing the top bar with the mouse opens on that display ([Multiple displays](multi-display.en.md)).
