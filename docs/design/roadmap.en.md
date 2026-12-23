# Roadmap

[← Design](../design.en.md)

This collects work not done yet and ideas. The table at the front holds what is not being built now but must not be blocked by the current structure, and the lists after it are things to do by topic and cleanup candidates. Choices that are not decided are in [Open questions](open-questions.en.md).

## What to keep in the current structure

| Item | Content | What to keep now |
| --- | --- | --- |
| AI integration | An MCP server on top of IPC, features that use window content such as screen summaries, and their privacy boundary | The path agents use is the user's one CLI ([Agents](agents.en.md)) |
| Opening haptics | Apps and agents play vibration by pattern name. The same interface on other devices that have a vibration motor | Haptics stay one interface of pattern names ([Gestures](gestures.en.md)) |
| Launcher extensions | Plugins attached to home search (user tools such as a settings GUI) and extras (calculation, making QR codes) | Home search results are a list that also holds items other than apps |
| Home extensions | A widget contract, places for things like scripts, container status and server monitoring, an app market (Flathub metadata) | The widget place stays a separate, detached part |
| Sharing feel profiles | Sharing and importing sets of settings | The config is one file and comes from one schema |
| Input extensions | Swipe typing, alternative Hangul layouts, pen-only features | Touches on the on-screen keyboard go through the gesture engine |
| Crash resilience | Apps attach again even when the compositor restarts (session recovery). This removes the root of the worry about a self-made shell | State restore ([Grid and cells](grid.en.md)), restart in place ([Session](session.en.md)) |

## Widgets made by the user

Not done now. What is wanted is a way to add and change widgets such as the resource monitor of the top bar without changing code. The ways that exist now are the config, look files (colors and parts, [Looks](looks.en.md)), replacing the bar with another shell's (turn the top bar off and use layer-shell), and IPC. The layout and content of the built-in screens are not open.

How others do it:

| Approach | Examples | Cost |
| --- | --- | --- |
| Code that runs inside the shell | GNOME Shell extensions (JS), Plasma widgets (QML), DankMaterialShell plugins | It comes cheap because the shell sits on a scriptable UI toolkit. It is one process, so it can kill the shell, it is tied to the shell version, and it has all the session's permissions |
| A process that runs separately | COSMIC applets (they draw their own window and the panel embeds it) | It is isolated. It needs a protocol for embedding, and every applet is a process |
| A script gives only data | Waybar's custom modules, i3bar, SketchyBar | Only what the bar knows how to draw (text, pictures, values) is possible. A few lines in any language are enough |
| The user builds the bar | eww, AGS, quickshell | It is the work of making a new shell |

Code that runs inside the shell does not fit. subline draws directly in Rust, so a script runtime and a drawing API would have to be made anew and kept compatible.

When it is done, it is built up from the small things:

1. **Script items**: The config states a name, a command, an interval (with a lower limit) or a command that keeps emitting, and what happens on press. The command emits one line of text or a small JSON (text, picture name, status color, a value from 0 to 1), and subline draws it with the current look. There is also a way to push (set an item's value with `subline msg`). The built-in items of the right-hand group of the top bar go into the same list, which decides their order and presence. This matches the [rule of the structure](../architecture.en.md) that user customization is done with data or outside clients, not drawing code, and it fits in any look.
2. **Widgets composed of parts**: An item chooses parts of the look (a bar, a row of dots, a small graph, a large number), and defines as data the card (rows and buttons) that opens on press. It is the same approach as the user styles of the lock screen.
3. **Embedding the surface of an outside process**: The widget draws anything as a Wayland client, and subline places that surface in the top bar or a panel. It does not follow the look, and protocols for size and input have to be newly defined.

A user tab in the notification center is a candidate for the same approach. Tabs are declared in one table, so one tab that uses 1 and 2 (data emitted by a command, as rows and buttons) can be added as one row of the table. This is looked at when a need arises that the built-in tabs cannot meet.

## Things to do and ideas

### Input

- **Two-finger left/right fallback**: With a profile turned on per app (all off by default), the shell takes two fingers left/right and gives it to the app. Method A synthesizes `Alt+Left/Right` keys (no animation). Method B turns it into touchpad two-finger scrolling (`axis_source=finger`) to draw out the app's own history navigation animation. Whether B actually works in apps such as Firefox can only be known by building and using it. Why a conditional fallback does not work is in [Input ownership](input.en.md).
- **Pen haptics**: For devices with no motor in the body but one in the pen (Surface Slim Pen 2), haptics get one more device kind (a socket that sends pattern names to a pen helper). The pen's haptics are reached only through BLE HID output reports (root, hidraw), and clicks work but continuous waveforms are weak. It is done once continuous waveforms work and the helper gets out of root. If done, it sounds only for actions done with the pen while the pen is near the screen.
- **Reactions of the cursor**: a pressed picture while pressing, growing when shaken, tilting with speed. Cursors that apps draw and the forms of other systems have none of this, so it works only for the cursor the shell draws.
- **On-screen keyboard**: Swipe typing, alternative Hangul layouts such as Cheonjiin, a floating keyboard.
- **What remains of keyboard shaders**: Reporting compile failures to IPC and the settings app, choosing a shader and sliders for its parameters in the settings app, a battery notice for `animate = "always"`, stopping under reduce motion.
- **What remains of external input methods**: A virtual keyboard with its own keymap, pointer input on input method popups, matching the Hangul/English indicator of the on-screen keyboard to the input method's state.
- **Input pad**: Scroll inertia, two-finger pinch (zoom in apps), dimming when untouched for a long time, several touch displays (now only the first touch display).
- **Tiles**: In a cell with only one window, keeping the window in the middle at a set ratio (on very wide monitors; this works in the one place where the layout shrinks the cell area), making the size of the middle zone used when dropping a tile a setting (now the middle half, horizontally and vertically).
- Choosing in the **window switcher row** with a finger and the pointer. The flow is pressing while Alt is held, so it is worth little.
- **Esc in the tour**: The conflict with steps that use Esc has to be resolved.

### Shell screens

- **Home commands**: As in VS Code's quick open, just typing text gives files, `>` commands, `:` go to line, `@` symbols, `?` the list of prefixes. There is a lot to design, so it was postponed, and today's `>` palette stays as it is. What came to mind: path lookup with `/` and `~`, recent files (`recently-used.xbel`), indexes (localsearch, plocate).
- Changing an app's category from the app menu of home.
- **Tour**: A test that replays gestures to see whether the gesture a card describes is that action (now it passes with keys), a picture test that checks that text fits inside the card, showing only one "how" matched to the user's last input (touch or keyboard), a way to do fill the cell (`maximize-tile`) and default cell (`focus-default-cell`) with fingers.
- **Scenery and windows of the overview**: Keep the background of the overview separate from home. One picture spread over the whole grid (the whole shows between the cells, and the background flows when switching), a mode where empty cells are open windows (the wall is the overview picture, and the home picture is beyond the empty cells), parallax. To match: at the moment of entering an empty cell (zoom 1), the parallax offset has to be 0 and the picture beyond has to be the same as the home picture for it to connect. Parallax and crossfade are computed from the same values as the camera to keep the finger 1:1. It was built once, but the effect fell short of expectations and it stopped. Whether it goes in depends on how enjoyable the effect becomes.
- **Picture-in-picture**: Showing it small in the overview, a window menu.
- A power menu on the login screen.
- **Paper look**: Fitting it to e-ink (recommending reduce motion along with it, a pure black-and-white version that uses only two gray levels as a user file), the calendar, media and tray tabs that are not yet reworked in the light version, a lock look for paper (also possible as a user style).
- **Glass**:
  - When to redraw: Now the glass area is drawn anew every frame. Make it draw only when the pane moves, when an element under the pane produced damage that overlaps the pane, or when the material reads time. A headless GPU test looks at the pixels after a window under the pane changed.
  - Cost: Add glass scenarios to bench (panel tabs, notifications, dock, video under a pane), with a target of under 2 ms of GPU while a pane is open.
  - Inputs of the material shader: the sharp backdrop and the blurred one, `sdf(p)` and `normal(p)`, `time`, the pressed position and time, tint, the colors of the look, four free values. Names are the same as the screen shader's where they overlap.
  - Other built-in materials: `halftone` (the backdrop as dots), `phosphor` (monochrome scanlines), `prism` (chromatic aberration at the edges).
  - User materials: `.frag` files inside the look's directory. The rule that look files hold only data is relaxed for material shaders: a shader can reach nothing but the pixels of the pane, and bringing in someone else's shader is the user's responsibility. If it does not compile, a substitute material is drawn and a warning is given once.
  - Settings app: If the renderer is not GLES, show the glass look dimmed and not selectable.
  - Power saver: When the pane is at rest, use the last result, and when it moves, blur.
  - After using it: matching brightness per pane (darkening the pane and text over bright content), buttons that split and merge like water drops. Light that moves when the device is tilted is not done (the accelerometer provider only receives orientation).
- **Shaders for the shell layer** (top bar, panels and dock only): Looks can already change these, so it is not added until a need shows.

### Screen

- **Recording hung shaders**: Each pass that contains a user's shader (screen shader and glass material) gets a time limit (around 250 ms) on its GPU fence, and when it is exceeded, that shader is turned off and the hash of the file is written to the state directory. A recorded hash is run neither by the session nor by the login screen, and when the file changes it is tried again. It can be turned back on in the settings app. Before that, accepting user GLSL, showing failures and hangs, and the emergency off are split so the screen shader and materials share them. The emergency key also switches the material to the built-in material of its look. If the GPU hangs entirely, it depends on the driver's reset, so a shader that never ends is put into the DRM check to see what works on each device.
- **An emergency key for tablets without a keyboard**: Pressing both volume buttons together for 2 seconds. Changing the volume by pressing one stays as it is, and when the second button is pressed, the volume the first button changed is reverted.
- **A shader applied to one window only**: Shaders that read neighbors (blur, sharpen) are applied by drawing each window offscreen.
- **Color in the pageflip commit**: Instead of a separate blocking commit for the CTM and the LUT, carry them in the atomic commit of the pageflip to reduce commit latency (by changing the Smithay fork).
- Using GPU textures as they are for the **previews of the sharing chooser**.
- HDR and color management.
- Other behavior of external monitors (what is not in [Multiple displays](multi-display.en.md)).

### Performance and memory

- **Audio through one `pw-dump --monitor`**: Now `wpctl` is started every few seconds only while the control center or the sound detail is open. That cost is small, not enough to justify a process that stays up for the whole session. It is done if sound changed from outside has to show immediately. Then the sound area read with `wpctl` is a part of the area read with `pw-dump`, so they are merged into one.
- **The frosted empty cells of the overview on the GPU**: Now the blurred background is cut on the CPU for each empty cell while moving. Uploading the blurred background as one texture and drawing crops of it is nearly free, but round corners need a GLES-only shader element (shell elements are not tied to a renderer). frosted is used only by users who chose it.
- Baking empty cell pictures in advance while idle (the frame that bakes the first time for each new size is heavy).
- A cache of home search results, tying the overview's memo to what changed rather than to the frame, the hit-test done several times per pointer move, inotify instead of 1-second polling for the config file, looking up config by string every frame.
- Memory: an upper limit on the label cache (LRU), whether window copies (crossfade, overview thumbnails) are released right after the animation ends, `subline msg mem` also counting the offscreen textures and swapchains of the screen shader, glass and rotation.

### Outside

- **Drag and drop**: Drag and drop with X11 apps (xwayland-satellite has no XDND bridge), using shell screens as drop targets (such as dropping a file on an app in the dock).
- **Showing workspaces to outside shells**: ext-workspace (how to place displays, grids and cells on the two levels of group and workspace comes first), or having the shell's config read `subline msg events`.
- Blur behind the panes of outside shells: `ext-background-effect-v1`.
- What is worth taking from outside shells: matching GTK, Qt and the terminal together with colors extracted from the wallpaper (matugen), plugins, weather.
- A screen reader.
- **A Debian metapackage**: A `subline-deps` .deb with no files and only `Depends:` holds the packages the session relies on ([Install](../install.en.md)), so they are not removed along with another desktop when it is removed. A real .deb that includes the binaries has the problem of overwriting the greetd config (`dpkg-divert`), so it is looked at when it comes to distributing.
- **Connecting with the separate terminal project**: Arrangement restore attaching each terminal window to its own session again, showing detached sessions in home or the dock and attaching on press, states such as "waiting for input" in the dock or in notifications.
- **Connecting with the separate voice project**: The assistant handles the shell with `subline msg` and builds its guidance from `subline msg help --json`. To call it from the dock, an edge or the power key, one action (`assistant`) is added and the tour steps are changed too. Voice output (reading notifications) also belongs to that side, and the compositor does not rely on it.

### Default apps

subline's own apps to replace apps that are hard to use by touch. They are kept as GTK4 and libadwaita apps that run separately, like the settings app (`subline-settings`), and share that app's widget set (rows, lists with a search field, in-window dialogs, the minimum size a finger presses). They are not drawn inside the shell because an app must not kill the shell and must go into the drawer and tiles as an ordinary window.

- **Files** (first): Thunar, used now, is an app for the mouse, so its targets are small for touch, long press is not a menu, and several items cannot be selected with a finger. What is wanted:
  - Finger-sized rows and a grid view, path segments and places (home, recent, attached storage) at the top.
  - Long press starts selection, and after that each press adds or removes. Copy, move, rename, trash and share for what is selected.
  - Pressing opens with the default app (GIO, the same source as the default apps of the settings app). Opening with another app is in the long-press menu.
  - Drag and drop to tiles and the drawer (the use in [Drawer](drawer.en.md) of keeping the file manager in the drawer).
  - Whether the same app takes the file chooser portal (`org.freedesktop.impl.portal.FileChooser`) is looked at after that.
  - To look at first: whether directories of thousands of entries scroll under a finger without stutter with GTK4's list widgets, and what to share with the file search of home search ([Home](home.en.md)).
- **Next candidates**: An image viewer (two-finger zoom, paging), notes (the notes use of the drawer), a calculator. The terminal is a separate project (see [Outside](#outside) above).

### Settings and tools

- **Feel-level settings**: One higher-level setting that moves several physical values (such as springs, thresholds and the long press time) together (something like "snappy" and "smooth"). Now each value is separate. How it overlaps with individual values edited directly comes first.
- **Choosing the tests for the agent skill**: `tools/agent/` is under `nothing` in `tools/test-changed.toml`, so when only the skill's files change, `just check` does not run the test that checks the commands the skill calls. That test runs only in `just test`.

### Code structure

- **Display in hand**: Fingers on the overview, tiles, home, OSK, layer and lock, view switching, gestures and layout use it as a hidden argument. Moving to a shape that takes a display means moving the grid's focus and splits, the view, and cell movement together.
- **Large files and functions**: Split `displays.rs` (the list, the display in hand, grid cleanup, moving windows, coordinate conversion, IPC snapshot) and `layout_here` (recognizer setup, scrolling, OSK push, cell computation, configure, dialogs, highlight).
- **Rules as types**: Move the rules of [Code structure](../architecture.en.md) that are kept only by convention, and those that cannot be checked, into types.
- **Empty frames**: At every vblank one more frame is drawn even when nothing changed. Reduce it to "only when something changed or is moving" (after measuring on the device).
- **CTM and gamma in the atomic commit**: Now it is a blocking commit of a single property, so an interval is kept while it changes. Carrying it in the same commit as the page flip needs a way for `DrmSurface` of the Smithay fork to carry CRTC properties along.
- **Mirrored displays**: Layer surfaces, screen color when there is no hardware for it (now no shader is applied).
- **A recognizer per touchscreen**: Now there is one, so two touchscreens cannot be used at the same time.
- **Tray thread**: Only one menu is read (when the menu of another item is opened on two displays, the earlier one has only its header), and items are read in turn, so one app that does not answer holds up the other items. Named icons do not look at the user's icon theme.
- **Layout of the control center**: It is rebuilt from scratch every time the finger moves. If rows exceed a few dozen, look for a place to remember it.
- **Memory**: The temperature is read every second while the system tab is open (once every few seconds is enough). Text, pictures and icons keep CPU pixels beside the GPU texture: discarding them after upload needs the Smithay side.
- **GPU use on NVIDIA**: The proprietary driver does not tell each process's engine time through the kernel, so there is no use to show. The driver's library (NVML) could be opened at run time. It needs a device to test on.
- **The shell's accent color**: The shell's accent blue does not follow `appearance.accent` (only the focus line does). The clock and date header exists in three places.
- **Drag and drop**: Shell screens are not drop targets (such as dropping a file on an app icon in the dock). While a finger drags, Smithay's grab discards other fingers, so apps do not see them.
- **To check**: Whether `window.toplevel().unwrap()` is always true for X11 windows (xwayland-satellite) too.
- **To check**: When the reading side closes first, as in `subline msg bindings | head`, the CLI panics on a broken pipe. It should end quietly when its output is cut.
- **To check**: A drawer filled with `subline msg open <what to open> --drawer left.bottom` shows `right` in the state's `drawers[].edge` (headless, default config). A zone's drawer comes out of that zone's edge ([Drawer](drawer.en.md)).

## Cleanup candidates

Places that can shrink without changing behavior, and things that have to be decided before shrinking.

What does not change behavior:

- The "pages you go into" of the control center and the tray share only the direction and the go-back threshold as one copy, and the code that handles press, move and release exists twice. Paging sideways by one also exists four times (tabs, months, tray depth, control center depth). This code touches the feel, so it is done while comparing on the device.
- The settings app reimplements reading desktop entries (installed apps, autostart). The "app_id → app" rule is in four places.
- The lux and acceleration providers are the same file differing only in property names. logind has one thread per signal. These are device-only paths, so headless tests do not cover them.
- The tick order of the surface table, four copies of the worker thread scaffold (background, screenshot, greetd, icons), five copies of reading color strings, the battery warning timer (the provider layer already runs on every change), two identical wrapper elements (`Sharp`, `Shaded`), the skeleton of screens that take one finger exclusively (picker, capture mode, tour), three copies of pulling a panel that a finger reveals.
- The renderer's capabilities (`caps`) are written by hand. dmabuf is true even on a card without a render node.
- Rotation is held in three places (the rotation state, the output's transform, the head's transform) and matched by hand. `rotation::QUARTERS` is another name for `Rotation::ALL`.
- Pressing home in the top bar goes through a different path with a finger than with the mouse. Check whether that is intended.
- Frame callbacks and shader time are still read from `start_time`. Synthesized input events use the single `input_now`.
- Tests remain that wait by time for a pressed thing to appear (keyboard shader, move, tile tests).

To decide:

| Target | Now | Options |
| --- | --- | --- |
| Key sound settings | Seven key kinds × (sound, volume). The sound pack format does the same job | As it is / remove only the seven volumes / reduce to sound, volume and pack |
| Numeric tuning settings | `gesture.*` is a hand-matched copy of the recognizer's defaults, and there are `input_pad.*`, scattered values, and settings per look | As it is / freeze into constants (the feel is fixed at today's values) / tie together with the feel-level setting above |
| Screens with several styles | The five built-in styles of the lock screen and user styles, three system tab styles, keyboard skin shaders | As it is for now. Moving the lock's built-ins to the user style format brings no gain: to hold what the built-ins draw (cards, tiles, avatars, translated text, media buttons pressed while locked, fields that follow the keyboard), the format grows larger than the code it removes. The remaining way is reducing the number of built-ins. The system tab makes what it shows in one place and its three styles only lay it out, so adding an item does not cost more with more styles |
| `pad-log` | A logger for investigating touchpad edge scrolling is woven into the scroll path | As it is / only the summary the tests look at / remove when tuning is finished |
| IPC surface | `screenshot` and `shot` are nearly the same. `focus-window` and `clipboard-clear` are sent only by `msg`. Nothing listens to the events `window-closed` and `swipe-ended`. Blocking of test hooks exists only for some | Merge, and put the hook blocking in one place |

Not touched: merging small crates (almost nothing shrinks, and the fast tests without Smithay are lost).
