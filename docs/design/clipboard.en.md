# Clipboard history

[← Design](../design.en.md)

The shell remembers text copied in apps and lets the user choose it again. There is no need to run an outside manager (cliphist) and a picker, and the shell itself upholds the rule of not keeping things like passwords. An outside manager can still be used through data-control ([Wayland protocols](protocols.en.md)).

Interfaces that are complicated or hard to predict are not offered. So these are not done:

- Putting the chosen text straight into the active window. Pasting is done with the app's paste (Ctrl+V).
- A clipboard key on the on-screen keyboard.
- Keeping it on disk.
- A history of the primary selection (middle-button paste).

## History

**When and what**

- Every time an app sets the clipboard (the selection of `wl_data_device` and of data-control).
- Only text is kept. One text type that the source offers is read. Things without text (only a picture, only a file list) are not kept.
- The text is read on its own thread and the compositor does not wait. If it exceeds `clipboard.max_kb` or does not arrive in full within 2 seconds, it is discarded. If the selection changes again while reading, the earlier one is discarded.
- For each entry the text, the time and the app's app id (used for the icon) are kept.

**What is not kept**

- What the source offers with `x-kde-passwordManagerHint` as `secret` (KeePassXC, KDE's password fields). That value is read first and the body is not read.
- What the shell itself chose from the history. The chosen entry is only moved to the top.
- What is set while the lock screen or the login screen is up.
- What is set by an app that matches an app id in `clipboard.ignore`. Setting the selection through `wl_data_device` requires the keyboard, so the app is told by the app id of the window that has the keyboard at that time. What is set through data-control (tools without a window) has no app id.
- Text that is only whitespace.

**Ordering**

- The newest is at the top. If the same text is already there, it is moved to the top.
- Beyond `clipboard.history`, the oldest are discarded first. With 0 the feature is off.
- It is kept only in memory. It is gone when the session ends.
- [Restart in place](../testing.en.md#restart-in-place) passes the history to the new image in memory. If the top entry was in the clipboard, the shell sets the clipboard again with that text: every app that held the clipboard ends with the restart. What an app was holding is restored only when `clipboard.keep` is on.

## Keeping it after the app closes

The Wayland clipboard is held by the app that copied, so closing that app loses what was to be pasted. With the history on, the shell already has that text, so when the source app leaves and the clipboard becomes empty, the shell sets the clipboard again with the last text (`clipboard.keep`).

- Every time a client disconnects, after all of that client's messages have been heard, the shell looks at whether the clipboard is empty.
- Types other than text (formatted text, pictures) are lost.
- An app emptying the clipboard on its own is respected: it is not filled again.

## Panel

**How to open it**

- `Mod+V` (the `clipboard` action) opens it, and pressing once more closes it.
- Pressing the clipboard icon in the right group of the top bar with the mouse opens and closes it (`top_bar.clipboard`). The icon is always there even when the history is empty, so the top bar does not move as indicators come and go.
- A finger does not hit a single icon in the top bar, so a touch at that place is the control center. The way to open it with a finger is the clipboard button in the control center's header: pressing it closes the control center and brings out this panel.
- With `clipboard.history = 0` both the icon and the button are hidden.

**Place**

- It comes down from below the top bar at the upper right of the screen, in the same place as the control center. It opens on the display that has the keyboard.
- It is a panel separate from the control center: if another panel is out, it comes out after that one has closed ([Top bar](top-bar.en.md)). There is no pull-down gesture.

**Rows**

- One entry per row: the app icon (a paste icon for a tool without a window), the first two lines of the text, and on the right the time passed ("now", "3 min", "yesterday").
- Up to eight rows are shown, and beyond that the panel scrolls inside ([Common interaction](interaction.en.md)). When the selected row is moved with the arrow keys, the panel follows so that the row is visible.
- "Clear all" at the end of the header clears the whole history. There is no way to delete a single entry.

**Choosing**

- On opening, the top row is selected. ↑ and ↓ move, and Enter chooses. Esc closes.
- A press chooses. A press outside the panel closes it.
- On choosing, the shell sets the clipboard with that text and the panel closes.

**Filtering**

- Typed characters go into the filter field in the header, and only the entries that contain every word of the filter remain (case is ignored). It is a shell text field, so it filters right away, including the character being composed in Hangul.
- When the filter changes, the top of what remains is selected. If nothing remains, only "Nothing matches" is shown.
- Closing the panel clears the filter.

**Keys and the on-screen keyboard**

- While the panel is open, keys go to the filter field and do not reach apps. The app's keyboard focus stays as it is, so after closing, typing goes to that window as before.
- The panel does not bring up the on-screen keyboard by itself. It is not needed just for choosing. Pressing the header brings it up.
- An on-screen keyboard that was already up for typing into an app stays, and fingers on it belong to the keyboard.
