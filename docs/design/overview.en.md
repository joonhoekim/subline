# Overview

[← Design](../design.en.md)

The overview is where open windows are looked down on and moved. This document covers the overview's two models, moving within it, rearranging, the tile menu and closing, and the grid buttons for multiple displays.

## A zoomed-out cell view

The overview is not a separate screen: it is the cell view zoomed out.

- Tiles are not laid out anew. The grid and the cells, and the split and shares of the tiles in a cell, are shown scaled down as they are.
- Cells do not move relative to each other. Zooming out opens a spacing between cells, and the tiles in a cell move together.
- The grid is normally not visible, so the overview is the only place to learn the structure of the space by eye ([Why a grid](why-grid.en.md)).
- Entering is not a change of screen: the camera pulls back. Entering from the bottom edge or with four fingers, the current window, which was shrinking, lands at its place in the grid and the surrounding cells are revealed in one continuous motion.
- The background is the background image (a solid color if there is none, [Home](home.en.md)). The overview, once arrived at, has none of home's elements (app grid, widgets) ([principle 3](../design.en.md)).

## Two models: `overview.fit`

This document is where `overview.fit` ("fit the whole grid") is explained. Which of the two is used decides how many stages the overview has.

### Off (default): overview and whole

Zooming out has two stages.

![In the cell view two tiles fill the screen; in the overview the same cell is halved and comes to the middle, with parts of the surrounding cells visible across a spacing; in whole, the entire 3×3 grid fits into the area above the dock](../figures/overview-zoom.en.svg)

| Stage | What is seen |
| --- | --- |
| Overview | The current cell and parts of the surrounding cells, at `overview.zoom` |
| Whole | The entire grid |

- Always seeing the entire grid is too small for everyday use. So the everyday overview is the surroundings of the current cell, and the entire grid is whole, one stage further back.
- The zoom of whole is the zoom at which the entire grid fits the area if `overview.whole_fit` (on by default) is on, and `overview.whole_zoom` if it is off.
- The area is to the right of the cell list (up to that place too if the list is off), between the top bar and the dock. The middle of the grid comes to the middle of that area.
- A very large grid is seen at the smallest zoom (0.1), and whatever does not fit is seen by dragging (below).
- If the zoom of whole is not smaller than the overview zoom (a 1×1 grid, for example), there is no whole. Calling the overview again changes nothing.

### On: one stage

The overview itself has the appearance of whole. It is an option for users who want the overview to be simpler to use.

- The entire grid fits into the area above. `overview.zoom` is the largest zoom the overview uses: a grid that fits at this zoom is seen at this zoom, and the view pulls back further only when it does not fit.
- The entering gestures and shortcuts pull back from the cell view straight to that zoom, and the current cell moves to its place in the grid while pulling back.
- Calling it again does not pull back further.
- Dragging and tapping are the same as in whole.

### Entering and leaving

| Way | Off | On |
| --- | --- | --- |
| Mod+O (`overview`) | Cycles cell view → overview → whole → cell view | Cell view ↔ overview |
| Mod+Tab (`overview-whole`) | Straight to whole from anywhere; called again there, the cell view | Same as the overview |
| Gestures bound to the overview (four fingers up, pinch in) | Follows the fingers to the overview; once more in the overview, whole | To the overview; doing it again changes nothing |
| The opposite gestures (four fingers down, pinch out) | Follows the fingers back one stage at a time | To the cell view |
| Dragging down the left of the top bar | A short drag gives the overview; a long drag (past the haptic tick) gives whole in one go | The overview regardless of length |
| Mouse on the top bar | The small grid gives the overview, the grid number gives whole. Pressing the open view's own element again leaves | Both give the overview |

- Mod+O cycles so that the overview can be left with the keyboard alone.
- Turning on the overview stage of the bottom edge (`gesture.bottom_overview`, off by default) makes a bottom drag go to the overview as well ([Bottom edge and dock](bottom-edge.en.md)). In whole too, a bottom drag normally lands on the overview.
- How gestures are judged is in [Gestures](gestures.en.md), and the elements of the top bar are in [Top bar](top-bar.en.md).

## Cell spacing

`overview.gap` is the spacing between neighboring cells in the overview. The edge gap of tiles ([Grid and cells](grid.en.md#gaps)) is inside the cell, so it is seen added to this spacing.

- The unit is a share of the display's short side. It looks the same proportion regardless of scale, screen size and rotation.
- It is the same vertically and horizontally, and the same pixels regardless of zoom. At 0 the cells touch.
- The fit of whole is also computed with this spacing, so the grid fits exactly.
- The spacing opens together with the zoom, so entering by the bottom gesture is not interrupted.

## Appearance of empty cells

An empty cell is drawn as an empty place (a rounded plate), and tapping it goes to that cell (home). The appearance is `overview.empty_style`.

| Name | Appearance |
| --- | --- |
| `hole` | A dark plate |
| `translucent` (default) | A dusky plate that lets the background image show through, with a grain brighter at the top and a glowing border |
| `frosted` | Glass: the blurred background image shows through. Only the background image is behind an empty cell, so laying down the blurred background cut to the cell's place is the same as real glass |

- Glass shows the background at its own place during zooming and dragging too. The strength of the blur and the grain is changed with `overview.frost_*`. Without a background image it is the same as translucent.
- There is no appearance that puts an image chosen by the user into empty cells.

## Moving within the overview

- **Overview**: a one-finger drag is the same movement as a three-finger swipe. There is no reason for the two to differ, and it is confusing if one finger alone is more sensitive. It locks to the axis of the first direction, the board moves by the cell view's distance for how far the finger went, and past the paging threshold ([Gestures](gestures.en.md)) it goes one cell. The drag is the same wherever it starts (on a tile, on an empty place).
- **Whole** (and `overview.fit` on): dragging with one finger makes the whole board follow the finger, vertically and horizontally together. It does not land on a cell and does not change the current cell. The scroll physics follow [Common interaction](interaction.en.md). A grid that fits only rubber-bands when dragged.
- Changing tile shares with a two-finger pinch is not done.

## Following focus

How the view moves when the current cell changes in the overview (a shortcut within the overview, a new window, a closed window, Mod+number) is decided by `overview.follow`.

| Value | Movement |
| --- | --- |
| `center` (default) | The current cell comes to the middle of the screen |
| `reveal` | If the new current cell is fully visible with a margin inside the area above, nothing moves; otherwise the view moves only as far as needed to show it |

- With `reveal` too, the current cell starts in the middle on entering the overview, and on leaving the view settles on the current cell.
- With `reveal`, dragging the board follows the finger from what is visible, and on release the cell closest to what is visible becomes the current cell and lands in the middle. Showing another grid or rotating the screen starts from the middle again.
- Whole (and `overview.fit` on) moves a grid larger than the area in the same way when `overview.whole_follow` (on by default) is on. Either way it does not go past the end of the grid. A grid that fits has nothing to move, so nothing moves when the current cell changes.

## Focus indicator

- The same line as in the cell view ([Grid and cells](grid.en.md)) is drawn on the focused tile, scaled down with the camera.
- In the overview it is always drawn, regardless of the number of windows. If focus is on an empty cell, the same line is drawn around that cell. Otherwise, in a grid seen from afar, there is no telling which cell one is in.
- The line also slides between a tile and an empty cell with a spring.
- Dimming other windows is not done in the overview. The overview is where all windows are seen alike, so the dimming lightens as the camera pulls back.

## Cell list

Turning on `overview.list` (off by default) shows every cell, one row each, at the left of the screen. Unless the monitor is very large it is mostly not needed, so the default is off.

- A row is `(X) Cell N`. The number is the cell's order (from the top left, row by row) and is the same as for Mod+number.
- The current cell (during a swipe, where a release would go) is painted bright. Tapping a row goes to that cell.
- The list stays in place when the board moves. It leaves a gap where the grid's row changes, and if it does not fit the screen height it places one more column beside.
- Outside the overview too, the same list appears when cells move (three fingers, shortcuts) and disappears when they settle. In the cell view touch belongs to the app, so it is only shown.
- When off, the list is neither drawn nor pressed, and its place becomes tiles and empty space. The list outside the overview follows the same setting.

## The tile's label row

- Each tile shows `[app icon] [window title]` and a close ✕ at the right end in a label row. The label row is drawn overlaid inside the tile, on a dark band. The tiles in a cell have no gap or a narrow one, so if the row were placed in the spacing outside the tile, the lower tile's row would cover the upper tile.
- `overview.labels_at` decides whether the row is at the top of the tile (default) or the bottom, and `overview.label_size` decides the size of the whole row, because the suitable size differs between touch and mouse.
- If a tile is smaller than three times the row height, the row is neither drawn nor pressed, because the ✕ would cover almost all of the window.
- Turning off `overview.labels` removes the label row. A window is then closed by entering its cell.

## Tapping and leaving

- Tapping a tile makes the camera approach that window and returns to the cell view.
- Tapping an empty cell goes to that cell (home).
- Tapping an empty place returns to the previous window.
- In whole too, a tap goes straight to that window or cell. Going to a far cell in one step is the purpose of whole.

### Esc

If `overview.esc` (on by default) is on, Esc leaves one stage at a time: from whole to the overview, and from the overview to the focused window (to that cell's home if it is an empty cell). With `overview.fit` on there is one stage, so it leaves at once.

- Only then does the shell take Esc.
- While a menu (a tile's or a grid's) is open, Esc only closes the menu.
- When off, Esc goes to the focused app in the overview too. It is an option for users who use an app inside a large-zoom overview and want to send Esc to the app.
- The Mod+O cycle is independent of Esc.

## Why there is no choosing tiles by key

There is no selection mode in the overview that chooses a tile with the arrow keys and Tab and enters it with Return.

- In the overview too, keys other than shell shortcuts and Esc go to the focused app. Using an app as it is inside a large-zoom overview is a strength of subline.
- Moving between cells and tiles uses the same shortcuts as the cell view (Mod+arrow).

## Rearranging

Long-pressing a tile ([Common interaction](interaction.en.md)) opens its [tile menu](#tile-menu); moving the same finger on closes the menu and lifts the tile. Lifting and dragging is the same action as moving a tile in the cell view ([Grid and cells](grid.en.md)). In the overview touch belongs to the shell, so the tile itself is pressed. Moving before the long press drags the overview.

| Where it is dropped | Result |
| --- | --- |
| The middle of another tile | Swaps places |
| Toward an edge of another tile | Enters on that side. Where it is placed follows that cell's tile mode ([Moving a tile](grid.en.md#moving-a-tile)) |
| An empty cell | Fills it |
| A row of the cell list | Into that cell, like a new window |
| A grid button | To that grid's current cell (to a new grid for "+") |
| In place, or where there is no target (over the top bar, the dock) | Returns to its place |

- The landing is shown in advance. On drop, the moved window has focus and the overview stays as it is.
- The place a tile left is drawn with `overview.lifted_style` (default `follow`: the same appearance as an empty cell), and appears as much as the tile is lifted.
- In the overview, a tile does not slide to the next cell at the screen edge, because the neighboring cells and the list are already visible.

## Tile menu

A long press or a right click on a tile opens its menu below the press (above it if it would reach the dock): "Send to grid" with the numbers 1 to 9, and "Close window".

- The numbers are three rows of three, as in the [grid menu](#grid-buttons). This grid's number is lit, and numbers other grids have are raised.
- Pressing a number or typing a number key (top row or keypad) sends the tile to that grid's current cell. If there is no grid with that number, it is made on this display. It is the same as dropping the tile on a grid button, and the overview and the focus stay as they are.
- "Close window" is the same as the ✕ on the label row.
- Letting go without moving leaves the menu open. While the menu is open, touch in the overview belongs to the menu, and pressing outside only closes it.
- Empty cells and empty places have no menu. What could be done there (a new grid) is done by the grid buttons' "+".

## Composing a split

Long-pressing a dock icon, dragging it out of the dock and dropping it on a target in the overview opens that app at that place.

- Targets and previews are the same as for rearranging. Toward an edge of a tile it enters on that side, and in the middle it enters that cell like a new window. An empty cell is filled, and a list row enters that cell like a new window.
- The app's tile is created at once where it was dropped (a tile right at launch, in [Home](home.en.md)). The overview stays as it is.
- Only the tiles of the cell it was dropped in change ([principle 7](../design.en.md)).
- Dropping where there is no target is a drag out of the dock, so it unpins ([Bottom edge and dock](bottom-edge.en.md)).

## Closing

- A window is closed with the ✕ at the right end of the tile's label row or with "Close window" in the [tile menu](#tile-menu). The ✕'s pressable area is the size of a finger (9 mm) and does not extend outside the tile. Entering the cell and closing there works too (Mod+Q).
- There is no action that closes a tile by flinging it up. When the overview is moved with one hand, vertical drags would overlap with closing.
- The ✕ at the far left of a cell list row closes all of that cell's windows. To prevent mistakes it must be long-pressed, and while pressed the row fills with red from the left ([Common interaction](interaction.en.md)). When full, it closes and gives haptic feedback.
- A force-quit gesture is not decided ([Open questions](open-questions.en.md)).

## Without windows too

- The overview and whole can be entered from an empty cell and with no windows at all, because this is where the empty grid is seen and a grid and a cell are chosen.
- If there is no window at the place the view goes to on leaving the overview, it is home (an empty cell).
- If the last window closes while in the overview, the view stays in the overview.

## Dock

The dock is at the bottom in the overview too. The dock's first role is a shortcut for opening apps, and the windows of the current cell are shown by the middle of the top bar ([Top bar](top-bar.en.md)). The composition and behavior of the dock are in [Bottom edge and dock](bottom-edge.en.md).

## Multiple displays

Each display has the overview and whole of its own grid (with mouse and keyboard too). If `overview.all_displays` (on by default) is on, the overview opens and closes on all displays together.

### Grid buttons

Below the cell list (if the list is off, upward from beside the dock at the bottom left) there is a row of grid buttons for each display.

- The first row is this display's grids and "+" (new grid), and below it the grids of each other display. With two or more displays, the display's name is written in front of the row.
- The grid this display shows is bright, a grid another display shows is in a raised color, and a grid that is not shown is in the normal color. A dot marks a grid with windows.
- Pressing one shows it on the display that grid belongs to (if that is another display, focus goes there). "+" makes a new grid and shows it here.
- Changing the grid (a button, "+", Mod+number) does not leave the overview: the new grid is shown at the same stage. If it is another display's grid, the overview opens on that display.
- Dropping a lifted tile on a button sends the window to that grid's current cell.
- Dragging a button and dropping it on another display's row hands that grid over to that display. This is the only way to move a grid to another display ([Multiple displays](multi-display.en.md)).
- A long press or a right click on a button opens that grid's menu: the numbers 1 to 9, save the arrangement as a preset, and the five most recent presets ([Grid and cells](grid.en.md)). While the menu is open, touch in the overview belongs to the menu, and pressing outside only closes it.
- The numbers at the top of the menu are three rows of three, as Mod+number. This grid's number is bright, and numbers other grids have are in a raised color. Pressing one or typing its number key (the top row or the keypad) gives the grid that number ([renumbering](multi-display.en.md#the-overviews-grid-buttons)). Nine in one row across the menu's width would be too small to press with a finger.
