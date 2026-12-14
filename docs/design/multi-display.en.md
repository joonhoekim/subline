# Multiple displays

[← Design](../design.en.md)

This is the behavior when a monitor is attached to a tablet over USB-C, and when a laptop or desktop, with or without touch, has several displays. It covers ownership of grids, shell screens, touch and focus, arrangement and modes, scale and rotation. Grids and cells themselves are in [Grid and cells](grid.en.md).

## A grid belongs to a display

Like Hyprland's workspaces, each grid belongs to one display, and a display shows one of its grids. This is to keep grids from wandering between displays every time they are called ([Why a grid](why-grid.en.md)).

- Grids are numbered 1 to 9, and each grid has its own cells and current cell.
- A display always has at least one grid. The same grid is never shown on two displays at once.
- The size defaults to `grid.rows` and `grid.columns` and is set per grid with `grid.size_N` (`"COLUMNSxROWS"`, odd numbers only). The size follows the grid number, so it stays the same when the grid goes to another display. Renumbering trades the sizes too (renumbering, below).
- Splits inside a cell are remembered as ratios, so a grid is laid out again to fit the size and shape of the display that shows it, and the splits stay the same when it goes to another display.
- There are at most 9 grids (there are nine number keys). With more than nine displays, the ones beyond get unnumbered grids that are handled only with the buttons of the overview.

### Default grid

- At startup and on plugging in, each display receives one grid of its own. The main display gets grid 1, and the next display gets the smallest number not yet in use.
- If a grid that belonged to this display before still exists, no new one is created and the display gets that one back (giving back, below).

### Empty grids disappear

- A grid with no windows that no display is showing disappears at once. How it came to exist does not matter.
- Reason: if an empty grid that is not shown remained, its number would stay tied to another display, and Mod+N would go to an unrelated display instead of creating a grid on the focused display.
- A grid that a display is showing remains even when empty. A grid that the session will return windows to waits until those windows arrive or restoring is given up.

### Unplugging and giving back

![A tablet that has grid 1 and a monitor that has grids 2 and 3. When the monitor is unplugged, the tablet keeps showing grid 1 and holds grids 2 and 3 as grids that are not shown. When the monitor is plugged in again, those grids go back](../figures/display-unplug.en.svg)

- **Unplugging**: the grids of the unplugged display go, with nothing inside them changed, to a remaining display (the display that has the keyboard, or the main display if there is none) and stay there as grids that are not shown. They are shown with Mod+N or the overview buttons.
- If the keyboard was on the unplugged display, it returns to the main display (the next display if the main display was unplugged).
- If the keyboard was on a display that was turned off or made a mirror in the settings, the grid that display was showing is **shown as it is** on the receiving display and the focus goes with it. This is to keep the confirmation window for the arrangement change from disappearing with that display and becoming impossible to press. The grid the receiving display was showing is remembered and shown again when the display that was turned off is turned on again.
- **Giving back**: each grid remembers its original display (EDID). When the same display is plugged in again, the grids that were held for it go back by themselves, and that display shows the grid it was showing before it was unplugged. If the display that held them was showing a grid that went back, it shows the one of its own grids that was shown last, or its first grid if there is none.
- **Handing over**: the only way to move a grid to another display is the overview (below). The display it is handed to becomes the new original display, so it does not go back after that.

### Session

- The grids and their windows, the size and original display of each grid, and the grid each display was showing (including displays that were not plugged in) are kept in [state restore](grid.en.md).
- After logging in again, windows go to their grids as they arrive, and a grid goes to its original display if that is plugged in, and is otherwise held as in unplugging. A plugged-in display shows the grid it was showing again.
- The main display returns to its last grid only with `grid.start = "last"`, and otherwise stays on its default grid. An restart in place returns to the last grid regardless of the config.

## A shell per display

- The top bar, the dock, the overview and whole, home, the empty cell cover, the control center and the notification center exist on each display and handle the grids of that display. They can be used with mouse and keyboard too.
- View state (the scroll and expanded groups of a panel, the menus and sliders of the control center) is separate per display. The notification list, banners and system values are one, seen together.
- **Top bar**: when a display has two or more grids, it shows a number and a small grid for each grid and brightens the current grid ([Top bar](top-bar.en.md)).
- **Pressing the top bar with the mouse** opens on that display: the right is the control center, the middle is that window if it is a window icon and otherwise the notification center, and the left is home. This is because the mouse cannot pull it down. Nothing opens on hover.
- Banners and the volume and brightness indicators come out on the display that has the keyboard. The login screen comes out on all displays in the same state ([Lock and login screen](lock.en.md)).

### The overview's grid buttons

- The overview has rows of grid buttons on each display. The first row is the grids of this display and "+" (new grid), and below it there is a row of grids for each other display. With two or more displays, the display name is written at the front of each row.
- Pressing: a grid of this display is shown here, and a grid of another display is shown there and the keyboard goes there (the same as Mod+N). "+" creates a new grid and shows it here. This is how a grid is created on a touch-only device.
- Changing grids in the overview stays in the overview. Only actions that clearly go to a window or a cell leave the overview.
- Dragging and dropping a tile on a button sends the window to the current cell of that grid. Dropping on "+" creates a new grid and puts it there.
- **Handing over**: pressing a grid button and dragging and dropping it on the row of another display hands that grid over, and dragging a button of another display to this row brings it here. A grid that is handed over is shown at once on the display that received it, and the keyboard stays on the side that handed it over. The reason it is not handed over by dragging to the other display's screen: a pointer or finger that is pressing the shell does not leave that display.
- **Renumbering**: picking one of 1 to 9 in the grid menu ([Overview](overview.en.md#grid-buttons)) gives the grid that number. If a grid has that number, the two trade numbers.
  - Windows, cells, the display a grid belongs to and its original display, and the grid shown stay as they are; only the numbers change. Mod+N and the top bar follow the new numbers.
  - The two `grid.size_N` settings are traded too, so that a grid meant only to get another number is not laid out again at the new number's size, moving windows between cells.
  - The numbers written in preset files are not changed. A preset holding several grids goes to those numbers when it is opened.
- **Opening on all displays together** (`overview.all_displays`, on by default): when the overview opens on one display, the other displays open it too, and when it is left they leave together. The stages between the overview and whole are followed together too. The focus is not moved.

## Main display

- It is the built-in panel (eDP, DSI, LVDS) if there is one, and otherwise the display connected first.
- It is the display that does not move in the arrangement, and it receives grid 1.
- Shell screens are not tied to the main display. Auto-rotation and `display.scale` belong to the **built-in panel**, not to the main display: this keeps the first monitor of a desktop without a panel from receiving the panel's scale.

## Touch

- A display that a touchscreen is mapped to is a touch display. There may be none, or several.
- **Mapping**: a built-in touchscreen (one that is not USB) is mapped to the built-in connector, and an external (USB) touch device to the display that `touch.output` points to (a connector name or part of the EDID), or to the first display that is not built in if there is none. If there is nowhere to map to, it is the main display.
- **A touch belongs to the display it lands on.** Swiping between cells, edge gestures, seam drags and moving tiles act only on the grid of the display that was touched.
- When a touch lands, that display becomes the focused display. It does not change while even one finger is down: if more fingers land on another display, they belong to the display that was touched first.
- The bottom handle and the keyboard edge indicator are drawn only on touch displays. The hint on the empty cell cover is also "Swipe up" on a touch display and "Click" elsewhere.
- Sizes that the shell sets in mm (finger thresholds, targets, gesture distances) are measured with the physical size that the display reports. This is to keep 1 mm from being inflated on a large monitor. A panel whose driver reports a wrong size is corrected with a table looked up by mode and reported size.

### On-screen keyboard

- The on-screen keyboard (OSK) appears only on touch displays: when the display that shows the grid of the window being typed in is a touch display, it appears there. Only the screen of that display shrinks to above the keyboard.
- When called by hand, it appears on the display that has the keyboard if that is a touch display, and otherwise on the first touch display.
- On a device with no touch display at all it does not appear by itself, and appears on the display that has the keyboard only when called by hand.
- When the [input pad](input-pad.en.md) is on, the keyboard appears on the input pad.

## Input and focus

- The pointer crosses between displays following the arrangement. It does not go out where displays are not connected and stays at the nearest point. Between displays of different scale, logical coordinates continue.
- **There is one focus for the whole.** The keyboard goes only where the user clearly moved it: when another display is pressed (mouse, pen) or touched, and when it is moved with a shortcut (Mod+number, Mod+Ctrl+arrow, an overview button).
- **The pointer merely crossing over does not move the focus.** If each display had its own focus and keys were sent following the pointer, keys would go to another window when the mouse crossed a border or brushed another screen, and the user could not tell which window receives the keys.
- An app on another display where the pointer is still receives hover and the wheel. Moving the focus with the keyboard leaves the pointer where it is.
- Each grid remembers its current cell and focused window (where to go on returning). But the focus indicator is drawn only on the display that has the keyboard. To leave it faintly on other displays too, use `focus.away`.
- The cursor is drawn only on the display where the pointer is. Only windows of the focused display receive the active window state (xdg activated).

## Keys

These are the ones from [Keyboard and shortcuts](keys.en.md) that concern displays.

| Key | What it does |
| --- | --- |
| Mod+1 to 9 | Shows grid N on the display that grid belongs to and moves the keyboard there. If it does not exist, creates it on the focused display. The grid does not move to the side that called it |
| Mod+Ctrl+1 to 9 | Sends the focused window to the current cell of grid N. If the grid is shown on another display the focus goes along, and if the grid is not shown only the window goes. If it does not exist it is created but not shown. With `grid.send_follows` on, a grid that is not shown is also brought to this display and the focus is put on that window. The default is off so that sending several windows in a row does not go back and forth between grids |
| Mod+Ctrl+arrow | Moves the keyboard to the display in that direction: to the window focused last in that grid, or to that cell if there is no window |
| Mod+Ctrl+Shift+arrow | Sends the focused window to the current cell of the display in that direction. It goes in splitting like a new window, and the focus goes along |

- Direction is measured between display centers, and the sideways offset counts double. If there is no display on that side, nothing happens.
- Between cells it is Mod+arrow, and moving a window inside the grid is Mod+Shift+arrow ([Grid and cells](grid.en.md)).

## Arrangement

- Displays are placed in one logical space. A monitor seen for the first time attaches to the right of the other displays with the tops aligned.
- **Keeping them attached**: displays do not overlap, and each shares a side with another display (touching only at a corner is not attached). Each display has a position it wants to be at, and if that position fits it stays there, and if it overlaps or is detached it is moved to the nearest position on a side.
- The main display does not move, and at the end the whole is shifted so that the top left of the area of all displays combined is the origin. This is because negative coordinates would not match the form that tools such as wlr-randr and kanshi expect.
- The wanted position is kept, so a position that did not fit for a moment because rotation or scale changed returns once it fits again. The settings app and the compositor use the same calculation.
- When the arrangement is changed in the settings app, it asks for 15 seconds whether to keep it, and with no answer or when revert is chosen, all displays are returned to how they were before applying.
- **Memory**: for each set of connected monitors, the arrangement (on, mode, scale, rotation, position, mirror) is remembered in `~/.config/subline/displays.toml`. A monitor is recognized by the manufacturer, model and serial number of its EDID, not by its connector name. When a remembered set is plugged in, it is applied at once without asking. For a set seen for the first time, the new monitor is turned on with the mode, scale and rotation it last used in another set (the defaults if there are none) and attached on the right, and the set is not remembered until it is applied. When the file is edited by hand, it is read again and applied to the current set.
- Configurations from wlr-output-management (kanshi, wlr-randr) are applied and remembered by the same path. The protocol has no mirror, so only the settings app (IPC) makes mirrors.

### Monitors with the same EDID

- The two screens behind an MST hub have EDIDs that are identical to the byte. An MST connector appends the port path to the id, so the same screen has the same id whichever port the hub is plugged into. The original display of a grid uses the same id, so each MST screen gets its own grids back.
- Two identical monitors that are not MST (the same model without serial numbers on two ports) are matched one by one, in connector name order, to the entries of that id in the remembered set. The grids of these two cannot be told apart.

## Extend, mirror, external only

With two or more displays, the mode is chosen in the arrangement of the settings app. The mode is not stored separately and is read from the settings of each display.

| Mode | What it does |
| --- | --- |
| Extend | Turns on all displays, undoes mirrors and attaches them |
| Mirror | Turns on the main display and makes all the others its mirror |
| External only | Turns off the built-in panel and turns on the monitors. It exists only when there is a built-in panel |

**Mirror**

- A display that is a mirror shows the frame of the display it shows (cursor included) whole, in proportion, in the middle, and what is left over is black bands.
- A mirror has no position in the arrangement: it has no grid, no shell, and no area that pointer and touch reach, and it is not visible to clients as an output. So when a display becomes a mirror, its grids go to a remaining display as in unplugging, and return when it stops being a mirror.
- Only a display that is on and has a position of its own can be shown (there is no mirror of a mirror).
- The built-in panel does not become a mirror: the panel's touch would have nowhere to go. When a touch monitor is a mirror or is off, its touch is dropped.
- Switching to a mirror and back does not touch the connector (there is no modeset). If the display that was being shown is unplugged, the mirror shows the main display and then follows the arrangement of that set.

**External only**

- This is the arrangement with the built-in panel off. Panel touch is dropped and the sensor rotates nothing.
- The panel's grids go to a monitor and become grids that are not shown, and go back when the panel is turned on.
- One display is always on, so when the monitor is unplugged the panel turns on.

## Changing modes and failure

- Changing a mode modesets **only that display**, and the other displays, the panel in particular, keep drawing as they were.
- When a mode fails, the display stays in the mode it was in, or is turned on in its preferred mode if it was being turned on, and the requester is told of the failure.
- A mode is tested with the buffer that frames will actually use. This is because a test with another buffer can pass and the first frame then fail, leaving the display on and black. If that buffer does not work, lighter buffer layouts (X-tiled, then linear) are tried in turn, and the same is done when the first frame fails.
- **Making room**: if a monitor does not turn on, the built-in panel that is on makes room and it is tried again. First the panel is drawn with a lighter layout, and if that is not enough it is lowered to the next smaller mode. The reason: on some GPUs (Intel gen9) all displays share one display buffer, so while a 4K panel draws with a compressed layout there is no share left for a large monitor to turn on. The choice is for the plugged-in monitor to turn on, even if the built-in screen is lowered a little. An arrangement that turned on this way is remembered for that set.
- The mode of a display that is already on is changed first, and a new display is turned on after that one has shown a frame. This keeps the kernel from miscounting a display that is off while being rebuilt and pushing the new display out.
- When the number of displays goes down, a display that was drawing with a lighter layout returns to its original layout. A lighter layout uses more memory bandwidth, so performance is chosen over a brief flinger.
- A display that is turned off is the same as one that is unplugged, so its grids go to a remaining display and return when it is turned on again.

## Scale

- Apps are told through fractional-scale. A window receives the scale of the display it is placed on.
- The scale of the **built-in panel** is `display.scale` (`--scale` on the command line comes first). If it is not in the config, it is chosen from the density of the panel: below a 13.5-inch diagonal (tablets held in the hand and viewed up close, small laptops) it is 1 per 200 ppi, and above that it is 1 per 110 ppi like a monitor, rounded to steps of 0.25 and within 1 to 3. If the size is unknown it is 2. The value in the file always wins.
- The scale of a **monitor** is remembered in the arrangement, and is first chosen as 1 per 110 ppi (steps of 0.25, 1 to 3).
- The range is 0.5 to 4 for monitors and 0.5 to 3 for the built-in panel.
- **A scale below 1** fits more on the same screen (for desktops used with a mouse). Supersampling, which draws to a large buffer and shrinks it, is not done: apps that know fractional scale draw in physical pixels and are sharp.
  - The shell draws in logical pixels and gets smaller along with it, but finger targets are measured in mm, so the area to press stays the same.
  - The cursor does not shrink below its on-screen size at scale 1 ([Screen color and ease of viewing](color.en.md)).
  - X11 apps draw in physical pixels, so at the same font size they look larger than Wayland apps.
  - Some apps cannot draw below 1. Electron (VS Code) and some Chromium builds draw their buffer in physical pixels but do not give its logical size through the viewport, so the window fills only the scale's share of its tile.
    - When a window told a scale below 1 draws a surface that matches the size it declares times the scale, that window alone is told scale 1. It draws at its logical size and is shrunk, a little soft, but it fills its tile.
    - The mark stays until the window closes. When the display's scale changes, that window is still told 1 or more, and the popups it opens later are told 1 too.
- A mirror draws at the scale of the display it shows, and only remembers its own scale for when it stops being a mirror.
- A scale changed on the display page of the settings app goes through the 15-second confirmation. The display detail of the control center changes it one step at a time above 1× without confirmation ([Control center](control-center.en.md)).

## Rotation

- Auto-rotation is done **only by the built-in panel**. The rotation of a monitor is remembered in the arrangement and the default is none. When the built-in panel is off, the sensor rotates nothing (a monitor that has become the main display is not rotated). When the panel turns on again, it turns on in the sensor's orientation at that time.
- The orientation is taken as the name that iio-sensor-proxy decides (which side is up). Whether we set the thresholds and the response time ourselves is not decided ([Open questions](open-questions.en.md)).
- **When the sensor is followed** (`display.auto_rotate`)
  - `tablet` (default): followed only while the device is used as a tablet. A device with a tablet-mode switch follows while the switch is on (the keyboard is detached or folded back), and a device without one cannot tell the difference, so it always follows. A Bluetooth keyboard does not change the posture.
  - `always` follows even when there is a keyboard that can be typed on, and `never` does not follow.
- When it stops following, the built-in panel returns to its default orientation. Meanwhile the accelerometer is released, and when it follows again it rotates to the first value after claiming it again.
- **Rotation lock** (a control center tile, a button on the [lock screen](lock.en.md#unlocking)) sits on top of that: a locked screen stays as it is when the posture changes. It starts unlocked, and the locked orientation is kept in the session.
- It does not rotate while a finger or a pen is down, and rotates a little after it is lifted. This keeps what was being pressed from rotating away under the finger.
- The default of the **rotation animation** (`display.rotation_animation`) is none: a rotating screen looks awkward. With `turn`, the old screen and the new layout rotate together at their original size, as on Android (the scale of the content does not change and the corners outside the panel are cut off). The start is delayed briefly until apps redraw at the new size, and shell gestures are blocked while it turns.
- The direction of a split is decided by the shape of the tile, so when the screen rotates the splits inside the cells rotate with it ([Grid and cells](grid.en.md)).
- Rotating the panel through IPC or wlr-output-management accepts only the four orientations and refuses flips.

## Screen power and the lid

- Screen power (the power key, no input) turns all displays off and on together.
- When the **lid** is closed and another display that shows its own picture (a mirror of the built-in panel does not count) is on, the built-in panel is turned off. It works the same way as external only but is temporary: when the lid is opened the panel is turned on again, and this is not remembered.
- If a monitor is plugged in with the lid closed, the panel is turned off then, and when the last monitor is removed it is turned on again. When there is no other display, `power.lid` of [Power](power.en.md) takes over.
