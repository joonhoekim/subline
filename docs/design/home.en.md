# Home

[← Design](../design.en.md)

Home is where new work starts: this document covers the app grid, search, the command palette, and what a cell without windows looks like. There is no separate launcher: home is the launcher (Mod+Space).

## Home is the current cell's home

- The cell view of a cell with no windows is home (an empty cell). The cell view is where open windows are shown, so with no windows it shows the place to start new work ([principle 3](../design.en.md)).
- Going to an empty cell shows home, and when a cell's last window closes the view goes to that cell's home.
- Home moves with the cell, vertically and horizontally. Dragging an empty neighboring cell in with three fingers brings its home in under the fingers, and dragging from an empty cell's home brings the neighboring cell's windows in as in the cell view.
- An empty cell's cell view and home look the same, so nothing moves between the two. Going to a cell with windows leaves home for that cell view.
- The dock is always at the bottom of home, and the app grid ends above the dock. While cells move, the dock does not move with home: it fades and appears again in place ([Bottom edge and dock](bottom-edge.en.md)).
- The overview can be entered without any windows, because it is where the empty grid is seen and a grid and a cell are chosen ([Overview](overview.en.md)).

| Situation | Behavior |
| --- | --- |
| Session start | Starts at home if the starting cell has no windows |
| The last window closes | Goes to that cell's home |
| Tap on an empty place in home, the cell view shortcut | Stays at home |
| Bottom edge drag, the overview shortcut, four fingers in home | Same as in an empty cell |
| Three fingers | Goes to the neighboring cell. At the end of the grid, only a rubber band |

## Home over windows

When home is called in a cell with windows (Mod+Space, the home stage of the bottom edge, the circle at the left of the top bar), home appears over those windows. `home.style` decides its shape.

- `full` (default): the whole screen is home. It appears as much as the bottom drag fades the cell view, rising into place from slightly below.
- `window`: a plate in the middle of the screen. Its size is `home.window_width` and `home.window_height` (shares of the screen), and it sits between the bottom of the top bar and the top of the dock. The plate has only the search box and the app grid: the clock and the date have no room and are left out.
- With `window`, the windows around it stay in place without zooming and are dimmed. The windows do not shrink while it is dragged up from the bottom edge either. A tap outside the plate leaves home.
- An empty cell's home is the cell itself, so it is always full screen. While moving with three fingers between a cell with windows and an empty cell, the shape follows the current cell.

## Dismissing

Like Spotlight, home is dismissed when the keyboard leaves. When another display is pressed or touched, or a shortcut moves the keyboard:

- The home search on the display that was left ends.
- A home called over windows closes and the view returns to that cell's windows.
- An empty cell's home is the cell itself, so it stays and only the search ends. If it is a home raised as an overlay (see Empty cells below), the overlay comes down.

Home search is separate for each display. After the keys have gone to another display, they never enter the old search.

## Home in an empty drawer

When an empty [drawer](drawer.en.md) comes out, home's search and app grid appear inside it, and what is chosen opens in the drawer. As with the panel, the clock and date are left out. Meanwhile that display's home search is the drawer's, and Mod+Space goes to the drawer's search too.

## App grid

![The home screen: from the top, the clock and date, the search box, a row of frequent apps with a divider below it, the grid of all apps, and the dock at the bottom](../figures/home-layout.en.svg)

- Installed apps (.desktop entries) are shown in name order. `NoDisplay` and `Hidden` entries are hidden, and the name is the `Name[..]` for the language. An app without an icon gets its first letter drawn on a tile in the app's color.
- `OnlyShowIn` is not followed: apps that ask to be shown only on other desktops, such as GNOME-only entries (GNOME Settings, for example), are shown too. As long as those apps can be used, hiding them separately only adds complexity. If they are unwanted, remove or hide them. An entry with `subline` in `NotShowIn` is hidden. So this differs from the XDG menu specification.
- When an app is installed or removed, home, the dock and the icons follow soon, without logging in again. The `applications` folder of each data folder is watched for entries created, removed or renamed. An entry file edited in place is seen at the next change or at restart.
- The app grid scrolls with a one-finger drag, the wheel and the touchpad ([Common interaction](interaction.en.md)). While home is visible, the wheel belongs to home.
- Tapping an app launches it. Tapping a place that is not an app leaves home: a home over windows goes to the cell view, and a home raised over an empty cell goes down to that cell's content (see Empty cells below).
- The positions of the clock, the date, the search box and the app grid move down with the text size ([Screen color and ease of viewing](color.en.md)).

### Hiding

Apps listed in `[home] hidden` (desktop ids, case-insensitive) are left out of the app grid and of search.

- A running window of such an app still appears in the dock and the overview with that app's icon and name. Finding an app does not look at hiding.
- In home, an app is hidden with "Hide from home" in the app menu. Undoing it is done in the settings app.

### App menu

A long press on an app icon ([Common interaction](interaction.en.md)) or a right click opens, below the icon (above it near the end of the app grid), the same menu as the dock's.

- The title is the app's name, and the rows are the app's desktop actions (such as "New Window" from `Actions`, in the order written), "Pin to dock" or "Unpin from dock", and "Hide from home".
- Lifting without moving leaves the menu open and opens nothing.
- Tapping a row does that thing and closes the menu. An action gets a tile like an app launch (it does not go to a running app). Pinning appends to `[dock] pinned`, and hiding adds to `[home] hidden`.
- Tapping outside only closes it and does not go to the cell view. It also closes when the search text changes or home is left.
- The menu is visible only on the display that opened it. It appears growing from the pressed icon, and on closing it shrinks and fades along the same path.

### Dragging to the dock

If the finger that opened the menu by a long press moves on, the menu closes and the icon is lifted at the dock's size and follows the finger. From then on it is the same as an icon dragged from the dock ([Bottom edge and dock](bottom-edge.en.md)).

- Dropped in the dock's pinned section, it is pinned at that position.
- Dropped outside the dock (over home), nothing changes. An app that is not pinned shrinks away where it was dropped, and an app already pinned returns to its place. Unlike a drag from the dock, this does not unpin: a drag that starts in home is meant to pin.
- When there is no dock (no pinned apps and no running apps), an empty dock appears during the drag as a place to drop.
- The icon in the app grid stays in place.

## A tile right at launch

Launching an app from home creates that app's tile at once and the view goes to the cell view. So that home does not stay and block other actions while the app starts, a waiting app is treated like an ordinary tile.

- A tile without a window is created where the new window will be placed, and it shows a card (with the app icon in the middle) grown from that app's icon.
- That tile is like any other tile: focus moves to and from it, it is moved by keys and by hand and sent to other cells and grids, it appears in the overview with a label and a ✕, and it is a place to drop other tiles. Meanwhile the windows beside it are used as usual.
- When the app's window arrives, the tile becomes that window where it is at that moment. When the window draws something, the card fades and the window is revealed.
- Several apps can wait at once. The arrangement is not saved while they wait.

**Which tile a window goes to**

This is decided once, at the window's first commit. In order:

1. If it is a window of an app that state restore will put back in a drawer, that drawer ([Drawer](drawer.en.md)).
2. Among the tiles waiting for a specific app (state restore, presets), the one for that app. If the window was opened by the process of the launched command (or a descendant), that tile; otherwise the tile whose saved title is the closest match, and on a tie the tile that has waited longest.
3. An open empty drawer.
4. A tile with no specific app (home, dock, the terminal action). If the window was opened by the process of the launched command (or a descendant), that tile; otherwise the tile that has waited longest. This is because apps woken over D-Bus and single-instance apps have another process open the window.
5. If none of these, it enters the current grid as a new window.

A tile for a specific app does not take another app's window. This keeps the window of a web app that the browser revived by itself from taking the browser's tile.
- The icon of a waiting tile appears in the row of window icons in the top bar. The dock shows the app as running only after the window has arrived.

When the tile goes away:

- When no window arrives within the waiting time. It is 10 seconds for launches from home, and 30 seconds for state restore and presets.
- When the command fails (a notification says so).
- When the app hands the activation token to its own already running window and that window comes forward (below).
- When the user closes it (the close action, the ✕ in the overview, closing a cell). The launch is not undone, so a window that arrives afterwards gets its own tile.

What works the same way:

- Pinned apps in the dock, opening at a place in the overview by dragging from the dock (the tile is created where it was dropped), and actions in the app menu.
- The terminal action (`terminal`). If the chosen terminal is in the app list, the card has that app's icon and name; if not, the program name and a terminal icon. The card does not grow: it fills the tile from the start.
- State restore and presets. They are laid out at the saved places from the start, and no activation token is handed to the app ([State restore and presets](grid.en.md#state-restore-and-presets)).
- A command launched without an icon (a `spawn:` shortcut, a command in the command palette) waits for its window without a tile.

Opening a `SingleMainWindow` app again while it is loading goes to that tile. Growing and fading follow `gesture.spring_omega` and reduce motion, like the other springs after the hand is lifted.

## Going to a running app

Opening an app that keeps a single window again goes to that app's window instead of starting a new one. `launch.raise` (on by default) decides this.

- When subline launches an app (home, Enter in search, a pinned app in the dock, the terminal action, opening settings), it passes an activation token it made as `XDG_ACTIVATION_TOKEN` and `DESKTOP_STARTUP_ID`.
- A single-instance app (GTK, Qt) hands that token to its running self to call its own window, and subline goes to that window (xdg-activation in [Wayland protocols](protocols.en.md)). The waiting tile is folded away at that moment.
- For an app that opens a new window, a new window comes.
- An app whose desktop entry has `SingleMainWindow=true` is not launched if it has a window: the view goes straight to that app's most recent window.
- When turned off, no token is passed (an inherited token is removed too) and the app is only launched.
- Apps that state restore launches again are not given a token, regardless of the setting ([State restore](grid.en.md#state-restore-and-presets)).

## Search

The search box is below the clock and the date.

- Tapping it puts input from the on-screen keyboard (OSK) and the physical keyboard into the shell's text field, and filtering is immediate, including the character being composed.
- Home has nowhere else to type, so typing a character on the physical keyboard starts a search without tapping the box. The OSK does not come up then.
- Apps are searched by name, `GenericName` and `Keywords`, and ordered: apps whose name starts with the search text, apps whose name contains it, then the others.
- **Search text typed with another layout on** is found too. The search text and the names are compared as the keys that type them: `ㅠㄱㅁㅍㄷ` typed with Hangul on finds `brave`, and `alffldmltjwo` typed with Hangul off finds `밀리의서재`.
  - Hangul is turned into the key positions of the 2-set layout, other characters into the key they are on in the session's xkb layouts (those of the [input languages](languages.en.md), for example `us` and `ru`). A Russian name typed without switching the layout is found the same way.
  - When two layouts have the same character on different keys (y and z in `us,de`), only the earlier layout's position is known. It is useful between layouts whose characters differ (Hangul, Cyrillic, Greek).
  - Shift is not told apart.
  - Search text of one key is looked for too (`ㅠ` finds `brave`). One character matches many names (`a` matches every Hangul name with ㅁ) and makes the list long, so with `home.search_one_key` off the search starts from two keys.
  - What matches as written comes first, and what matches only by keys comes after. Apps, windows and settings each do so. The command palette does not reorder and only filters.
  - Characters an outside input method (Japanese, Chinese) composed cannot be told by the keys that typed them, and are found only as written.
- The app grid ends above the keyboard, and the dock goes down behind the keyboard as far as the keyboard comes up.
- Tapping an empty place ends the search, and leaving home clears the search text.
- Esc first closes the app menu, then ends the search, and when not searching leaves home (a home raised over an empty cell is lowered). No app has focus in home, so Esc is not passed to an app ([Common interaction](interaction.en.md)).
- Ctrl+A selects the whole search text, Ctrl+C and Ctrl+X put the selected search text on the clipboard, and Ctrl+V pastes the clipboard's text as one line. A password field accepts paste only.

### Choosing with the arrow keys

- When there is search text, the first slot is selected, so Enter opens the first result.
- ↑↓ move a row at a time, ←→ a slot at a time. If a row is short, ↑↓ go to the same position in that row or to its last slot. The row of frequent apps, the rows of a category and the rows of search results also count one row each.
- If the selected slot is outside the visible area, the view scrolls only as far as needed to show that row fully.
- When the search text changes, the selection is the first slot again. Pressing an arrow key when not searching starts the selection from the first app.
- The selected slot is shown by a rounded plate behind the icon and the name. Leaving home forgets the selection.

### Widening search

When there is search text, row-shaped results scroll together with the app grid, besides the app slots. From top to bottom:

1. The calculator's answer
2. App slots
3. The "Open Windows" header and window rows
4. The "Settings" header and settings rows

A row is an icon, a title and a dim description at the right. Enter and a tap do that row's thing. The first slot is whatever is at the top: the calculator's answer if there is one, otherwise the first app. "No apps found" appears only when there are no results at all.

- **Calculator**: if the search text is an expression made only of digits, `+ - * / × ÷ ^ %`, parentheses and decimal points, and has at least one operator (a leading `=` is skipped), an answer row appears. `%` is remainder and `^` is power. The answer has up to 12 significant digits, and no decimal point if it is an integer. On division by zero or a result that is not a number, there is no row. Choosing it puts the answer on the clipboard, the description changes to "Copied", and the view stays at home.
- **Open windows**: among the windows of all grids, those whose title or app name contains every word of the search text, in order of recent use, up to five. Choosing one goes to that window (the same as going to a window from the dock).
- **Settings**: from what the settings app's search finds (pages and items), those that contain every word, pages first, up to four. The description is the place ("Edges › Dock and Home"). Choosing one makes the settings app open that page and highlight the item briefly. Without the settings app there are no settings rows.

## Command palette

If the search text starts with `>`, a list of commands appears instead of apps and the other results. Typing only `>` shows every command, so what can be done is seen at once. Only those containing every word typed after it remain.

| Group | What | When chosen |
| --- | --- | --- |
| My commands | Commands listed in `[home] commands` (name, command, `terminal`) | Runs it. With `terminal`, inside the default terminal |
| Shell actions | subline's actions that can be bound to shortcuts. The description is the bound shortcut | Ends the search and acts as if the shortcut was pressed |
| Run directly | The text typed after `>`. Two rows, "Run" and "Run in Terminal" | Opens the typed text with `sh -c`, or inside the terminal |

- Among shell actions, the actions of the whole shell come first and the actions on the current window after. Home and rotating the window have no meaning in home and are left out.
- When only `>` is typed, nothing is selected, so Enter does nothing. Typing anything more selects the first row.
- Running ends the search, and when a window appears the view goes to the cell view as with an app launch.

## Categories

If categories are listed in `[[home.categories]]` and `home.categorize` (on by default) is on, the app grid is grouped by category.

```toml
[[home.categories]]
name = "개발"
apps = ["code", "dev.zed.Zed", "com.mitchellh.ghostty"]
```

- The config is the single source of truth. Home does not read the categories apps give (`Categories=`). The categories apps give are hard to use as they are: odds and ends pile up in one category (`Utility`), apps that do the same job are split across categories, and some apps have no category. So the categories the user sets are the base, and the apps' categories are an aid for filling them.
- Each category is a box with a rounded border, and its name sits in a break in the box's top line (like a fieldset). The name is larger than app names. Everything is laid open, with no depth such as folders.
- The order of the categories and of the apps in them is the order written. One app can be in several categories, and it appears in each.
- App ids are as for hiding (case-insensitive, with or without `.desktop`). The id of a removed app is kept, so the app returns to its place when installed again.
- Hidden apps are left out, and a category with no visible apps has no header either. Apps in no category come at the very end under "Other", in name order. If there is no visible category at all, the app grid is one block.
- The row of frequent apps stays above. When there is search text, results are in rank order without categories.
- If categories are listed, a button at the right end of the search box turns categories on and off (it writes `home.categorize` to the file). When on, its plate is shown; when off, its picture is dim.

### Filling from the apps' categories

This happens only when pressed in the settings app. It is a convenience for users who manage categories by hand instead of leaving them to an agent.

- Only apps that are not hidden and are in no category yet are affected. What is written is not touched.
- The app is put into every one of its freedesktop main categories (`Audio` and `Video` are one category with `AudioVideo`).
- The name of a main category is the one in the current language. If a category with that name exists, the app goes there; if not, a new category is added at the end in a fixed order (Internet, Office, Development, Graphics, Sound and Video, Games, Education, Science, Utilities, System, Settings).
- Added apps are appended to the end of the category in name order. Apps that state no main category stay in "Other".
- The result is reported with a toast and can be undone.

## Frequent apps

If `home.frequent` (on by default) is on, when there is no search text a row of frequently opened apps (up to the number of columns) is placed at the very top of the app grid, and all apps come below a thin divider (those apps appear there again too).

- Every time subline opens an app (home, search, an action in the app menu, the dock, and going to a running app too), it records the time, up to the most recent 20 per app, in `$XDG_STATE_HOME/subline/launches.json`.
- The score is the number of launches decayed by the days that have passed (half-life 7 days). The order is by score, then by name.
- Hidden apps are left out, and if nothing has ever been opened there is neither the row nor the divider.

## Keeping text readable

The white text of home must be readable even when the background image is bright.

- Home's text (app names, the clock, the date, the search box, result rows) is drawn over a soft dark shadow. Its strength is `home.label_shadow`. It is not used for the first letter on the tile of an app without an icon.
- When the background is an image (`background.image` or a background-layer client), a dark scrim is laid over it while home is visible. Its strength is `home.scrim`, and it deepens and lightens as home appears and disappears. A solid background is a color the look chose, so it gets no scrim.

## Empty cells

An empty cell is drawn in layers: background, content, dock. The dock is always there, whatever the content.

The content is chosen with `empty.content`, and the same one is used for every cell.

| Content | What is shown |
| --- | --- |
| `cover` | The cell cover: the clock and date at the same place as in home, a large cell name around the middle ("Cell (x,y)", [Position of a cell](grid.en.md#cell-positions)), a small grid map below it (only this cell bright), and the hint "Swipe up for Home" above the dock |
| `home` | Home |
| `none` (default) | Only the background and the dock |

- If `empty.follow_physical` (off by default) is on, instead of the chosen content it shows home when there is no physical keyboard and nothing when there is one. Detection is the same as for the on-screen keyboard ([On-screen keyboard](osk.en.md)).
- The cell cover moves with the cell.

### Raising and lowering home

Over nothing or over the cell cover, home comes up from below like a page, and the cover is pushed up by the same amount.

![On the left, a cell cover with the clock and date, "Cell 5", a small grid map with only this cell bright, the hint "Swipe up for Home" and the dock. On the right, home dragged up by a finger comes up from below like a page and the cover is pushed up by the same amount, while the dock stays in place](../figures/home-over-cover.en.svg)

- Dragging up with a finger follows 1:1, and on release the projected position decides. The thresholds are `gesture.commit_fraction` and `gesture.commit_mm`, the same as for three fingers.
- A bottom edge drag follows the same way and becomes home at the home stage.
- Mod+Space, a gesture bound to home, the circle at the left of the top bar, a tap on the hint, and typing a character on the physical keyboard (which starts a search) also raise home.
- Undoing: dragging down when the app grid is at the top (it follows the finger), a tap on an empty place in home, or Mod+Space once more.
- After going to another cell, a window opening in that cell, or going to the overview, the content is shown first again next time. Calling home from another view (the cell view, the overview) gives home directly, even in an empty cell.

Widgets (including how to attach external widget apps through layer-shell) and different content per cell are not decided ([Open questions](open-questions.en.md)). For now the widgets of home are only the clock and the date.

## Background

- The background image (`background.image`, a solid color if empty) is placed according to `background.fit` (fill, fit, center). It is used behind empty cells, home and the overview.
- A changed setting applies at once. When the screen rotates, the image is fitted in advance to the size after the rotation, so the new picture is there from the first frame.
- Other apps (a file manager's "Set as background") change it through the portal's Wallpaper. subline is that backend: it copies the image to `$XDG_DATA_HOME/subline/backgrounds/` and writes it to `background.image`. It changes it at once without asking, and refuses a request to change only the lock screen ([Portal](portal.en.md)).
- The login screen is a solid color. It runs as another user and does not read the user's config.

App installation uses existing front ends such as GNOME Software or KDE Discover as they are.
