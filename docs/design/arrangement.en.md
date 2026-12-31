# Arrangement

[← Design](../design.en.md)

An arrangement is a document that lists the cells of grids, the windows of each cell, and the splits of the tiles. `subline msg layout` outputs the current layout as this document, and `subline msg arrange` changes the layout to match this document. It is the path by which an agent organizes open windows by task ([Agents](agents.en.md)). Opening one window and moving one window are done with a [place](#place).

## Shape

It is written in TOML, and is read as JSON when it starts with `{`. `layout` outputs JSON.

```toml
[[grids]]
number = 2
size = [3, 3]          # rows, columns. Without it, the grid keeps its size

[[grids.cells]]
at = [0, 0]            # the middle cell. x grows to the right, y upward
tiles = { split = { ratio = 0.5, first = "leaf", second = "leaf" } }

[[grids.cells.windows]]
id = 12                # an existing window

[[grids.cells.windows]]
app_id = "org.gnome.Console"   # a window to open
command = "kgx"
cwd = "/home/me/project"
```

The units of the document are grid, cell and window, and the document itself carries the revision (`revision`) that `layout` output. The name, type and meaning of each item, and whether only `layout` reports it, are output by `subline msg schema` ([Help that programs read](ipc.en.md#help-that-programs-read)).

- Grid numbers and the order of a window inside a cell (`active`) count from 1. A cell is written by its position (`at`) ([Cell positions](grid.en.md#cell-positions)).
- A cell with no window and no tile mode of its own is not written. A cell that is not written is an empty cell.
- If there is an unknown item, the document is not read. This is to keep a misspelled name from being dropped silently.
- A [preset](grid.en.md#state-restore-and-presets) is a named arrangement, and the file of state restore is an arrangement with displays and drawers added.
- Items that only `layout` reports are not read by `arrange`. `arrange` reads a cell's `active` only in a cell that holds only new windows.
- Dialogs, picture-in-picture and the windows of drawers are not in the document. A drawer's window is moved with a [place](#place).

## layout

- Outputs all grids, or the one grid of `--grid N`.
- `subline msg layout` fills in `cwd` and `command` for each window with the [app rules](grid.en.md#state-restore-and-presets). So removing the ids from the output document makes it a preset as it is.
- **The revision** is made from the placement of all grids (the size of the grids, the tile mode and splits of the cells, the ids and order of the windows). Titles, focus and the current cell do not change the revision. A document that outputs only one grid also carries the revision of all grids.

## arrange

Places the grids that the document holds as the document says.

**All at once or not at all.** The whole document is checked against the current layout before anything changes. If even one thing does not fit, nothing is changed and the answer gives the reason.

- The revision differs from the current one.
- Among the windows (waiting tiles included) of a grid that the document holds, there is one that is not in the document. This is to keep a window from being lost by leaving it out of the document.
- The same window, the same grid or the same cell appears twice. A grid number that does not exist, a cell position that the grid does not have, a window id that the grid does not have.
- The rows or columns of a grid are not an odd number from 1 to 9. There has to be a middle cell for login to start there ([Grid and cells](grid.en.md)).
- The number of windows in the split of the tiles differs from the number of windows of the cell, or the split and `mode` differ, or a share of a split is not between 0 and 1. `active` is 0.
- A window to open has no `app_id`, or has neither a `command` nor a desktop entry of that app.

**Placing**

- A window written in the document leaves where it was (even another grid) and goes to the cell it is written in.
- A cell uses the split of `tiles` if it has one, and otherwise the windows go in one after another like new windows.
- If `size` differs from the current one, the size of the grid changes. Cell positions are read in the new size. The middle is kept aligned, so a cell that exists in both sizes has the same position.
- A grid that does not exist is created as a grid of the display in hand and is not shown. A grid that would hold no window is not created.
- For a window to open, a [waiting tile](home.en.md#a-tile-right-at-launch) is laid at once and the app is started. No activation token is passed, and the wait is 30 seconds. The same program is started once at a time, and windows of the same app swap places by title while waiting ([Restoring](grid.en.md#state-restore-and-presets)).
- The answer is the new layout of the grids that the document holds, and the revision. A window to open appears with the id of its tile, and when the window arrives it has that id.

**The view and the keyboard stay as they are.** No display goes to another grid or cell. Each grid stays in the cell it was in (if the size changes, where that cell has moved to), and if the window that had the keyboard remains in that cell, it keeps the focus. Maximizing is undone in a cell that was rebuilt. A fullscreen window is fullscreen if it remains the visible window of its cell ([Fullscreen](fullscreen.en.md)).

## Place

A place is where a window goes: a grid and a cell, or the drawer of an edge zone. In the CLI it is written as `--grid N [--cell x,y]` or `--drawer <zone>` (as in `left.bottom`).

- If no cell is written, it is the cell that grid is in.
- A grid that does not exist is created as a grid of the display in hand and is not shown.
- **A request with a place does not change the view or the keyboard.** No display goes to another grid or cell, and the visible window of each grid stays as it is. When the window that has the keyboard is moved, the keyboard goes to a window that remains in that cell. If the visible cell was empty, the window that goes into it receives the keyboard.
- A request that is refused changes nothing. A grid that does not exist is also created only when the request is carried out.
- A drawer holds only one window. Nothing is placed in a drawer that holds a window or is waiting for one. The drawer does not come out.

**open**

`subline msg open <what to open> [floating|place]` opens what a binding opens (`terminal`, `terminal:<command>`, `files`, `browser`, `spawn:<command>`) and answers at once with the id the window will get.

- Use `floating` in place of a destination, as in `subline msg open spawn:<command> floating`, to [float the window above the current cell's tiles](grid.en.md#floating-windows-in-a-cell). Only `open` accepts `floating`.
- In a cell, a [waiting tile](home.en.md#a-tile-right-at-launch) is laid at once. The card is the program name of the command and, if there is an app of that name, its icon.
- A drawer waits for the window that comes from that command, and puts the window that arrives in it closed.
- The waiting time is 10 seconds, the same as for an app opened from home.
- A window goes to that place if it belongs to the process of that command (or a descendant of it). A new window that no place recognizes as its own is received by the cell that has waited longest if there is a waiting cell, and otherwise by the drawer that has waited longest. This is because of apps that are started over D-Bus or whose window is produced by a process that is already running. So if a window of another app arrives first while waiting, that window can take the place.
- When a place is given, no activation token is passed. If one were passed, the window would be called to the front and the view would change.
- Without a place, it is laid in the cell in hand, like that binding.
- When the tile is laid in the cell shown now, home goes down if it is up, and the cell view is shown. The grid and cell shown and the keyboard stay.

**move-window**

`subline msg move-window <id> <place>` moves one window or one waiting tile to that place.

- A window moved to a cell goes into that cell like a new window. The cell it was in is divided again among the remaining windows.
- A drawer's window is also moved to a cell or to another drawer.
- A waiting tile does not go to a drawer. A dialog follows its window, so it is not moved.
