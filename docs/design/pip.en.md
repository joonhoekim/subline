# Picture-in-picture

[← Design](../design.en.md)

It is for watching a video in a small window while doing something else. A picture-in-picture (pip) window does not enter the grid: it floats in a corner of its display and stays there when the cell or grid changes.

It is a window that deliberately departs from the grid's "no overlap". It is small, always sticks to a corner, and is moved with a finger, so it does not bring in the endless exceptions of floating ([Why a grid](why-grid.en.md)). There is no way to float an arbitrary window by hand: in use it felt awkward. Only those of apps that support pip themselves (browsers) are used.

## Recognizing

Wayland has no pip protocol. A browser's pip is an ordinary xdg window without a parent, so it is recognized by window rules.

- **Built-in rules**: Chromium-based browsers have an empty app_id, and Firefox has `firefox` in its app_id. On top of that, the window's title is that browser's pip title (English and Korean). The title follows the app's language, so other languages are added with user rules. The built-in rules cannot be turned off.
- **User rules** (`pip.rules`): globs of app_id and title (`*`, `?`, the whole text, case-insensitive). A field not written matches anything, and `""` matches only empty text. The reason for glob and not regular expressions: it is easy to write by hand and there is no malformed expression.
- **When it is checked**: at the window's first commit (before the first configure), and whenever the title or app_id changes. This is because apps sometimes set the title after the first commit. A window already placed also becomes pip at the moment its title comes to match.
- A window that has once become pip is not touched by the rules again. A window with a parent (a dialog) does not become pip.

## Position and size

![A pip window floats in the bottom right corner, over two tiles. In the empty places of the other corners, the order in which the next windows would go is written as 2 (bottom left), 3 (top right), 4 (top left).](../figures/pip.svg)

- **Size**: the ratio of the buffer the app chose itself is kept. The width is 1/4 of the display's long side, fitted within the app's minimum and maximum and the work area. If the app draws at another ratio, the height follows with a spring.
- **Corner**: the first is the bottom right, and a corner that already has another pip is skipped (bottom left, top right, top left). The corner is `pip.margin` inside the work area.
- **Staying**: it is attached to the display, not to the cell view. It stays in place when the cell or grid changes or a fullscreen window appears. When the screen rotates or the work area changes, it goes with a spring to the new position of the same corner.
- **Stacking order**: it is drawn above windows, fullscreen windows, bars, and the handle of the resting dock, and below the top bar, the pulled-out dock, the on-screen keyboard, panels, banners, the OSD, and the cursor. Fingers are received in that order too. With two or more, the one that became pip later is on top.
- **When it is visible**: it is visible over the cell view and home. An empty cell shows home, so if it were hidden in home it would disappear every time the view went to an empty cell. Going to the overview, it fades as the camera pulls back, and it receives no input while it is not fully visible. While locked it is not drawn and is told `suspended` ([Frames](frames.en.md)). Even when not visible, the app receives frame callbacks and playback continues.
- **Multiple displays**: it appears on the display that has the keyboard at the moment it becomes pip. Dragged with the pointer over to another display, it belongs to that display. If the display is removed, it goes to the same corner of the display that has the keyboard.

### When it overlaps the edge strip

If the margin is narrower than the edge width, the outer end of the pip is inside the edge gesture strip. **The edge comes first**: a finger that starts inside the strip belongs to the edge gesture even over the pip. If the pip won over the strip, the dock, home and keyboard gestures would be blocked in that corner. So the edge always works from the outermost pixel, and the pip is dragged outside the strip.

The keyboard strip at the bottom right becomes an edge gesture only on moving inward, so a finger that starts there goes to the pip at first, and on swiping inward the keyboard takes it (the pip is told `cancel` and returns to its place). A stashed tab is the same.

## Handling

Everything follows the finger 1:1 and goes with a spring on release ([Common interaction](interaction.en.md)).

- **Moving**: when the app requests `xdg_toplevel.move` (browsers request it when the body is pressed and dragged), the shell takes that press and the app is told `cancel`. The window follows holding the point where the finger is at that moment: the app requests only after the finger has moved a little, so the window follows that much behind and does not jump. On release it goes to the corner of the quadrant that holds the projected position.
- **Not snapping** (`pip.snap` off): a released window does not go to a corner and stays at the projected position. The position is remembered as a ratio of the work area, so when the screen rotates it goes to the position of the same ratio.
- **Resizing**: when a second finger touches the same window, the two fingers belong to the shell. The size follows the spread and pinch with the ratio kept, and the window moves following the midpoint. It stops at the app's minimum and maximum and at the work area, and gives a tick on reaching them. On lifting, that size is told to the app and the window goes to a corner. With the pointer, the app's `xdg_toplevel.resize` does the same thing.
- **Stashing**: if, on release, the center of the projected position is outside the left or right of the display, the window slides out on that side and only a tab (`pip.tab_mm`) remains. While stashed, the app receives no input. Pressing the tab brings it back, and dragging it brings it out following the finger.
- **Not drawing while stashed** (`pip.stash_pause`, on by default): stashing is mostly for when only the sound is listened to. No frame callbacks are sent to that window and it is told `suspended`. The last picture remains on the tab, and sound and playback go on. Taken out, it draws again at once.
- **Keyboard**: pressing the pip sends the keys to that window (pause with Space). Pressing elsewhere, or focus moving away, returns them to the focused window of the cell view. No focus indicator is drawn.
- **To the original window on close**: when the pip closes (the browser's "Back to tab", the ✕, the shell's close), the keyboard goes to that app's window: among the windows of the same client, the one that most recently had the keyboard; if there is none, the most recent among the windows with the same app_id. The view goes to that window's grid and cell and returns to the cell view. This also happens when the app closes it by itself because the video ended.
- **Closing**: `close-window` closes the pip that has the keyboard if there is one, and otherwise the focused window.
- **Fullscreen**: a pip window does not become fullscreen. If it asks, the answer is its current state as it is. It stays above another window's fullscreen.

## With the rest

- **State restore**: it is not part of the arrangement, so it is not kept. A window that matched a rule at its first commit is not counted as a window state restore is waiting for.
- **Taskbar** (foreign-toplevel): it is in the list like other windows, and activation does nothing.
- Unlike other windows, it appears at once, without the appearing and fading animations.
