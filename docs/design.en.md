# subline design

subline is a touch-first Linux desktop environment. The compositor, the window manager and the shell (top bar, dock, home, overview, on-screen keyboard, lock screen) are one program, and a settings app sits beside it. An 8.8-inch tablet (Lenovo Legion Tab Y700, 5th generation) is the reference device, and it is also used on 2-in-1s such as the Surface Pro and on desktops with a keyboard and a mouse. It is built on Smithay (Rust).

There are two central ideas. Shell gestures follow the finger one to one. Windows are placed on a grid of screen-sized cells, and the windows in a cell are tiles that split the cell.

What the design documents say is the current behavior. Numbers are starting values and can be changed in the config (`subline config schema` shows the description, unit, range and default of every setting). What is not decided yet is in [Open questions](design/open-questions.en.md).

## Principles

They are what decides when decisions conflict.

1. **Content-first chrome.** By default the only UI the compositor draws is the bottom handle and the top bar, and both can be hidden. It draws no window decorations (SSD). A header bar that an app draws itself (CSD) is the app's UI. The exception is the one row of the [drawer](design/drawer.en.md).
2. **Physical intuition.** Shell gestures follow the finger one to one and can be caught again in the middle of an animation. The motion after release is a spring that carries on the finger's speed.
3. **Separate roles.** Work (the cell view), overview (managing open windows) and home (starting something new) show none of each other's elements once arrived. Overlap during a transition is fine.
4. **Logical directions.** Up, down, left and right are directions under the current screen rotation. No gesture is defined by physical direction.
5. **Consistent input.** The same number of fingers means the same thing over any app. Conveniences that conflict with this principle are used only when turned on.
6. **Configurable.** Behavior, feel included, is open to configuration, so that users can make the device their own (with the help of an agent).
   - The defaults are the product. The experience must be complete without touching anything, and configuration must not become a way to hand the finishing over to the user.
   - Every setting carries a description, unit, range and default as a schema. For the user it is documentation, for an agent it is the basis for editing.
   - The config is the single file `~/.config/subline/config.toml`, and when it is saved it is read again and applied at once. An unknown key or a value out of range is left at the default with a warning.
7. **Spatial stability.** What the user did not touch does not change. When a new window opens or a window closes, the windows and splits of the other cells stay as they were. The only exceptions are temporary changes that undo themselves (the on-screen keyboard pushing a window) and the tiles of a cell giving up and getting back their place when a window opens or closes in it ([Grid and cells](design/grid.en.md#spatial-stability-and-its-exception)). The reason is in [Why a grid](design/why-grid.en.md).
8. **Thumb reach first.** Frequent shell actions must be able to start where the thumbs reach while both hands hold the device. Actions that need a hand to move are limited to the rarely used ones.

## Design documents

**Background**

- [Why a grid](design/why-grid.en.md): where subline stands among window management models, the failures of floating and of automatic placement

**Input**

- [Input ownership](design/input.en.md): who receives touch, keys and focus, the pen, the mouse and the touchpad
- [Gestures](design/gestures.en.md): the twelve edge zones, three and four fingers, the decision, haptics
- [Common interaction](design/interaction.en.md): scrolling, springs, long press, the wheel, Esc
- [Keyboard and shortcuts](design/keys.en.md): the symmetry of actions and shortcuts, function keys, switching windows
- [Languages and typing](design/languages.en.md): choosing languages, methods, candidates, the conversion engines of Japanese and Chinese
- [On-screen keyboard](design/osk.en.md): layouts, Hangul, external input methods, customizing
- [Symbols and emoji](design/symbols.en.md)
- [Hanja conversion](design/hanja.en.md)
- [Input pad](design/input-pad.en.md): the touch screen as a keyboard and a touchpad when an external display is connected

**Windows**

- [Grid and cells](design/grid.en.md): tiles, moving, restoring state
- [Arrangement](design/arrangement.en.md): reading the arrangement of the grids as a document and changing it at once
- [Multiple displays](design/multi-display.en.md): ownership of grids, focus, placement, modes, scale, rotation
- [Drawer](design/drawer.en.md): keeping one window outside the grid and pulling it out from an edge
- [Picture-in-picture](design/pip.en.md): the browser's video window in a corner
- [Fullscreen](design/fullscreen.en.md)

**Shell screens**

- [Top bar](design/top-bar.en.md)
- [Notification center](design/notifications.en.md): notifications, tabs (calendar, timer, system, media, tray), the ongoing strip
- [Control center](design/control-center.en.md): tiles and detail, the power menu
- [Bottom edge and dock](design/bottom-edge.en.md)
- [Home](design/home.en.md): launcher, search, command palette, empty cells
- [Overview](design/overview.en.md)
- [Tour](design/tutorial.en.md): learning by doing on the shell

**Drawing and color**

- [Frames](design/frames.en.md): frame pacing, VRR
- [Screen shaders](design/shaders.en.md)
- [Screen color and ease of viewing](design/color.en.md): night light, color filter, automatic brightness, text size, reduce motion
- [Looks](design/looks.en.md): the colors of the whole shell and the shapes of its parts
- [Cursor themes and settings per mouse](design/cursor.en.md): a cursor that moves and rests, making a theme, exporting to other systems, values, cursor and buttons per mouse

**Power and session**

- [Power](design/power.en.md): the state machine of screen, lock and sleep, power saver
- [Lock and login screen](design/lock.en.md)
- [Session](design/session.en.md): the session environment, the output of launched apps, not relying on the distribution

**Exchanging with the outside**

- [Wayland protocols](design/protocols.en.md)
- [Portal](design/portal.en.md): choosing what to share of the screen, inhibiting sleep, global shortcuts
- [Screen capture and color picker](design/capture.en.md)
- [Clipboard history](design/clipboard.en.md)
- [Drag and drop](design/dnd.en.md)
- [Remote access](design/remote.en.md)

**Tools**

- [IPC](design/ipc.en.md)
- [Agents](design/agents.en.md): an AI agent arranging windows and showing its work through the user's CLI
- [Settings app](design/settings-app.en.md)
- [Printers](design/printers.en.md)

**Ahead**

- [Open questions](design/open-questions.en.md)
- [Roadmap](design/roadmap.en.md)

How the code is divided is in [Code structure](architecture.en.md), tests are in [Testing and verification](testing.en.md), and installing is in [Install](install.en.md).
