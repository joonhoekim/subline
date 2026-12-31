# IPC

[← Design](../design.en.md)

The compositor exposes its state and its actions over IPC. Tests and scripts, the settings app and agents read the state and call actions through this path. `subline msg help` shows the commands and fields. How agents use it is in [Agents](agents.en.md).

## Principles

- **The same action layer.** Gestures, shortcuts and IPC all call the same action table ([Keyboard and shortcuts](keys.en.md)). The shell actions that can be done over IPC are the same as those that can be done by hand.
- **JSON over a Unix socket.** One request per line, one reply per line. After subscribing to events, events come on that connection line by line. niri's IPC was the reference.
- **The compositor is not made to wait.** Each connection has a queue of lines; it writes as much as the socket takes and writes the rest when it can. A client that falls more than 64 lines behind, beyond what the socket has taken, is disconnected. This keeps one slow client from blocking frames.
- **Version.** `version` returns the version of the message schema, the compositor version, and the Wayland globals it provides ([Wayland protocols](protocols.en.md)).
- **Local socket only.** Connections come only through the socket of the same user session. That user's programs already belong to that user, so permissions are not divided per client.

## Numbers and positions

- Grids are numbered from 1. The arguments of requests, the state and the events match `grid:<n>` in bindings and the numbers in the overview.
- A cell is called by its position, not by a number ([Position of a cell](grid.en.md#cell-positions)). It is `x,y` in the CLI and in bindings, and `[x, y]` in JSON and TOML. Requests, the state, events, the arrangement, the cover and the overview all use the same position.
- `cells` in the state is a list laid out row by row from the top left. `cell` in the state is the position of the current cell among them.
- A [floating window](grid.en.md#floating-windows-in-a-cell) stays in its cell's `tiles`. Its `window.floating` is `true` and `tile` gives its floating rectangle.

## What keys do

Anything that can be bound to a key is called with the single `perform <binding>`: the name of an action (`terminal` is an action too), `cell:<x>,<y>`, `grid:<n>`, `send-to-grid:<n>`, `drawer`, `drawer:<zone>`, `drawer:<what to open>`, `terminal:<command>`, `files`, `browser`, `spawn:<command>`. `none`, which unbinds a key, is not accepted. It is exactly the wording used in bindings, so what is bound to a key can be tested as it is.

- There are no separate requests per action, cell or grid. When there are two ways to do the same thing, only one of them gets fixed.
- `drawer <n>` and `drawer-button` call a drawer by the number the state gives it. A drawer in the dock has no binding.

## Events

`subline msg events` keeps the connection open and emits events line by line.

| Event | When |
| --- | --- |
| `window-opened` | A window is placed for the first time. With its position (grid and cell, or the drawer of a zone) |
| `window-changed` | The title or the position of a window has changed |
| `window-closed` | A window has closed |
| `focus-changed` | The cell of the display in hand, or the window that has the keyboard, has changed |
| `launch-ended` | A waiting tile ended without a window: timeout, command failure, closed, a window that was already open came to the front |
| `swipe-ended`, `edge-ended`, `feedback` | Gestures and feedback. Used by tests and tools |

- Dialogs, picture-in-picture windows and windows of drawers without a zone are reported without a position.
- When no connection is subscribed, window titles and positions are not compared.

## Help that programs read

`subline msg help --json` is for programs (a voice assistant, an agent) to read: for each request its command and description, the format for calling actions, and for each action its name, its text in the current language, its group, whether it can be used for gestures, and its description. `subline msg schema` gives, for each item of the [arrangement](arrangement.en.md), its unit, name, type, description, whether only `layout` reports it, and an example.

- Requests are generated from the usage table, actions from the action table, and the items of the arrangement from one item table. A test checks that the item table matches the document's serde format.
- It does not ask the compositor, so it answers even without a session.

## Restart in place

`restart` (an action with the same name as the request) makes the compositor, after it has replied, exec its own binary again in the same process. If the binary has changed, it is the new file.

- The login session stays. So a new build can be switched to without logging in again.
- Clients are disconnected, and arrangement restore starts the apps again ([Session](session.en.md)).
- If it is done while locked, the new image comes up locked.
- `subline msg restart` waits until the new image answers on the same socket.
