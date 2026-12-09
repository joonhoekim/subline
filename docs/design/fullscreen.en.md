# Fullscreen

[← Design](../design.en.md)

One window covers its whole display. YouTube's fullscreen button, F11 in browsers and terminals, and a video player's `--fs` request this.

Fullscreen does not change the arrangement. The window's tile stays in place, and fullscreen is a per-window mark laid on top of it. When it is turned off, the window returns to exactly the same tile as before. It is separate from [maximizing a tile in its cell](grid.en.md): a maximized tile can also become fullscreen, and when fullscreen is turned off it returns still maximized.

## How it is turned on

- The app requests it (`xdg_toplevel.set_fullscreen`, `unset_fullscreen`). If a display is requested with it, then only when that window is in the grid of the display that has the keyboard is it moved to that display's current cell and then made to cover it. Otherwise the requested display is ignored and it covers the display it is on.
- `toggle-fullscreen` (F11, Mod+F) turns it on and off for the focused window. F11 does not go to the app. A browser takes on its fullscreen appearance by itself when it receives the state, so the result is the same as the app's F11.
- Turning it on and off from a taskbar (wlr-foreign-toplevel) takes the same path ([Wayland protocols](protocols.en.md)).
- **Turning it off by touch**: in the overview, a "return to tile" button appears on the tile of a fullscreen window. It is the way to turn off, without a keyboard, a fullscreen the app turned on by itself.
- Dialogs do not become fullscreen. If one asks, the answer is its current state as it is.
- A window that requested fullscreen receives the focus of its cell.

## Appearance and stacking order

- The window is configured at the size of the whole display, that is, covering the top bar and the exclusive zones of layers too. The other tiles of the same cell and the work area stay as they are.
- **Stacking order**: it is drawn above windows, bars (top-layer layer surfaces), the handle of the resting dock, and the top bar, and below the overlay layer, the pulled-out dock, the on-screen keyboard, panels, banners, the OSD, and the cursor. The top bar hides below it, and while a panel is being dragged down it is visible above again together with the panel. Dialogs and popups are drawn above together with that window.
- What is covered receives no input either: there are no bars, no presses on the top bar, and no seam strips between tiles. The height in which a tap on the top edge is judged is the edge width instead of the top bar height.
- No focus indicator is drawn.
- The **on-screen keyboard** comes up over a fullscreen window. With the setting where the keyboard shrinks windows (default), while typing in that window the window shrinks to end above the keyboard (the fullscreen state stays as it is). This keeps input fields at the bottom and a terminal's prompt from being covered by the keyboard.

## Entering and leaving

When it is turned on and off, and when a tile and fullscreen change while going between the overview or home and the cell view, the window's rectangle goes with a spring from where it was drawn to its new place.

- Meanwhile the window's buffer, centered, grows or shrinks to a size that covers the rectangle, and is clipped outside the rectangle. Before the app redraws the old buffer covers it and afterwards the new one, so the picture is not distorted and only the edges are clipped.
- The reason the old and new appearances are not cross-faded: there is no need to capture the previous appearance, and the rectangle moves continuously, so the eye does not lose the window.
- When turned on, if the cell view is at rest it is drawn above the top bar from the start; when turned off, it returns at once to the tile's order and shrinks.
- With reduce motion it changes at once.
- If it closes while fullscreen, its last appearance shrinks and fades like other windows, and that appearance stays above the top bar. The sibling tile gets the space back.

## With other actions

- **Edge gestures stay as they are**: from the top they call the panel, the control center and the overview over it, and from the bottom the dock, home and the overview. What goes to the app is fingers outside the edges.
- **It stays when the cell changes**: after going to the next cell and back, or moving the window to another cell, grid or display, it is fullscreen whenever that cell is shown in the cell view. While paging it slides like other windows and the top bar is visible above.
- **It is turned off when focus goes to another window in the same cell** (the same as niri and sway). A new window opening in that cell also takes focus, so it is turned off.
- **In the overview and home** it is placed as its tile (configured at the tile's size too), and on returning to the cell view it covers again.
- State restore does not keep fullscreen.
