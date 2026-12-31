# Keyboard and shortcuts

[← Design](../design.en.md)

This covers the shortcuts of a physical keyboard, function keys, window switching, and how apps inhibit shell shortcuts. The order that decides where a key goes, and key remapping, are in [Input ownership](input.en.md).

## Action layer

Every shell action goes through one action layer. Gestures, shortcuts, edge zones and IPC call the same actions, and a shortcut plays the animation along the same path as "a gesture carried through to the end". So what is done with a key and what is done with a finger end up looking the same.

## Bindings

- Shortcuts are defined by the binding table (key combination → action). There is only one set of default shortcuts: a keymap that uses IJKL as directions, and the table below is it. There are no presets to choose from: other keymaps are made by the user by overriding.
- `"Mod+Shift+J" = "move-tile-left"` in `[keys.bind]` is laid over the defaults. A value is the name of an action, `spawn:<command>`, `cell:<n>`, `grid:<n>` or `send-to-grid:<n>`, and `"none"` unbinds a default shortcut.
- Letter keys are case-insensitive, and Shift is written separately. Combinations without Mod (`"F11"`) can be bound too, and that key does not go to the app.
- `Mod` is `keys.mod` (Super by default). With `alt`, Alt stands in for Mod, and a combination bound with Super+Alt becomes a single Alt.
- The list of bindings can be read over IPC, so a cheat sheet can be made ([IPC](ipc.en.md)).

### The shape of the default shortcuts

- **Directions**: Mod+IJKL and the arrow keys move. Adding Shift takes the window along, adding Ctrl focuses the display on that side, and adding Ctrl+Shift sends the window to the grid of the display on that side.
- **Numbers**: Mod+1 to 9 is a grid, and Mod+Ctrl+1 to 9 sends the window to that grid.
- They follow **symbols and familiar positions**: Mod+-/= for the tile share, Mod+F and F11 for fullscreen (F11 as in browsers, Mod+F for keyboards where F11 is hidden behind Fn), Mod+E for files (as in Windows Explorer), Mod+Return for the terminal, Mod+Q to close, Mod+, for the settings app.
- **Mod+Space is home.** There is no separate launcher: home, where apps are listed with icons and typing filters right away, does exactly what a launcher does.

| Action | Gesture | Shortcut |
| --- | --- | --- |
| Left/right (the next tile, and the next cell from the end of the cell) | Three fingers left/right (the next cell) | Mod+J/L, Mod+←/→ |
| Up/down (the tile above or below, and the cell above or below from the end of the cell) | Three fingers up/down (the cell above or below) | Mod+I/K, Mod+↑/↓ |
| Move taking the window along (swap places with the next tile, and to the next cell from the end of the cell) | Long press a seam and drag, long press a tile in the overview and drag | Mod+Shift+IJKL or arrows |
| Show grid N (on the display that grid belongs to, or created on the focused display if there is none) | The grid buttons of the overview | Mod+1 to 9 |
| Send the window to grid N | Drop a tile on a grid button in the overview | Mod+Ctrl+1 to 9 |
| Hand a grid over to another display | Drag a grid button to another display's row in the overview | — |
| Focus the display on that side | Press or touch that display | Mod+Ctrl+IJKL or arrows |
| Send the window to the grid of the display on that side | — | Mod+Ctrl+Shift+IJKL or arrows |
| To the default cell (the middle cell) | — | Mod+H |
| Toggle the dock | Short drag from the bottom | Mod+D |
| Home | Long drag from the bottom | Mod+Space |
| Overview (again for whole, then the cell view) | Pull down from the top left, four fingers up, four-finger pinch in | Mod+O |
| Toggle whole (directly from anywhere, and to the cell view from whole) | — | Mod+Tab |
| Go out one level in the overview (`overview.esc`) | — | Esc |
| Notifications | Drag from the top middle | Mod+N |
| control center | Drag from the top right | Mod+C |
| Request to close the window | The X in the tile's name row in the overview | Mod+Q |
| Cycle the split ratio (tile share 1/3, 1/2, 2/3) | — | Mod+R |
| Grow/shrink the tile (by 1/6) | Drag the seam between tiles | Mod+=/- |
| Change the cell's tile mode (binary split, main tile) | — | Mod+Shift+R |
| Grow the tile to fill the cell, again to revert | Four-finger spread | Mod+Shift+F |
| [Float a window or return it to its tile](grid.en.md#floating-windows-in-a-cell) | — | Mod+Shift+Space |
| Open a floating terminal | — | Mod+Shift+Enter |
| Turn fullscreen on and off ([Fullscreen](fullscreen.en.md)) | — | Mod+F, F11 |
| Toggle the on-screen keyboard | Swipe inward from the lower right zone | — |
| Edge mode ([Choosing by keyboard](gestures.en.md#choosing-by-keyboard)) | Swipe from an edge zone | Mod+A |
| Switch to recent windows (below) | — | Alt+Tab, Alt+Shift+Tab |
| Open and close the drawer ([Drawer](drawer.en.md)) | Swipe from the edge zone the drawer is bound to, the drawer icon of the dock | Mod+\` |
| Put the tile into the drawer, take the drawer's window out as a tile | Drop a tile on the drawer's place in the dock in the overview | Mod+Shift+\` |
| Screenshot, window screenshot, pick a color ([Screen capture](capture.en.md)) | — | Print or Mod+Shift+S, Alt+Print or Mod+Shift+W, Mod+Shift+C |
| Clipboard history ([Clipboard history](clipboard.en.md)) | — | Mod+V |
| Symbols and emoji ([Symbols and emoji](symbols.en.md)) | — | Mod+. |
| Next input language ([Languages and typing](languages.en.md#switching)) | Tap the language's name in the top bar | Mod+Ctrl+Space |
| Convert to Hanja ([Hanja conversion](hanja.en.md)) | — | The Hanja key, Mod+Shift+. |
| Power menu ([Power](power.en.md)) | The power button of the control center | Mod+Esc |
| Turn the screen shader on and off ([Screen shaders](shaders.en.md)) | — | Ctrl+Alt+Shift+Esc (fixed) |

- Actions with "—" in the gesture column can also be bound in `[gestures]` or `[edges]` ([Gestures](gestures.en.md)).
- There is no separate shortcut for locking. Locking is done from the power menu.

### Terminal

`terminal` (Mod+Return) opens the terminal set by `launch.terminal` in a tile. `floating-terminal` (Mod+Shift+Enter) opens the same terminal above the current cell's tiles.

If `launch.terminal` is empty, subline looks for `$TERMINAL`, `xdg-terminal-exec`, and then the known terminals in PATH, in that order. This avoids relying on distribution-specific commands. Terminal apps opened from home, and "Run in terminal" of home, open with the same terminal. How a command is passed differs for each known terminal, and for unknown ones it is `-e`.

## Function keys

The function keys of laptops and keyboards are system keys, like the device's power and volume buttons ([Input ownership](input.en.md)). They do not go to apps, and they are the same whichever keyboard they come from. When held, they continue one step every 0.1 seconds after the key repeat delay.

Volume and media keys are listened to even while the screen is off (music keeps playing behind the screen). Brightness keys do nothing on a screen that is off, and other keys only turn the screen on ([Power](power.en.md)).

| Key | What it does | What is shown |
| --- | --- | --- |
| Volume up, down, mute | Volume of the default output by 5%, mute | Volume OSD, a sound effect after release (`sound.volume_feedback`) |
| Brightness up, down | Backlight of the built-in panel by 5% (the same path as the control center slider). It stops at 1% ([Screen color](color.en.md)) | Brightness OSD |
| Brightness cycle | The next stage of 25%, 50%, 75%, 100% | Brightness OSD |
| Microphone mute | Turns mute of the default input on and off | Microphone OSD |
| Play/pause, next, previous, stop | To the active MPRIS player (the one chosen in the media tab comes first) | None |

- What the brightness keys change is the backlight of the built-in panel alone. When auto brightness is on, the amount changed with the keys is added on top of the lux curve. Brightness of external monitors (DDC/CI) is not done.
- The OSD appears briefly at the top center of the display that has keyboard focus, and fades out. Pressing a key again while it is up continues in place, and the bar glides with a spring to the new value (pressing quickly carries the velocity). The number is the new value at once. Pressing a brightness key while the volume OSD is up leaves the pane as it is and changes the picture and the number. Under reduce motion it only appears.

## Window switching

`cycle-windows` (Alt+Tab) and `cycle-windows-back` (Alt+Shift+Tab) select windows in the order they most recently had the keyboard.

- On the first press, a window row (app icons and titles) appears in the middle of the screen, with the window used just before selected. While held, Tab is next, Shift+Tab or ← is previous, and → is next. The selection marker slides between the cards.
- Releasing the modifier that was held (Alt, or the modifier of the combination that action is bound to) goes to the selected window: it shows that window's grid, goes to the cell, and returns to the cell view. Enter selects too. Esc only closes. While the row is up, other keys do not go to the app.
- On closing, it closes right at the key: the next key goes to the app, and the row shrinks and fades after that.
- If bound without a modifier or called over IPC, it goes directly to the window just before, without the row.
- The list is the windows of all grids and displays. Windows that never had the keyboard are appended at the end in grid order. The row is drawn on the display that has keyboard focus.
- With `keys.mod = "alt"`, Alt+Tab is Mod+Tab (toggle whole).
- There is no way to select in the row with a finger or the pointer. Touch has the overview.

## Inhibiting shortcuts

Remote desktop or virtual machine windows can take the shell shortcuts for themselves with keyboard-shortcuts-inhibit.

- A request is always granted. While that surface has the keyboard and the display shows the cell view, bindings (Mod combinations, F11, Alt+Tab) and the built-in Hangul composition are skipped and keys go to the app as they are.
- While the overview, home, a panel or edge mode is visible, the shell sees keys first.
- Keys that cannot be inhibited: VT switching, Ctrl+Alt+Backspace, Ctrl+Alt+Shift+Esc (the screen shader, also under the lock), the device's power and volume buttons and the function keys. These are handled before shortcuts in the key path. The shader key is not inhibited because a shader that made the screen unrecognizable must always be possible to turn off. Shell gestures of touch and the touchpad stay as they are too.
- There is no key that withdraws the inhibit. The inhibit ends when the app releases it or focus leaves that window.

## App shortcuts

Apps bind keys through the portal's GlobalShortcuts and listen even without focus (microphone mute of a call app, start and stop of a recording app, [Portal](portal.en.md)).

- It is decided without asking: the key bound before, or else the key the app asked for when it does not overlap with subline's bindings, another app's keys, or system keys. Keys without Ctrl, Alt or Mod are accepted only for F1–F24.
- In the key path, they come after subline's bindings, the window switcher row and the screen sharing chooser, and before open panels, shell text fields and apps.
- They are not listened to while locked or while a window that inhibited shortcuts has the keyboard. Keys are taken only while that app's session is alive.
- They can be seen and deleted in the settings app. Changing is not there yet.
