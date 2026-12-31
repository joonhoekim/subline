# Input ownership

[← Design](../design.en.md)

This decides who receives touches, keys and focus. The settings of the pen and of the mouse and touchpad are here too. The shell gestures themselves are covered by [Gestures](gestures.en.md), and common behavior such as scrolling and long press by [Common interaction](interaction.en.md).

## The owner of a touch

The owner of a touch is decided by where it starts and by the number of fingers. One or two fingers belong to the app, and three or more fingers and edges that have an action belong to the shell.

![A screen with two tiles. The top strip, the bottom strip swiped upward, and the right bottom zone swiped inward belong to the shell; one finger goes to the app and three fingers to the shell. Between the tiles is a seam strip.](../figures/touch-owner.en.svg)

| Input | Owner |
| --- | --- |
| One finger, inside the screen | App |
| One finger, on the seam strip between the tiles of a cell (5 mm) | The shell when dragged across or long pressed (seam drag, moving a tile, [Grid](grid.en.md)). A tap and a drag along the seam are the app's |
| Two fingers (tap, scroll, pinch, left and right) | App |
| Three or more fingers | Shell |
| Starting at the top edge | Shell |
| Starting at the bottom edge | The shell when swiped upward; a tap and a sideways drag are the app's ([Bottom edge](bottom-edge.en.md)) |
| Starting at the left or right edge | App. The shell when swiped inward from an [edge zone](gestures.en.md) that has an action (by default the right bottom, the on-screen keyboard) |

- **Turning the edges off**: with `shell.edges` off, a touch that starts at an edge also belongs to the app (and layer surfaces), as inside the screen. This is for when another shell takes the edges. Three or more fingers still belong to the shell.
- **Layer surfaces**: a finger that lands on an overlay or top surface of another shell belongs to that surface (overlay claims after the panels, top after the dock). It is the same in home and the overview. Bottom and background surfaces receive like an app where there is no window ([Wayland protocols](protocols.en.md)).
- **Lock**: while the session is locked, all input belongs to the lock surface.
- **Multiple displays**: a touch acts only on the shell and grid of the display it landed on, and while a finger is down that display remains the display in hand. Which display is the touch display is decided by [Multiple displays](multi-display.en.md).

## Decision

- **The top edge** belongs to the shell as soon as it is touched, and the touch is not sent to the app. The strip is the larger of `gesture.edge_mm` and the top bar height plus 1 mm, so the shell receives a press anywhere on the top bar.
- **The other edges that have an action** (bottom, right bottom) belong to the shell only when swiped inward. The width of the strip is `gesture.edge_mm`.
- A touch **inside the screen** is sent to the app and watched. If a third finger lands within the decision window (`gesture.decision_window_ms`) after the first finger, it becomes a candidate, and the moment the center of the fingers passes the move threshold (`gesture.move_threshold_mm`) the shell owns it and sends `wl_touch.cancel` to the app. The decision window is used only for when fingers land: three fingers land almost together, but they start to move much later than that.
- When the shell owns them, the shell surfaces that were holding those fingers (on-screen keyboard, dock, panel, banner, tour card, picture-in-picture, overview) let go too: a pressed key is released without being typed, and the next touch is received. The focus that the first finger moved (to the tile under it) is restored too. A finger that became a shell gesture did not press the app.
- **Touch down and movement of up to two fingers are sent to the app at once.** If they were held during the decision window and sent all together, an app that measures velocity by arrival time (Chrome) gets no inertia on a short fling. Only while three fingers are a candidate is movement held back; if they drop out of being a candidate it is sent with the original times and frames, and if the shell owns them it is discarded. So at the start of a three-finger swipe the app may be dragged for a frame or two and go back. Taps are not delayed.
- **A finger added after the decision window has passed does not become a shell gesture.** This protects the app's multi-touch manipulation and long-press drag ([Drag and drop](dnd.en.md)). A fourth finger also has to land within the same window to make four fingers; if it lands late it follows the three-finger gesture.
- **Swipe and pinch**: while a candidate, if the average distance of the fingers from their center (the spread) changes by more than `gesture.pinch_mm` and that change is larger than the movement of the center, it is a pinch; if the center passes the move threshold before that, it is a swipe. Once decided it does not change until the fingers lift.
- **Palm**: palm rejection is done by a layer below subline. The firmware of the touch controller or a digitizer daemon (the iptsd family on Surface) does not emit a contact it takes for a palm, or marks it `MT_TOOL_PALM`, and libinput discards contacts marked so. That layer knows the size and shape of a contact best, so subline does not filter separately.

### Edges are judged per finger

When a new finger lands on an edge strip while a finger is down on an app (like a gripping thumb), that finger alone is an edge candidate. If the edge were judged only on the first finger, a single finger being down would kill every edge gesture.

- On the top strip it belongs to the shell at once, and on the bottom and right bottom strips it belongs to the shell when swiped inward.
- This finger is not sent to the app from touch down but held, and if it is a tap, or drags along the strip, or more fingers land, it is then sent to the app from where it landed (so this tap reaches the app on lift).
- The finger that was down first stays the app's and does not receive `wl_touch.cancel`. A cancel ends all of that app's fingers, so this is solved by not showing the edge finger to the app at all.
- When an edge gesture changes the view (home, overview, the whole grid), what the resting finger was pressing disappears, so only then is the app's touch ended, and that finger belongs to nobody until it lifts. An edge that ended in the dock, the top bar, a panel or the keyboard does not disturb the resting finger.
- There is one edge finger at a time.

### Two fingers left and right belong to the app

Wayland has no way for an app to tell whether it handled a touch. So a conditional fallback of "the shell uses it if the app does not" cannot be built, and the only way to use two fingers left and right for the shell is a profile turned on per app. That profile does not exist yet ([Roadmap](roadmap.en.md)).

## Mouse and wheel in the same order

The one order in which shell screens claim a touch is shared by the mouse's press, the right button, the wheel, and the touchpad's two-finger scroll. If each screen kept a separate list per kind of input, a new screen would leave one of them out, and a click or the wheel would leak through the shell screen to the app below.

- If a shell screen covers what is under the pointer, that screen receives. It receives even when it has nothing to move, and does not send to the app.
- The left button is treated like a finger over the shell (press, drag, long press).
- The right button opens the menu that a long press opens. If that screen does not use the right button, it does nothing.
- Pressing outside a floating dock lowers the dock as a touch does, and the click goes to the app.
- If the page of an open panel does not use Esc, Esc closes the panel. A step inside a page (detail, a submenu) first goes back one step.
- The rules of symmetry between mouse and finger are in [Common interaction](interaction.en.md).

## The owner of a key

Keys take one path, and where a pressed key goes is decided in one place. A release goes where its press went. The order on press:

1. **System keys**: the device's power and volume buttons, the keyboard's function keys, VT switching, Ctrl+Alt+Backspace (not listened to below a live lock), the screen shader keys. Apps cannot block them ([Keyboard and shortcuts](keys.en.md)).
2. **The shell's keys**: [shortcut](keys.en.md) bindings, the keys of an open panel, Esc in the overview (`overview.esc`).
3. **The owner of text input**:
   - Shell text fields (home search, a password field drawn by the shell): every key. Typing a letter in home starts a search, and that key goes to the input field too. Composed with the built-in Hangul.
   - External input method: every key, if it is active and has grabbed the keyboard.
   - Built-in composition: composes Hangul into the app's input field. Keys it does not compose go to the app.
   - App: if the external input method is the owner but is not receiving keys now, keys go to the app as they are.

Which of the external input method and the built-in composition is the owner of the app's input field is decided by `keyboard.input_method` ([On-screen keyboard](osk.en.md)). The keys of a virtual keyboard (`zwp_virtual_keyboard_v1`) do not take this path and go straight to the focused app.

## Keyboard and pointer focus

Whose the keyboard is, is decided in this order: lock surface > `exclusive` layer surface > the shell's input field > an `on_demand` layer surface chosen by pressing > the focused window of the focused display.

- While the shell's input field exists, the window keeps wl_keyboard focus and the shell takes the keys.
- While locked, shortcuts are not listened to either. While a layer surface has the keys, the shell looks first only at shortcuts.
- There is one focus overall. It follows only when moved explicitly by a press, a touch or a shortcut, and the pointer merely crossing a display boundary does not move focus ([Multiple displays](multi-display.en.md)).

When keyboard focus changes, pointer focus (the last `wl_pointer.enter` surface) is recomputed at the current cursor position. The cursor is not moved. This is because after going to another cell with the keyboard and pressing without moving the mouse, the window now under the cursor has to receive the button. It is not recomputed while a button is held (the pressed surface receives until release) or while only touch is in use (while the cursor is hidden).

## Physical keyboard

### Layout

- The keymap holds the layouts of the [input languages](languages.en.md#layouts) as groups, with `keyboard.xkb_options` (exactly as setxkbmap takes them). Where `keyboard.right_alt_language` is on, the right Alt is the language key, and `keyboard.rctrl_hanja` makes the right Ctrl the [Hanja key](hanja.en.md). Both apply to every group.
- When the config file changes, a new keymap is built on the spot and announced to apps. If the values are ones xkb cannot build, a warning is left and the previous keymap is kept.
- Shell shortcuts are looked up by the keymap's characters. For a layout without Latin letters, it is the Latin letter of that key position.
- The built-in Hangul composes by key position regardless of the keymap, so it is Dubeolsik in any layout. How the on-screen keyboard follows the layout is in [On-screen keyboard](osk.en.md).

### Remapping is outside subline

subline does not do key remapping (a Caps layer, tap-hold, home row modifiers). A remapper at the evdev layer (kanata, keyd) grabs the real keyboard and emits the changed keys through a uinput virtual keyboard. subline receives that virtual keyboard like any keyboard, so shortcuts and the built-in Hangul work on the changed keys as they are.

- 한/영 is the Hangul keysym. It is enough for the remapper to emit evdev `KEY_HANGEUL`.
- Having the remapper call `subline msg` directly is not recommended. A shell action has to go through a binding to be played back on the same path as a gesture.
- A remapper's virtual keyboard is always there, so it does not count as "a physical keyboard was attached" (auto-hiding the on-screen keyboard). It is recognized by name. The grabbed real keyboard is still visible to libinput, so the judgment is made by that.

### Tablet mode

While a convertible laptop is in tablet mode (libinput's tablet-mode switch), a keyboard that is attached counts as not attached. This is because the keyboard is folded back and cannot be typed on (`keyboard.show = "auto"`, home on an empty cell). The same switch decides auto-rotation: on a device with the switch off (a keyboard that can be typed on), the built-in panel keeps its default orientation ([Multiple displays](multi-display.en.md)).

## Pen

A pen (libinput's tablet tool) goes to the app when it is over an app that has bound `zwp_tablet_v2` (pressure, tilt, buttons). Over shell screens (an open panel, a seam, views other than the cell view) and over apps without this protocol, it moves the pointer and the pen tip is the left button.

- **Position**: mapped to the built-in display, following rotation like a touchscreen. A pen tablet too.
- **Settings**: `pen.pressure` is the pressure feel (the pressure given to the app is raised to the power of 3^value). `pen.button`·`pen.button2` are the mouse buttons pressed when it is a pointer. An app that receives the pen hears the pen's buttons as they are, and `none` discards them everywhere.
- **Sent at once**: pen events go out to the client in the loop iteration that read them. While the pen hovers or strokes over an app that receives the pen, the compositor does not redraw, and it draws only when something to draw changes (entering and leaving proximity, the tip touching and lifting, buttons, pointer emulation, the tool cursor).
- **Implicit grab**: while the tip is down on an app it belongs to that app, and what is under it is not looked up again. It is looked up once on lift.
- **A tip outside proximity is discarded**: a real pen touches only after entering proximity.
- **Tools**: the type (pen, eraser, brush …), the serial and the supported axes are announced to the app as libinput says. Over the shell, the eraser tip is also the left button, like the pen tip.
- **Tilt and rotation axes** are turned to follow the screen orientation: on a rotated display too, the app receives values relative to the screen.
- **Tool cursor**: the cursor an app set for a tool is kept per tool and drawn at the tool's position while the tool is over that app (the default arrow if none was set). On the device it goes on the cursor plane and moves without redrawing the frame. Over an app that receives the pen, the pointer does not follow the pen. With `pen.hide_cursor` on, nothing is drawn (off by default: a pen's cursor is visible by default).
- When the pen leaves proximity, the cursor of the pointer emulation that the pen made visible hides. If the mouse moved in the meantime, it stays.
- **When a tablet disappears** (when an input daemon restarts and creates its virtual devices anew), its tools first leave proximity (releasing what was pressed), and a moment later the tools and the tablet are removed from the app in turn. The delay is because GTK reads the last event it queued after the device has disappeared. A tool seen again on a tablet that came back in the meantime is used as it is.
- An ink tail drawn by the compositor (drawing on from the app's last point to the latest pen position) is not done. Whether to do it is not decided ([Open questions](open-questions.en.md)). There are no tablet pad events either.

## Mouse and touchpad

When the mouse or touchpad is used, the cursor (the shape the app set, or the default of the cursor theme if none) is visible, and it hides when the screen is touched.

Pointer devices are configured separately per kind: `mouse.*` and `touchpad.*`. A device for which libinput reports a tap finger count is a touchpad, and the remaining pointers (mouse, trackball, trackpoint) are mice. The settings are applied whenever a device is attached and whenever the config changes. Giving one mouse its own values, cursor and buttons is in [Settings per mouse](cursor.en.md#settings-per-mouse).

- The default of natural scroll is off for the mouse (rolling the wheel down goes down) and on for the touchpad.
- Scroll speed (`scroll_factor`) does not exist in libinput, so subline multiplies the amount of axis events. Finger source belongs to the touchpad, and the rest to the mouse.
- The three- and four-finger gestures of the touchpad are in [Gestures](gestures.en.md).

### Scrolling with the middle mouse button

With `mouse.middle_pan` enabled (default `false`), a middle click still works as usual. Hold the middle button and drag to move the content in the same direction as the mouse. The pointer stays in place, and scrolling stops when the mouse stops.

This can conflict with an app's own middle-button drag, so you can turn it on or off [per mouse](cursor.en.md#settings-per-mouse). An explicit `buttons.middle` mapping takes precedence.

### Continuing a scroll at the edge

With `touchpad.edge_continue` (off by default) on, when a two-finger scroll stops at the touchpad edge it was heading for, the scroll continues at a constant speed until a finger lifts or clearly moves. It is for viewing a long terminal history or a long page with a small touchpad. So the standard is that it is slow enough to read along and ends where it stops without jumping.

- **It is the compositor's job**: the continuing direction uses the sign of the preceding scroll as it is (natural scroll is already in it), and the app or shell panel under the pointer receives it. Outside the compositor the natural scroll setting cannot be known.
- **Sent as finger scroll**: it is a continuous value with finger source, not wheel notches, so it reaches the app as the same flow as the preceding scroll. With wheel source, toolkits round the value or scale it up by lines, so a slow speed cannot be produced.
- **There is one speed**: `touchpad.edge_continue_lines_s` (lines per second, one line is 20 px), regardless of the approach speed. If it followed the approach speed, the user would not feel that they choose the speed. It is not changed by finger position either: a finger at the edge has nowhere further to go, and a resting finger trembles. `touchpad.scroll_factor` is not multiplied in. The start ramps briefly from 0 to that speed: if it starts unintentionally, it does not go far.
- **Start**: when there are exactly two contacts, no button is pressed, libinput has emitted finger scroll, the two fingers then stay for `touchpad.edge_continue_wait_ms`, and the finger nearer the edge they were heading for is within `touchpad.edge_continue_zone_mm`. Two fingers are usually not side by side, so only the leading finger is looked at. The heading side is decided by the last stroke, so stopping after going back does not continue again. The wait is longer than the time a finger stays when it finishes a stroke and lifts or changes direction.
- **End**: it ends on the spot when even one finger lifts, when there are three or more fingers, when a button is pressed, when another gesture starts, or when the session is deactivated. It also ends on moving more than `touchpad.edge_continue_hold_mm` from where the fingers stopped. Smaller movement (trembling, regripping, slow drift) and a small scroll that libinput emits in the opposite direction do not end it.
- **Nothing is flung on lift**: at the end of a finger scroll, apps fling the content with the speed just before. The end right after a continued scroll is postponed and then sent so that it looks as if the fingers rested and then lifted. So GTK, Chromium and Firefox all stop where the fingers lift. If scrolling resumes in the meantime, to the app it is one scroll that went on.
- **Finger position**: libinput does not give the absolute coordinates of the touchpad, so only while this is on, the touchpad's event node is also read, read-only. Permission to read is needed (the udev rule the install lays down, [Install](../install.en.md)), and if it cannot be opened a warning is left and nothing happens on that touchpad. The cost is that the user's other programs also become able to read the finger positions of the touchpad (not keys), and that cost is accepted.
