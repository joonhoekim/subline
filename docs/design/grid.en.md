# Grid and cells

[← Design](../design.en.md)

This document covers the grid that windows are placed on, the tiles inside a cell, the actions that move and resize windows, and how the layout is kept and restored. Why this model is in [Why a grid](why-grid.en.md), and how a grid belongs to a display is in [Multiple displays](multi-display.en.md).

## The grid and the cell view

- The grid is screen-sized cells (the workspaces of other desktops) laid out in rows and columns. By default, windows occupy tiles that divide the cell.
- The usual view is the **cell view**, which is the one current cell. The whole grid is seen only in the [overview](overview.en.md) or with the three-finger peek.
- An empty cell shows home or the chosen empty cell content ([Home](home.en.md)).

## Spatial stability and its exception

What the user has not touched does not change ([principle](../design.en.md) 7).

- Opening or closing a window leaves the windows and splits of other cells as they are.
- A window does not move to another cell by itself. The user moves it.
- The only exception is what happens inside the cell where a window opens or closes. A new window has to be placed somewhere, and the cell the user is looking at is the least surprising place.

| Tile mode | When a tile is added | When a tile is removed |
| --- | --- | --- |
| Binary split | The focused tile shrinks to half | The sibling tile takes the place back |
| Main tile | The rest tiles shrink and the main tile stays as it is. With `tiles.main_new = "main"` the new window takes the main tile's place and the former main tile goes to the rest | When a rest tile closes, the remaining rest tiles grow. When the main tile closes, the first tile of the rest takes its place |

## The size of the grid

- The numbers of rows and columns are `grid.rows` and `grid.columns`, and the default is 3×3. They can also be set for each grid separately (`grid.size_N`, [Multiple displays](multi-display.en.md)).
- **Only odd numbers are allowed** (1, 3, 5, 7, 9). There has to be a middle cell so that the place to start and the reference for resizing are each a single cell. An even number in the file is read as the next larger odd number, with a warning.
- After login the session starts in the middle cell. With `grid.start = "last"` it starts in the cell it was in last.
- **Resizing keeps the middle aligned.** The middle cell stays in the middle and the other cells keep their positions relative to the middle.
  - When the grid shrinks, the windows of the cells that disappear on the outside move, in cell order, to the nearest remaining cell (the position with row and column each pulled to the border) and split it like new windows. The focused window keeps the focus.
  - When the grid grows, empty cells appear on the outside.
  - When a saved size differs on reopening, the same rule places the windows.

![A 3×3 grid grown to 5×5. The middle cell and the old cells stay in the middle 3×3, and the cells of the outer rows are empty](../figures/grid-grow.svg)

![A 5×5 grid shrinking to 3×3. The windows of the outer cells move to the nearest remaining cell: a cell that had a window is split in two, and an empty cell is filled by that window](../figures/grid-shrink.svg)


## Cell positions

![Each cell of a 3×3 grid is labeled with its position. The middle is 0,0, x grows to the right and y grows upward](../figures/cell-at.svg)

- A cell is named by how far it is from the middle cell: the middle is `0,0`, `x` grows to the right, and `y` grows upward. In a 3×3 grid the top left is `-1,1` and the bottom right is `1,-1`.
- This shows where the cell is more directly than a number does, and the middle is always `0,0` whatever the size of the grid. Resizing keeps the middle aligned ([The size of the grid](#the-size-of-the-grid)), so the cells that remain keep their positions.
- The binding `cell:<x>,<y>`, the CLI's `--cell <x>,<y>`, the arrangement's `at = [x, y]`, and the cell name on the empty cell cover and in the overview ("Cell (-1,1)") are all this.

## Splitting inside a cell

How the tiles inside a cell are divided is set **per cell**. In every mode the first tile fills the cell, and tiles do not overlap.

| Mode | Name | How it divides |
| --- | --- | --- |
| Binary split | `bsp` | Splits the focused tile in half along its long side |
| Main tile | `main` | One main tile keeps its share, and the rest tiles divide what remains evenly |

![Windows opening one by one in a wide cell. In binary split, the new window halves the long side of the focused tile and goes in to the right, below, then to the right. In main tile, the main tile keeps the left two thirds and new windows stack from top to bottom in the rest on the right](../figures/tiles-modes.en.svg)

- The direction of a split is decided by the shape at the time of placing, so when the screen rotates the splits rotate with it. Splits and shares are remembered as ratios, so they are kept regardless of rotation.
- There is no mode that stacks windows on top of each other. Seeing one window large in a cell is done by [maximizing a tile](#maximizing-a-tile) and by other cells.
- The shell's close is an `xdg_toplevel.close` request, so the app can refuse it with a save confirmation. Force quit is a separate action.

### The mode of a cell

- A cell follows `tiles.mode` (default `bsp`). A cell that `cycle-tile-mode` (Mod+Shift+R) has put in a mode different from the config owns that mode, and keeps it when the config changes.
- A cell that the same action brings back to the mode of the config follows the config again.
- A cell remembers its mode and the share of its main tile even when it is empty. The mode can be changed in an empty cell too.
- Changing `tiles.mode` changes the cells that follow the config to that mode at once. When the grid shrinks, the mode of the cell that stays in place remains, and the windows of the disappearing cells go into it.
- **Binary split → main tile**: the focused window becomes the main tile, and the others are placed in the order they were in.
- **Main tile → binary split**: the cell is split as if the windows had been opened one by one, the main tile first and then the rest in order.
- When the mode changes, the focus stays on its window, and tiles go by spring from where they were drawn to their new places. Maximizing is undone. A seam being dragged lets go of the finger, and a seam that was settling goes straight to where it was heading.

### Binary split

- A new window splits the focused tile in half **along its long side**, takes the second half (right or bottom), and receives the focus (similar to dwindle).
- When a window closes, its sibling takes the place back and the focus goes to the sibling too.

### Main tile

- **Shape**: with two or more windows, the cell is divided **along its long side** into the main tile and the rest area, and the rest tiles divide the rest area evenly in the other direction. In a wide cell the main tile is at the side and the rest stack vertically.
- **Where the main tile is**: `tiles.main_side` is `first` (default, left or top) or `last`. The reason it does not choose among four sides: the direction is decided by the shape of the cell, so when the screen rotates the main tile rotates with it.
- **Order of tiles**: the main tile is always first and the rest follow in the order they are placed (top to bottom, left to right). The window icons in the top bar and the saved order are this order, so with `last` the tile of the first icon is toward the end of the screen.
- **Share of the main tile**: when a cell first has a main tile it starts at `tiles.main_share` (default 2/3), and after that the cell remembers it. It stays within 1/6 to 5/6.
- **New window**: with `tiles.main_new` set to `rest` (default) it goes to the end of the rest, and with `main` it becomes the main tile and the former main tile goes to the front of the rest. Either way the new window receives the focus.
- **On close**: when the main tile closes, the first tile of the rest becomes the main tile. The focus moves only when the closed tile was the focused tile: to the new main tile if the main tile closed, and to the tile before it (the main tile if there is none) if a rest tile closed.
- Having several main tiles, or different shares among the rest tiles, is not done. Binary split does such layouts.

## Floating windows in a cell

Several windows can float in one cell. They stay above the tiles even when you click another tile. When you switch cells, they disappear along with the tiles of the cell you left.

- Opening a **new floating window** leaves existing tiles at their current sizes. Mod+Shift+Enter (`floating-terminal`) opens a [terminal](keys.en.md#terminal) this way.
- To float an **existing window**, focus it and press Mod+Shift+Space (`toggle-floating`). The remaining tiles fill the space. Press the shortcut again on the same window to return it to its place in the split.
- Hold Mod and drag the window with the left mouse button to move it or the right button to resize it. Below the app's minimum size, the whole window scales down proportionally to fit.
- If you return a window to its tile and float it again, it remembers its last floating position and size. Restarting subline clears the floating state, position and size.

## Tiles smaller than the minimum size

- The window of a tile smaller than the minimum size the app has stated is shown **cropped to the tile size**. The split stays as it is regardless of the minimum size, and the window opens in the cell it was opened in.
- The window is sent a configure with the minimum size. The app draws at that size, and configures that try to shrink it further and the app's refusals do not go back and forth.
- The shell draws only the tile's extent, from the top left of the window ([Nothing is drawn outside the tile](#nothing-is-drawn-outside-the-tile)).
- A cropped window is a sign to move the window. Taking a share from neighbors to reach the minimum size, or passing a new window of a cell that is short of room to an empty cell, gains little for its complexity and is not done.

## Nothing is drawn outside the tile

- A window is drawn only inside its tile and receives presses only inside the tile. A window drawn larger than its tile (a window that has not yet drawn at the new size, a window that draws larger than the requested size, a window held by its minimum size) is cropped to the tile size.
- While the cell view is at rest, buffers that extend outside the xdg geometry, such as CSD shadows, are not drawn either. This keeps them from showing on a neighboring tile or on the next cell, which is the edge of the screen. When zoomed out to the overview, shadows are not cropped.
- Popups are not cropped.

## Gaps

Gaps can be put between tiles and at the borders. The default is 0, and at 0 the tiles touch.

- `tiles.gap_mm` is the gap between neighboring tiles, and `tiles.edge_gap_mm` is the gap between a tile and the border of the area where windows are placed.
- The unit is mm. It looks the same size on displays of different density, so there is no value per display. It is converted to the nearest number of pixels on each display.
- The background shows through the gaps. Fingers and the pointer on a gap do not go to a window.
- **The meaning of a share does not change.** Gaps are made by insetting the tiles after dividing. A seam is in the very middle of its gap, and saved shares do not depend on the gaps. The neighboring tile for Mod+arrow is also the same regardless of the gaps.
- **A small tile** gives up at most a quarter of its length to the gaps. When there are many tiles and they get small, the gaps around them narrow and no tile disappears.
- A cell with only one window also has the edge gap.

| What | Gap |
| --- | --- |
| A maximized tile | Only the edge gap |
| Fullscreen | None |
| Dialogs, drawer, picture-in-picture | Follow their own rules |
| Overview | Shrinks with the zoom |
| The move map, the pictures of the tour | Drawn without gaps. They are pictures that show shares |
| The rectangle of a tile reported by IPC | The one on screen, that is, the rectangle with the gaps inset |

A finger on a gap behaves as follows.

- The [seam band](#seam-band) is the wider of 5 mm and the gap between tiles. The gap between tiles is all inside the band.
- On a long press, which side of the seam the finger is on decides the tile to lift. A press on the gap lifts a tile too.
- Holding a tile over a gap is the same as being on that side of the nearest tile.
- The edge gap has no band. Touching it does nothing.

Edge gaps that differ per side and rounded window corners are [open questions](open-questions.en.md#what-to-add-to-tile-gaps).

## Moving around

- **Three fingers** and the direction actions of gestures go one cell at a time ([Gestures](gestures.en.md)).
- **Mod+arrow** moves the focus to the neighboring tile inside the cell, and past the end of the cell goes to the next cell. In the next cell, among the tiles on the border that was entered, the one at the same height as the tile that was left (the same horizontal position when going up or down) receives the focus.
- **Mod+Shift+arrow** takes the window along. It swaps places with the neighboring tile (swapping with the main tile makes that window the main tile), and past the end of the cell it moves the window to the next cell, where it goes in like a new window in that cell's mode.
- Tapping a tile gives that tile the focus.

## Changing shares

- The width actions change the share that the focused tile takes **in its own split**. It is a share of the split, not of the screen width, so it means the same after rotation.
- In main tile mode there is one split, between the main tile and the rest area. When the focus is on a rest tile, the rest area widens and narrows. The shares among the rest tiles are always equal.
- Cycling (Mod+R) goes 1/3 → 1/2 → 2/3, widening and narrowing go by 1/6, and the share stays within 1/6 to 5/6.
- When the cell has only one tile, nothing happens.

## Seam band

The seams between tiles belong to the shell. One finger that starts in the 5 mm band centered on a seam is held by the shell until it is clear what it is ([Input ownership](input.en.md)).

| Action | Result |
| --- | --- |
| Drag across the seam | Seam drag. The seams between rest tiles in main tile mode cannot be dragged: this is the app's |
| Long press | Moving a tile |
| Tap, drag along the seam | The app's. The app receives it from the touch-down at the place that was touched |

- The reason taps and drags along the seam are given to the app: there are scrollbars next to seams, and the band that grabs is wide compared with the seam that is seen.
- All that is seen is a thin accent-colored line while the finger is down (and while the seam settles after release).
- The band exists only while the cell view is at rest. It is absent in the overview, in home, during a swipe between cells, and while one tile fills the cell, and where a popup or a dialog covers it the place is the app's.
- The left mouse button on the band also goes to the shell, like a finger.
- If the tiles of the cell are placed again while a seam is held (when a window opens or closes, when the order of tiles or the tile mode changes, when the display shows another grid), the seam lets go of the finger. The rest of the finger's movement does nothing.
- A seam that was settling stops where it is when a window opens or closes and when the order of tiles changes, and goes straight to where it was heading when the tile mode or the size of the grid changes and when the display shows another grid.
- **Drag**: the seam follows the finger one to one and the share of that split changes. It stays within 1/6 to 5/6 and gives a haptic tick on reaching an end. On release it goes by spring to the 1/6 nearest to the position projected with the speed of the hand.

## Moving a tile

A long press on a seam lifts the tile on the finger's side (the right or bottom tile when exactly on the line). The top border of a tile overlaps the app's title bar (CSD), so it is not used. This is the same action as rearranging in the [overview](overview.en.md).

- The lifted tile grows a little, gets a shadow, turns slightly translucent, and follows the finger one to one. The place it left is an empty plate.
- The place where it would land on the target under the finger is previewed as an accent-colored plate (the actual place after the drop), and a haptic tick is given when the target changes.
- **Over another tile**: over the middle (the middle half in both directions) it swaps places, and elsewhere it splits that tile in half toward the nearest side and goes in. When the direction of the split differs from the shape of the tile, it is remembered as a flipped split. The flip is relative to the shape, so it rotates with rotation and is kept in state restore.
- **In a cell in main tile mode**, dropping on a side chooses a position in the order of tiles. It is the same whether what is moved is a tile of that cell, a tile from another cell, or a dock icon.

  | Under the finger | Result |
  | --- | --- |
  | The side of the main tile toward the rest area | Inserted at the front of the rest |
  | Any other side of the main tile | Becomes the main tile, and the former main tile goes to the front of the rest |
  | A side of a rest tile in the direction they are laid out | Inserted before or after that tile |
  | Any other side of a rest tile | The same as the middle. This mode cannot split in that direction |

  - Dropping a dock icon on the middle of a tile gives the place of a new window (`tiles.main_new`), whichever tile it is over.
  - In a cell with only one window, that window is the main tile.
  - Places with the same result are the same target, so the preview does not change and there is no tick when the finger passes between them.
  - A place where dropping changes nothing is the same as a place with no target.
- **At a screen edge** (the top is below the top bar), when there is a cell on that side, the grid slides to the next cell. The lifted tile stays on the finger. The finger has to leave the edge and touch it again to go over once more. Dropping on an empty cell fills that cell.
- **On drop**, the moved tile and the tiles whose places changed go by spring from where they were drawn to their new places, taking over the speed of the finger. The moved window has the focus and that cell becomes the current cell.
- **Cancel**: dropping in place or where there is no target (the top bar and so on) changes nothing. If the grid had gone over to a neighboring cell, it returns to the original cell. Three or more fingers touching also cancels.

## Maximizing a tile

`maximize-tile` (Mod+Shift+F, four-finger spread) makes the focused tile fill the cell. It is separate from [fullscreen](fullscreen.en.md).

- The other tiles stay behind it in place (at the same size). Doing it again returns to the original split.
- It is undone in these cases: when a new window opens in the cell, when the focus goes to another tile of the cell (shortcut, a window icon in the top bar, the overview), and when a tile is moved and dropped into the cell. The preview when dropping on a maximized tile also shows the place after it is undone.
- While maximized there is no seam band, so the way to undo it by touch is the window icons in the top bar.
- The indicator is the focus border. Even when only one window is seen, the border is drawn if there are tiles behind it.
- It is not kept in state restore.

## Dialogs

A window with a parent (`xdg_toplevel.set_parent`: a file chooser, a password prompt, a pairing confirmation) does not become a tile and appears **in the middle of the display**.

- Reason: a dialog is something that has to be seen now for the task at hand. Attached to the parent tile, it goes off the display in a small tile and its buttons are not visible.
- The middle is the middle of the area the shell leaves (inside the top bar and layer bars, and above the keyboard if it is up). The dialog is told to fit inside that area, and if it is still too large its top left is aligned so that the title bar and the buttons are visible.
- Wherever the parent tile is, and whether or not it moves, the dialog stays in place. It is drawn above the focus lines of other windows and above the picture of a closing window.
- When the parent receives the focus, keys go to the dialog. When the parent is in another cell, the dialog is not seen along with it.

## How windows come and go

A window leaves the way it came in.

- **On open**: a window opened without a launch card (an app started with a shortcut, an app's second window, an app started from outside) comes out in place, a little small and faint, after drawing its first frame, and grows and becomes solid (`gesture.window_grow`). For a window opened with a launch card, the card does that.
- **On close**: the picture it drew last stays in place, shrinking and fading. That picture does not receive fingers and goes along when the cell moves.
- **The remaining windows** go by spring from where they were drawn to their new places. The size changes when the app redraws at the new size, so only the position moves.
- With reduce motion it only fades. Dialogs appear and close the same way.
- **Windows whose size changes late**: when a new size is requested from a visible window and the app does not draw at that size within 50 ms, the picture at that moment is baked and moved by spring from the drawn rectangle to the new place. This is to keep the window from jumping when a narrow tile is carried to a wide cell.
  - The old picture covers the rectangle keeping its aspect ratio and is cropped (not stretched).
  - When the app draws at the new size and the surfaces that hold a large part of the window (a quarter of the area or more) have changed, the old picture disappears over 80 ms. The reason for not looking at the root surface only: there are apps (Firefox) whose root commits at the new size first and whose content subsurface follows, which shows a black band.
  - If the content does not follow within 1 second, it disappears then. On fast devices that draw within 50 ms, nothing happens.
  - Reduce motion, fullscreen, and windows that have not drawn yet are skipped. The three times are constants, not config.

## Focus indicator

When two or more windows are seen on screen together, the focused window is marked. When one window fills the screen, nothing is drawn (a maximized tile has tiles behind it, so it is drawn). The count is of the picture after motion has ended. This is the shell's mark, not a window decoration ([principle](../design.en.md) 1).

- **Border** (`focus.border`, on by default): a rounded line is drawn **inside** the border of the tile. This is because, with no gap between tiles, a line drawn outside covers the neighboring window and is cut off at the screen edge. The color follows the accent color or is chosen directly.
- **Dim other windows** (`focus.dim`, off by default): a translucent black is laid over windows that are not focused.
- When the focus moves, the line slides by spring from the old tile to the new one, and the dimming also changes by spring. With `focus.highlight` off, nothing is drawn.
- With several displays, it is drawn only on the display that has the keyboard ([Multiple displays](multi-display.en.md)). The same goes for the lines and the glow below.

### Outside line

With `focus.border_side` set to `outside`, the line is drawn in the [gap](#gaps) outside the tile. It does not cover the content of the window.

- The condition for drawing outside is one per display: half the gap between tiles and the edge gap are both at least the line thickness. Otherwise all the lines of that display are drawn inside. It is not decided per tile or per side.
- The condition is judged with the gaps of the layout at rest. When zoomed out to the overview, the outside line thins with the gap (down to 1 px). The line does not move between inside and outside in the middle of a zoom.
- `focus.border_radius` rounds the **outer** corners of the line for an outside line (up to the line thickness). The inner side sits against the square window.
- The focus line drawn on an empty cell in the overview is always inside.

### Lines of other windows

With `focus.unfocused` (off by default) turned on, tiles without the focus also get a line of the same thickness and position in `focus.unfocused_color`.

- This line belongs to its window, so it is drawn at the same depth as the window. The line of a tile behind a maximized tile is hidden. The focus line is above all windows.
- When the focus leaves, the line of that tile appears, and when the tile receives the focus, the line disappears while the focus line slides in and covers it.

### Glow

With `focus.glow` (off by default) turned on, the color of the line spreads around the focus line by `focus.glow_size`, fading out.

- The glow also covers neighboring tiles and is cut off at the screen edge. It is below dialogs.
- It appears and disappears with the line, and slides along with the line. When zoomed out to the overview it shrinks with it.

## Showing moves

These make a change of cell or grid visible. All of them are config in the `[moves]` group and are on by default. The overview already shows the grid and its movement, so they are not done in the overview.

- **Move map** (`moves.map`): when the cell or the grid changes, the grid number and a small map appear at the bottom center of the screen. Each cell shows its tiles drawn small in their actual layout, so that how the cell is divided is visible, and the border of the current cell follows the movement of the screen exactly (the fingers, with three fingers). It disappears a moment (`moves.map_ms`) after the movement stops. It cannot be pressed, and it is shown above fullscreen windows too. It tells the same thing as the overview's cell list that appears during movement, so the list is off by default.
- **Cross-fade when changing grids** (`moves.grid_fade`): on going to another grid, the grid arrived at appears over the grid left behind as it fades. To a later number it comes growing from slightly small (it comes forward), and to an earlier number it comes shrinking from slightly large (it settles back). The grid being left is only a picture, and input belongs to the grid arrived at.
- **A carried window stays in place** (`moves.carry`): when a window is taken past the end of a cell, the cells slide but that window stays at its place on screen and then goes to its new tile place. The window is seen crossing between cells.
- **Move curve** (`moves.easing`): chooses a spring (default) or a timed curve as the shape of a cell change without fingers. A move thrown with the fingers is always a spring: this is the principle that release continues the speed of the hand. Moving again in the middle of a curve continues from the position and speed at that moment.
- **Pulling back while moving** (`moves.zoom`): while the cells move, the camera pulls back a little so that neighboring cells are seen, and comes closer as it settles. The pull-back is decided by the **remaining distance**, not by time, so the rule is the same for a curve or a spring and for any number of cells. While dragging with three fingers it follows the distance the fingers have opened one to one. The top bar, the dock and the move map do not pull back.
- **Edge glow at the end** (`moves.edge_glow`): when there is no further cell to go to, the edge on that side lights up briefly ([Gestures](gestures.en.md)).
- With reduce motion, the movements that come in from the side or grow are removed and only the fade remains, and pulling back is not done.

## State restore and presets

The spatial layout is given back after a reboot or after logging in again. State inside apps (tabs, documents) is not handled.

**What is kept**

- The [arrangement](arrangement.en.md) of all grids: for each grid its size and current cell, for each cell the tile shape (the splits, shares and flips of binary split, or the share of the main tile), the tile mode it owns and the window that was being viewed, and for each window its app ID and title.
- Besides that, the display each grid belongs to, the grid each display was showing, and the windows in drawers. The display of a grid is in [Multiple displays](multi-display.en.md).
- A window without an app ID is not kept, and neither is the tile shape of its cell.
- A cell without a mode of its own follows the `tiles.mode` of that time after restoring. The main tile share of an empty cell is not kept.
- The layout is saved to `~/.local/state/subline/session.json` every time it changes. Maximized tiles, fullscreen and picture-in-picture are not kept.
- A file in another format is not read, and a one-line notification says that it could not be read.
- When a reboot or shutdown begins (logind's `PrepareForShutdown`, with a delay inhibitor held until then), the layout of that moment is saved and nothing is saved after that. This prevents the layout from emptying as apps quit first and their windows close one by one. If the shutdown is canceled, saving resumes.

**Restoring**

- The next session places the saved arrangement at startup by the same path as `arrange`: the grids return to their saved sizes, a [waiting tile](home.en.md#a-tile-right-at-launch) for each window is laid in the saved cell with the saved shape, and the app is started again through its desktop entry. The tile shows the app's icon card. `session.restore` turns this off.
- The window of an app without a desktop entry is not restored, and its cell is filled like new windows, without a tile shape.
- In each cell the focus is, from the start, on the tile of the window that was being viewed.
- An activation token is not passed to the apps that are started again ([Going to a running app](home.en.md#going-to-a-running-app)). If one were passed, the app would call its window to the front with that token and subline would go to that window. The screen would then be in the cell of the window called last, not in the cell of `grid.start`, and the drawer of a window that came back closed in a drawer would open.
- **The same program is started once at a time.** When several tiles have the same first word in their launch command (even with different app IDs, like a browser and its web apps), only the first tile's command is run. After one window of that program arrives, if no more windows of that program arrive for `session.reopen_wait`, the commands of the remaining tiles that have no window yet are run all at once. If a window arrives in the meantime, the wait counts again from the start. An app that restores its own windows produces all of them in that time, and an app that does not waits only once regardless of the number of windows. At this point the program is already running, so all the later launches are handed to that program and do not fight over the profile. If two first launches are started at once, the second instance of an app that locks its profile leaves only an error window or runs twice and corrupts the profile, and an app that restores its own windows (VS Code) gets extra empty windows.
- **A process that has reconnected by itself is not started again.** If a process that had windows at a restart in place has already connected to the new image (Qt apps that reconnect), the tiles of that app, one for each window the process had (the tile whose saved title is most like that window's title), wait 30 seconds for the windows of that process without launching. If that process ends before it has brought all its windows, its tiles that no window has come to are launched as at login: some apps (Electron apps such as VS Code) only connect and end soon after. The tile of a process that is still alive and has brought no window within 30 seconds disappears without launching: launching would go to that running process, which could open one window too many. The remaining tiles are launched as at login. This is decided after accepting the clients that connected during the restart, so the app of a process that reconnects later than that is launched once more.
- A window goes into a tile of its app regardless of the order in which windows arrive. The matching rules are in [A tile right away on launch](home.en.md#a-tile-right-at-launch).
- **Several windows of the same app are told apart by their saved titles.** A window goes into the tile whose saved title is most like its own, and during the 30 seconds of waiting, when a window's title changes it swaps places with another window of that app so as to match the saved titles (the parts separated by " - ") better. This is because an app that restores its own windows first gives every window the same name and gives each its own a little later.
- A tile to which no window has come within 30 seconds of running its command disappears. A tile that is launched later counts from when it is launched. When an earlier tile disappears without a window, the next tile of that program is launched at once. The layout is not saved while waiting.
- The starting cell follows `grid.start`. An restart in place (`subline msg restart`) is not a new login, so regardless of the config each display returns to its last grid and cell.

**Presets**

The layout of a grid is kept under a name and laid out again later. A preset is a named [arrangement](arrangement.en.md), and laying it out is `arrange`: waiting tiles are laid at once, and the size of the grid and the splits of the cells become those of the preset. Starting the same program once at a time and swapping places by title are the same as in restoring.

- The file is `$XDG_CONFIG_HOME/subline/presets/<name>.toml` and can be edited by hand. The window id and the items that only `layout` reports (`current`, `pid`, `coming`, `fullscreen`) are not written.
- The tile mode a cell owns is kept. A cell that had none follows `tiles.mode` after being laid out.
- When no name is given, it is the largest of the numeric names + 1.
- **App rules**: on saving, the directory of each window's process and the per-app rules fill in the command. A terminal gets the command that reattaches to its session and the session's directory, and VS Code opens the folder in the window title. Other apps use their desktop entry, and the command is edited in the file by hand.
- A window that cannot be reopened (one without an app ID, or with neither a command nor a desktop entry) is not kept, and neither is the tile shape of its cell. If there is no window to keep, nothing is saved.
- When several unnamed saves are written at the same time, each gets a different number.
- App rules ask other programs, so they run outside the compositor's event loop. A save answers after the file is written. `subline msg layout` fills in the same rules on the CLI side.
- Where it is laid out: a preset of one grid goes to the chosen grid, otherwise to the current grid if it is empty, otherwise to a new grid. A preset that holds several grids goes to the grids of the numbers written in it. If a grid to lay out into has windows, it is not laid out. A preset that cannot be laid out is refused before the display is moved to that grid.
- A long press or a right click on a grid button in the overview opens the grid menu: the numbers 1 to 9 ([renumbering](multi-display.en.md#the-overviews-grid-buttons)), "Save as a preset" and the five most recent presets. Renaming and deleting are done in the settings app. Saving and failure are a one-line notification.
- Floating windows and keeping several displays at once are not handled.
