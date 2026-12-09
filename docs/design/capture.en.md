# Screen capture and color picker

[← Design](../design.en.md)

This covers capture mode, which takes a photo or a video of the screen from the shell, and the color picker, which picks the color of one pixel of the screen. Screen capture by other programs (grim, portals) is under screen copy in [Wayland protocols](protocols.en.md).

## What is captured

| Target | Photo | Video |
| --- | --- | --- |
| Display | That whole display | That display |
| All displays | One picture joined as they are arranged | None |
| Window | Only that window (popups included, without other windows, the shell or shadows) | The place where that window is (the rectangle at the time of the press, it does not follow the window) |
| Region | A rectangle drawn by dragging inside one display | That rectangle |

- A mirrored display is not a target: it is the same picture as the display it mirrors.
- A photo is exactly what the shell drew (top bar, dock). The overlay and the bar of capture mode are not captured: on choosing, capture mode closes and the photo is taken from that frame.
- Capture mode does not open while locked, and closes if the session is locked while it is open. A window capture is empty while locked.

**All displays**

- The picture is the rectangle that encloses the arrangement (logical coordinates). Where no display covers it, it is transparent.
- If the scales differ, everything is brought to the largest scale. Joining displays at their own pixels would break the size ratio of the arrangement (a 2x panel would look twice as large beside a 1x monitor). The shell and text are drawn again at that scale, so they are sharp, and only the app buffers of the lower-scale displays are stretched. This is the same as grim's default.
- With one display this target is not shown.
- All displays is not offered for video, because the recording program cannot do it.

**Window and region**

- A window is at the scale of the display it is on, at the window size the app announced. It is upright regardless of rotation.
- A region is inside one display and is chosen in logical coordinates. The picture is at that display's scale.

## Two pictures

| Picture | What it includes | Where it is used |
| --- | --- | --- |
| As shown | Screen shaders, the performance graph, the cursor | Shell photos with `capture.shader` on, `subline msg screenshot --shown` |
| Clean | Without shaders and the performance graph, the cursor as requested | Everything else |

- The cursor in the clean picture: capture mode, window capture, `subline msg shot`, the thumbnails of the screen share chooser, and the color picker's picture are without a cursor. `subline msg screenshot` is with the cursor, and other programs get what that client requested.
- By default a photo is the frame before it passes through the shaders. With `capture.shader` on, display, all-displays and region photos taken from the shell pass through the shaders as shown on the screen. The part of the screen color that the display applies with a shader (inversion, a matrix the hardware cannot do) is included too ([Screen color and ease of viewing](color.en.md)).
- Window photos, recordings and screen capture by other programs stay as they are, without shaders. Whether to put shaders into the captures of other programs is not decided ([Open questions](open-questions.en.md)).
- There is no third picture with only the shaders, and no option to put the cursor into shell photos. The performance graph is a diagnostic that is shown only when turned on.

## How to open it

| Way | What it does |
| --- | --- |
| Action `screenshot` (`Mod+Shift+S`, `Print`) | Capture mode (photo) on the display in hand. Pressing it again in capture mode closes it |
| The screenshot button in the control center's header | The panel closes and capture mode (photo) opens |
| The screen recording tile of the control center | Capture mode (video) if not recording, stops the recording if recording |
| Action `screenshot-window` (`Mod+Shift+W`, `Alt+Print`) | Captures the window that has the keyboard right away. If there is none, the display in hand |
| `subline msg shot` | Captures without capture mode. It does not touch the clipboard and does not pass through shaders (tools and tests use it). If no file is given it is put in the place where photos are saved, and the reply has the file and the pixel size |

- These actions are offered only for shortcuts (not for gestures).
- The display in hand is the display that has the keyboard ([Multiple displays](multi-display.en.md)).

## Capture mode

The display in hand darkens (`capture.shade`), and the user chooses on it what to capture. The screen does not freeze (apps keep drawing). Fingers and the left mouse button on the overlay do not reach apps. Most of the time the user wants one picture in the clipboard, so a single drag or press takes the capture.

**Choosing**

- **Drag**: dragging makes a rectangle (only outside the rectangle is dark, with a white outline), and lifting captures that region right away. Before the movement threshold is passed it is a press.
- **Press**: the window under the finger or pointer is shown bright, and pressing captures that window. If there is no window underneath, nothing happens.
- In video, dragging starts recording that region, pressing a window the rectangle where that window is, and Screen that display.
- There is no delay (timer), and there are no handles for adjusting the drawn rectangle before capturing.

**Bar**

- Near the bottom end of the screen are **Screen**, **All screens** (with two or more displays), **Photo · Video** (when there is a recording program, and **Stop** instead while recording), **Save file** (on and off) and **Close**.
- Above the bar is one line saying what to do ("Drag for a region · tap a window for it").
- Keyboard: Enter is Screen, A is All screens, P and V are Photo and Video, S is Save file, Esc is Close. During capture mode other keys do not reach apps (shortcuts stay as they are).

**When it closes**

- It closes when that display is removed, rotates, or is locked.
- It does not open while the screen share chooser is up.

## Saving and notifications

**Photos**

- A photo taken from the shell (capture mode, window capture) always goes into the clipboard as PNG. [Clipboard history](clipboard.en.md) remembers only text, so the picture is not kept in the history.
- With **Save file** (`capture.save`, off by default) on, it is also written to `Screenshots/` in the XDG pictures directory. The button in capture mode and the setting are the same value, and window capture follows it too.
- The file is written under another name and then renamed, so a half-written file is never seen.
- Notification: "Screenshot copied to the clipboard" with the size if it went only to the clipboard, "Screenshot saved" with the file name if it was also written to a file.

**Video**

- A video is always a file: `Screencasts/` in the XDG videos directory.
- The recording indicator (the tile, the red dot in the top bar), stopping, and the notification at the end are the same as screen recording in [Control center](control-center.en.md).

## Recording

- `wf-recorder` does the recording. Without it capture mode has only photo, and once it is installed video appears shortly, without restarting the session.
- H.264 is encoded with the `veryfast` preset and VP9 with realtime settings. At the default speed the encoder cannot keep up with the screen.
- The pixel format is `yuv420p`, so that it plays everywhere.
- Sound (`capture.video_audio`) is taken from the monitor of the default output device or from the default input device.
- A hardware encoder, a recording that follows a window, and a recording of all displays (the compositor recording by itself) are not decided ([Open questions](open-questions.en.md)). If recording stutters on a tablet, look at the hardware encoder first.

## Color picker

It picks the color of one pixel of the screen and puts it into the clipboard. It is a separate thing from capture mode, but it appears in the same place (above the shell, alone on that display), and the conditions for closing are the same.

**How to open it**

| Way | What it does |
| --- | --- |
| The color picker tile of the control center | Opens on the display in hand after the panel has closed |
| Action `pick-color` (`Mod+Shift+C`) | Opens it. Closes it if it is up |
| `subline msg pick-color [hex\|rgb\|hsl\|hsv]` | Waits until a color is picked and prints it in that format (for scripts). Exit status 1 if closed. It is not put into the clipboard |

It does not open while locked, or while capture mode or the screen share chooser is up.

**Picking**

- On opening, that display is captured once without the cursor, and that picture is shown frozen while picking.
- That picture is from before screen shaders and the color filter: the color picked is the one the app drew, not the one night light changed. On the visible screen the shaders are still applied.
- **Loupe**: a round plate that shows the surroundings of the pixel to pick, enlarged. A thin line for each cell, an outline on the middle cell, and a `#rrggbb` pill below. It appears above the point being picked so that the finger does not cover it, and below if there is not enough room above.
- With touch, pressing and dragging makes the loupe follow, and lifting picks. With the pointer, it follows the motion and the left button picks.
- With the keyboard, the arrows move one pixel, Shift+arrows ten pixels, Enter picks and Esc closes. While the picker is up, keys do not reach apps (shortcuts stay as they are).
- Even when the scale is not an integer, what is picked is one pixel of the display.

**After picking** (`picker.result`)

| Value | What it does |
| --- | --- |
| `copy` (default) | Puts the one value of `picker.format` into the clipboard and closes. Notification "Colour copied" with that value |
| `copy-all` | Puts every format into the clipboard, one per line, and closes |
| `show` | A result plate: a swatch and one row per format (name, value, **Copy** button). On copying, the button becomes "Copied" and the plate stays, so other formats can be copied too. Keys 1 to 4 copy that row, and Enter, Esc and a press outside the plate close it |

- The default is `copy` because most of the time only one value is needed.
- There are four formats: `#3366cc`, `rgb(51, 102, 204)`, `hsl(220, 60%, 50%)`, `hsv(220, 75%, 80%)`.
- The text the picker puts in is the shell's own copy, but it is kept in the [Clipboard history](clipboard.en.md).
- The color picking button of apps (the portal's PickColor) is handled by xdpw. Whether subline takes it over is not decided ([Open questions](open-questions.en.md)).
