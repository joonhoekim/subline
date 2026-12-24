# Drawer

[← Design](../design.en.md)

A drawer is a place that holds one window outside the grid. Opened, that window comes out from an edge and floats over the grid's windows; closed, it is not visible. Closing does not end the app, so the next time it is opened it looks exactly as it did when closed.

![Following a finger dragged down from the top edge, a drawer has come out and floats over two tiles. The drawer keeps a gap around it and has a bar at its top.](../figures/drawer.svg)

## What it is for

It is for using another app briefly while leaving the work at hand (cells and tiles, focus) as it is. There is no need to go to the cell where that app is and come back.

| Use | What is wanted of the drawer |
| --- | --- |
| Move files with the file manager and carry on in the tile at hand | The drawer and the tiles below are used together (drag and drop, paste) |
| Open a notes app and write at once during a call | Input goes to the drawer as soon as it opens. It can be used wide too |
| Keep an app that is looked at often, such as chat, and look at it quickly | Look and close at once. The app stays alive while closed |
| Open a terminal briefly | What was running keeps running while closed |

## Words

There are four things to do, in two pairs. They are not mixed.

| Word | Meaning |
| --- | --- |
| **Open**, **close** | Shows and hides the window in the drawer. The window stays in the drawer |
| **Put in** | Moves a tile of the grid into a drawer. The tile leaves the grid |
| **Take out** | Moves the drawer's window to a tile of the current cell. The drawer becomes empty |

## Principles

- **It is not a floating window.** An open drawer does not change the size or place of tiles, and it is not moved or resized by hand. Even when it floats in the middle, it has one place ([Why a grid](why-grid.en.md)).
- **It is a place tiles go in and out of.** A window is either a tile of the grid or in a drawer, and moves between them by putting in and taking out.
- **Closing is not quitting.**
- **A drawer closes only when told to close.** Pressing outside sends the press and focus to the window below, and the drawer stays. What is visible is used as it is seen.
- **It is handled in one place, the bar on top of the drawer.** There are not several ways to handle it, such as a grip, pinning, or a gesture that pushes the bar to close.
- **There are no numbers.** Drawers are mostly called by an edge, so they are told apart by whose they are: an edge zone's (one per zone), a key binding's, and nobody's (a tile put in on the spot). Keys without a number follow the **recent drawer** (the one last opened or filled).
- **What it opens follows the default apps.** When the default terminal or file manager is changed, the drawer follows without editing the binding.
- **A drawer filled on the spot appears in the dock.** The user knows where the drawers of edges and keys are and what is in them, but forgets the ones filled on the spot.

## Opening and closing

- **Edge zone**: bind `drawer` or `drawer:<what to open>` to a zone ([Gestures](gestures.en.md)). A swipe brings that zone's drawer out of that edge following the finger. If the position projected at release passes the distance of a one-shot action it comes fully out, and otherwise it goes back in. A tick is given when the boundary is passed. No zone is bound by default.
- **What it opens**: when a drawer opens empty, it opens what the binding says. This is written in the binding, so there are no separate settings per drawer.

  | Binding | What it opens |
  | --- | --- |
  | `drawer` | Nothing. An empty drawer comes out showing home, and the app chosen opens there (below) |
  | `drawer:terminal`, `drawer:terminal:<command>` | The default terminal, or that command in it. The shell knows each terminal's launch arguments |
  | `drawer:files`, `drawer:browser` | The default file manager, the default web browser |
  | `drawer:spawn:<command>` | That command |

  The same words (`terminal:<command>`, `files`, `browser`) bound to a key or zone outside a drawer open as an ordinary window.
- **An open empty drawer takes the next new window.** The first window newly created on that display comes to the drawer, not to a tile. Windows are not recognized by process or app_id, so this also works for apps where one process holds all windows (file managers, browsers).
  - A drawer that opened something waits only 15 seconds. If an app that was already running only brings its own window forward without a new window, this keeps the drawer from taking an unrelated window created afterwards. During that time the same thing is not opened again.
  - An empty drawer that opens nothing waits for as long as it is out.
- **Home in an empty drawer**: an empty drawer that opens nothing shows the search and app grid of [home](home.en.md). Anything opens in the drawer without calling home separately.
  - On opening, the keyboard goes to the search at once. The on-screen keyboard comes up when the search box is tapped.
  - Choosing an app, a `>` command or a settings page brings its window to the drawer. "Opening…" is shown until the window comes, and home returns if it does not come within 15 seconds.
  - Choosing an open window brings it to the drawer, and so does choosing an app that brings its window already there forward without a new one.
  - A shell action chosen in the search closes the drawer and then runs. Only opening the terminal opens in the drawer.
  - Esc clears the query, and closes the drawer when it is empty. Pressing outside only takes the keyboard away, and the drawer stays.
  - Home called over windows steps back when an empty drawer comes out. Home on an empty cell stays as it is behind the drawer.
- **Keys**: a drawer bound to a key opens on the display that has the keyboard, and closes if it is open there. `drawer:<zone>` opens that zone's drawer by key. A drawer that was open on another display comes over to this one.
- **One per display**: opening a drawer closes the other drawer on that display.
- **The edge it comes from**: a zone's drawer comes out of that zone's edge, and other drawers from `drawer.side` (top by default). A drawer opened from the dock uses that edge too.
- Going to the **overview** closes the drawer, and opening a drawer in the overview leaves the overview. It comes out over the cell view, home, and fullscreen windows. While locked it is not drawn and receives nothing.
- **While closed**: nothing is drawn (no tab or hint remains). The window receives no frame callbacks and is told `suspended`. The process keeps running.

## Position and size

- **Where it appears** (`drawer.place`): the default is the edge (it sticks beside the bound edge), and it can be changed to the middle. In the middle too, the drawer comes in from that edge following the finger and settles in the middle.
- **Gap**: wherever it is, the drawer keeps a gap (`drawer.gap_mm`) around it. This is the same when it sticks to an edge and when it is maximized. It is there so that it looks distinct from tiles.
- **Size**: along the edge it uses the whole work area (what is left without the top bar, layer surfaces, and a raised on-screen keyboard) minus the gap. Perpendicular to the edge it is `max(drawer.ratio × that length, drawer.min_mm)` and does not exceed the work area. The reason for having both a ratio and a minimum in mm: on a tablet held in landscape half is right, and held in portrait half is too narrow and the minimum wins. If the app's minimum size is larger, that is followed.
- **Maximize**: only the gap is taken from the work area. It is still a drawer, neither fullscreen nor a tile. It is remembered per drawer.
- **Stacking order**: above windows and fullscreen windows, and below [picture-in-picture](pip.en.md) and the dock, the on-screen keyboard, panels, and the top bar.
- The window is told the drawer's size (in the state tiled on all four sides) and draws at that size. A window that draws at another size is drawn at the top left and is clipped outside the drawer. Popups are not clipped. The window's dialogs appear in the middle of the drawer.

## The drawer's bar

One bar on top of the drawer holds the window's title and four buttons. A button has the minimum width of a finger target.

![The drawer's bar. At the left end a dim close-app button, after it the window's title, and gathered at the right end the take-out-to-a-tile, maximize, and hide buttons in that order.](../figures/drawer-bar.en.svg)

- **Position of the buttons**: close app is alone at the very front (dim), the title comes after it, and at the end of the bar take out to a tile, maximize, and hide are gathered in that order. Hide, used most often, is at the drawer's corner and so the easiest to press, and close, which cannot be undone, is the length of the bar away from them.
- **Take out to a tile**: the window becomes a tile of the current cell of the display the drawer is out on, and receives focus. The drawer becomes empty and closes.
- **Maximize**: turns maximize on and off.
- **Hide**: closes the drawer. The window stays in the drawer.
- **Close app**: asks the window to close (the same as `close-window`). When the window closes, the drawer becomes empty and closes. An app that asks whether to save shows its question inside the drawer.
- The title is the window's title (the app_id if there is none), and an empty drawer's is "Drawer". The title of a drawer that has the keyboard is bright.
- The bar belongs to the shell: neither a finger nor the mouse on the bar goes to the app. Pressing the bar sends the keyboard to that drawer.
- It is an exception to [principle](../design.en.md) 1. The shell does not draw window decorations, but the drawer's title and buttons belong to the shell screen that the drawer is, so the shell draws them.
- Server-side decoration is announced to the app, so apps that follow it (Qt apps, many terminals) have one bar. Apps that draw their own header bar (GTK, libadwaita) get the drawer's bar as one more on top of it. What to do about this is not decided ([Open questions](open-questions.en.md)).

## Putting in and taking out

- **Putting in** (`send-to-drawer`): puts the focused tile into a drawer. If an empty drawer is out on that display (whoever's it is), the tile goes in there and is visible at once; if not, it goes in closed to an empty drawer that is nobody's (one is created if there is none). To put a tile into a zone's drawer, open that drawer empty and put it in.
- If a drawer has the keyboard, `send-to-drawer` does not put in: it takes out that drawer's window.
- **Putting in with a finger**: long-press a tile in the overview and drop it on the dock (below).
- **Taking out**: the button on the bar, `send-to-drawer` in the drawer that has the keyboard, the dock's menu.
- Over IPC, a window is put into and taken out of a zone's drawer, and an app is opened directly in a drawer ([Place](arrangement.en.md#place)). The drawer does not come out.
- Dialogs and picture-in-picture windows do not go into a drawer. A window in a drawer does not become fullscreen (if it asks, the answer is its current state as it is).

## Keyboard

| Key | Action | What it does |
| --- | --- | --- |
| Mod+\` | `toggle-drawer` | Opens and closes the recent drawer. If there is none yet, opens an empty drawer. It is the convention of the key that drops down a terminal |
| Mod+Shift+\` | `send-to-drawer` | If a drawer has the keyboard, takes out its window; if not, puts in the focused tile. The drawer it went into becomes the recent drawer |

- A key that opens a specific drawer is bound in `[keys.bind]` (`"Mod+T" = "drawer:terminal"`, `drawer:left.bottom`).
- **Focus**: on opening, the keyboard goes to the drawer's window, or to the search inside if the drawer is empty. Pressing outside sends it to the window below, and pressing the drawer (the bar too) sends it to the drawer. On closing, or when the cell view's focus changes by a key or gesture, it returns to the focused window of the cell view. `close-window` closes the window of the drawer that has the keyboard, and the drawer itself while an empty one's search has it.
- **On-screen keyboard**: writing in the drawer's window raises the keyboard on the display the drawer is on, and it goes down when the drawer closes.
- **Over home**: while a drawer holding a window has the keyboard, characters and Esc from the physical keyboard go to the drawer's window, not to home's search. While an empty drawer is out, Mod+Space does not call home but gives the keyboard to the search in the drawer.

## Dock

- **What appears**: among the drawers that open nothing, those that hold a window: drawers that are nobody's, and drawers whose binding is gone (when the zone or key was bound to something else). This keeps a window whose binding is gone from being trapped with no way to reach it.
- They are drawn after the running apps, past a divider, in the order created, as the app icon of the held window with a drawer mark on it. A window in a drawer is not counted as a running app.
- **Tap**: opens that drawer on that display, and closes it if it is open. The dock goes down.
- **Long press** (the right button for the mouse): a menu with the window's title, "Take out to a tile", and "Close app". Drawer icons are not pinned or reordered, so dragging does not lift them.
- **Putting in with a finger**: long-pressing a tile in the overview and dropping it on the dock puts it in. It is the reverse of dragging a dock icon onto a tile ([Overview](overview.en.md)). While a tile is lifted, a place to drop is shown at the end of the dock even if there is no drawer at all, and it can be dropped anywhere on the dock's plate. A launch card (a tile waiting for a window) cannot be put in.
- **Animation of the dropped tile** (`drawer.drop_effect`): it shrinks toward where it was dropped on the dock and fades (default), fades in place, or disappears at once. The window is asked for the drawer's size only after the animation ends, so the shrinking picture does not change midway.
- In a shell with the dock turned off, this list does not exist.

## With the rest

- **State restore**: a window in a drawer is a window that was being worked in, so it is kept and revived (whose drawer, the app_id, maximize). The app is launched again (without an activation token: with one, the window would open the drawer with that token), and of the windows that come back, the first whose app_id matches is put into that drawer, closed. If the same app also has windows in the grid, which window goes to the drawer is the order of arrival.
- **Multiple displays**: a drawer belongs to the session, not to a display, and on opening it comes out on the display that has the keyboard. If the display it was open on is removed, it closes.
- **Taskbar** (foreign-toplevel): the drawer's window is in the list too.
- A window in a drawer is visible only when opened (in the dock as well), and is not in the overview or in window switching.
- Drawers of the top and bottom edges use that whole side, not the width of the zone that was used.
- **[Picture-in-picture](pip.en.md)**: the way the compositor handles a window outside the grid, and not drawing while closed, are the same. Picture-in-picture is a small video window recognized by a rule; it stays in a corner and is not saved. A drawer is a place tiles go in and out of; it sticks to an edge and disappears.
