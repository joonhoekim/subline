# Tour

[← Design](../design.en.md)

The tour is a way to learn subline's features by doing them on the shell itself. A guide written as text and pictures goes stale easily, so the steps are data, the shell recognizes when a step is done, and a test walks through every step.

## Principles

1. **Do it for real.** Each step names one thing to do, and when the user does it on the current screen, the shell recognizes it and moves on. So the user's own things (open windows, window widths, input language, clipboard) may change. The state from before the start is not saved and restored.
2. **It does not go stale.** Keys and gestures are not written in the text. They are referred to by action name and read from that user's config (`[keys.bind]`, `[gestures]`) when shown. Whether a step is done is decided from the shell's state. If a feature changes and a step can no longer be passed, a test breaks.
3. **No practice props.** There is no practice grid, no fake window, no separately drawn practice screen. The only thing laid over the screen is one guide card. For a step that needs a window, the user opens any app.
4. **Only what is subline's.** Things that are understood at a glance, such as login and the lock screen, are not covered. The chapters are ordered from what is used every day, and each chapter can be opened on its own.
5. **Space first.** The grid, its cells and the tiles inside them are a space, and the direction keys carry that over into directions. The tour starts with that reason and the overview, opens a terminal to show a cell being divided, and then moves by direction.
6. **Tools are only introduced.** For things like screen capture and the color picker, the tour shows only that they exist, their shortcut, and how to open them from the GUI. Knowing that is enough to use them without further learning. Such chapters consist of read steps only.

## Chapters

The source of the steps is `crates/tutorial/steps.toml`. The chapters come in this order: space, windows and directions, grids and displays, screen, top edge, keyboard, tools, settings and customization.

## Step data

It is in the single file `steps.toml` and is compiled in. A step's text is kept in the same place in ko and en: the text and the check have to be in one place to be changed together.

```toml
[[chapter]]
id = "tiles"
ko = "창과 방향"
en = "Windows and directions"

[[chapter.step]]
id = "size"
action = "cycle-split"
with = ["grow-tile", "shrink-tile"]
touch_ko = "지금 타일과 옆 타일 사이의 경계를 끌기"
touch_en = "Drag the seam between this tile and the one beside it"
done = ["changed:width"]
ko = "나눔 비율을 바꿔 보세요."
en = "Change the split share."

[skip]
lock = "seen at a glance"
```

| Field | Meaning |
| --- | --- |
| `action` | The name of the action being taught, or `grid:<n>` or `send-to-grid:<n>`. The card's "how" is the keys and gestures bound to this action |
| `with` | Actions taught together with it. The card shows a name and a key for each action |
| `touch_ko`, `touch_en` | A way to do it with a finger that is not bound to an action (pressing a window, dragging a tile seam, dragging and ✕ in the overview). There is nothing to read from the config, so it is written as text. Either both are present or neither |
| `done` | Checks that end the step when all of them hold |
| `read = true` | A step with no check, where the user presses "Next". Exactly one of this and `done` is present |
| `figure` | A figure the shell draws beside the text (below) |
| `[skip]` | Actions that are not taught, and why |

Before writing `touch_*`, confirm that the method exists in the code. Bound gestures and edges are not written, because the card reads them from the config.

### Checks

| Check | Meaning |
| --- | --- |
| `view:home`, `view:overview`, `view:cell` | It is that view. `view:!overview` means the overview was left |
| `whole` | Whole |
| `panel:control-center`, `panel:notifications`, `detail` | That panel opened, a tile's detail opened |
| `osk`, `!osk` | The on-screen keyboard came up, went away |
| `default` | It is the default cell |
| `capture`, `picker` | Capture mode, color picker |
| `more:windows`, `fewer:windows` | There are more windows, fewer windows |
| `changed:<what>` | Different from when the step started: `focused`, `cell`, `grid`, `width` (the tile's share), `maximized`, `mode` (the cell's tile mode), `hangul`, `place`, `arrangement` (any window's cell or order), `sent` (any window to another grid) |

- A check is not a fixed value ("2 windows") but a difference from when the step started. It passes even when there are already many windows or the user is in another cell.
- A change of cell or grid is looked at only on the same display. Moving the hand to another display is not going to the cell below.
- A step counts as done only after it has been shown for 0.9 seconds. Even a step that already holds on arrival leaves time to read it.
- If a check that describes a state already holds when the step arrives, the step is passed but is not recorded as done.
- A step returned to with [Back] is not passed if it already holds. The state has to stop holding once and hold again for it to pass. This keeps the tour from bouncing back when the user returns to "bring it up" with the on-screen keyboard still up.
- The text of the on-screen keyboard steps says they may be skipped if the screen is not a touch screen. The step for putting it away passes by itself if the keyboard is not up.

## Card

- One card appears at the bottom center of the work area of the display where the tour was started. Its width fits the screen and its height grows with the text and the figure. The background is opaque regardless of the look: a translucent one is hard to read.
- Top row: the chapter name, the step dots of that chapter (done, current, remaining), and ✕ (close) at the right end.
- Middle: what to do and the "how" (all bound keys, edges and gestures). If the display the card is on is a touch display, the finger method written in the step comes first. If nothing is bound, the card says it can be bound in the settings app. A step with `with` shows only the name and the first key for each action.
- An edge here is an edge zone (`[edges]`) bound to that action. If all three zones of an edge are the same it is named as the edge, like "bottom edge", and otherwise each zone is named as on the settings app's edges page. A zone bound to `home` lies beyond the dock (`shell.dock`) or the overview stage when there is one, so it is "all the way", and with `gesture.bottom_overview` on, that zone also appears as "halfway" among the ways to open the overview ([Gestures](gestures.en.md#binding-actions-to-zones)).
- Bottom row: [Contents] on the left, [Back] and [Next] on the right. On a read step [Next] is the only way forward, so it is in the accent color, and on a step with something to do that position holds [Skip]. After the last step that position holds [Done]: a different button never comes to the position the user has been pressing.
- When a step is done, a check mark appears briefly at the left of the button row (with the shell's press sound) and the tour goes to the next step. The card itself does not blink.
- When a chapter is finished, the tour goes to the next chapter without asking. After the last chapter it says the tour can be taken again at any time from the settings app.
- [Back] and [Next] move along the steps of all chapters joined in one line. A step that was returned to is checked again.
- [Contents] closes the tour and opens the tour page of the settings app.

### Presses and keys

- A button is pressed when the finger lifts over the button. If the finger moves out while down, lifting does nothing, and if it comes back and lifts, the button is pressed. This is the same rule as the buttons of the color picker and capture.
- A press on the card does not reach the app underneath. The card is drawn below panels, and what a panel covers belongs to the panel.
- Alt+Enter presses the card's right button ([Next], [Skip] or [Done]). It is written as a small keycap after the button's text, to separate it from the button's label and hierarchy.
- Alt+Enter is taken only when the card is on the display in hand and the key belongs to a window. Keys of a shell text field (home search), a layer-shell app, the greeter and the lock, and a window that asked to inhibit shell shortcuts go through as they are. If that combination is bound as a shell shortcut, the shortcut wins. It is not used when the Mod key is Alt.
- [Back] has no shortcut. Alt+Backspace deletes a word in a text field.

### When it hides

- The card hides while capture mode or the color picker is up. The bar below them looks similar to the card and is confusing. It comes back when they close.
- It is not shown during the lock screen and the greeter.

## Figures

A figure is not a file: the shell draws it from that user's config and state. So it does not go stale, and its text is in the shell's font.

| `figure` | What is drawn |
| --- | --- |
| `keys` | The `Mod+<key>` bound to the up, left, down and right actions laid out as an inverted T, with a wide Mod key in front. A step that takes the window along adds Shift. The key that the step presses is in the accent color, together with Mod. If even one direction has no such key, it is not drawn |
| `space` | The grid in hand with its rows and columns, the current cell bright, and inside it the tiles of the current cell as actually arranged. A one-line description below |
| `overview` | `space` with an outline around what the overview shows (the whole grid with `overview.fit`) |
| `whole` | `space` with an outline around the whole grid |
| `grids` | One row per display (the same shape as the overview's row of grid buttons), and in each row a number and a small grid for each grid |
| `displays` | `grids`, with an empty "Another display" row added when there is one display, to show where things can be moved |

- On a screen where the text would become too narrow, the figure is left out.
- Sending a window to a display and handing a grid over cannot be done by a user with one display, so they are read steps. The wording is that of [Multiple displays](multi-display.en.md): a window is sent to a grid or to a display, and a grid is handed to a display.

## How to start it

| Way | What it does |
| --- | --- |
| The "Tour" page of the settings app | It is at the top of the sidebar, so a user opening the app for the first time starts here. Go on, the chapter list with a start for each chapter, the step list of an expanded chapter with "from here" for each step, turning the first-login notification on and off |
| Action `tutorial` | Goes on from where the user left off. Closes it if it is up. It also appears in home's command palette |
| First login | If there is no progress file, a notification with a "Start" button is sent once (`tutorial.offer`). When the tour is started from anywhere, that notification is removed |
| IPC `subline msg tutorial` | Tests and tools |

## Progress

- Progress is kept per step in `$XDG_STATE_HOME/subline/tutorial.json`: the steps done (`chapter.step`) and whether the notification was sent.
- A step is done when the user does it, or presses [Next] on a read step. A step that was skipped, or passed because it already held on arrival, is not.
- Go on goes to the first step that is not done.
- The file is written in full beside the old one and then moved into place. If the device turns off while writing, the previous one remains.
- The file is created as soon as the notification is sent, so the notification is sent only once.

## Tests

Tests uphold principle 2. All of them are part of `cargo test`.

1. **Flow test** (headless): it goes through every step of every chapter, and at the end checks that the progress file has every step as done. For a step with an action, it presses the bound key as a real key and checks that the card shows that key. For a step with a finger method written, it checks that the card shows it first. A step without an action is done by the test the way a user would. For a step that needs several presses, it waits for the shell to settle after each press and looks at the state, and does not wait for time.
2. **Coverage test**: every action must either be referred to by some step or be in `[skip]` with a reason.
3. **Data test**: every check, figure and action name exists, every step has ko and en text, and each step is exactly one of read and checked.

When an action or gesture is added or changed, the steps in `steps.toml` are changed too. The coverage test and the flow test confirm it.

There is no test yet that replays a gesture to see that the gesture the card names is that action. For now the test goes through with keys ([Roadmap](roadmap.en.md)).
