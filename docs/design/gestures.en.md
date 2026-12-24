# Gestures

[← Design](../design.en.md)

The shell gestures are the edge gestures and the three- and four-finger gestures inside the screen. All of them follow the finger 1:1, and on release they decide the target taking the velocity into account. The unit of edge gestures is the twelve edge zones, the four edges divided in three each. Who owns a touch is in [Input ownership](input.en.md).

## Edge zones

An edge gesture decides what to do by the edge zone it started in. A touch in a zone without an action belongs to the app.

![Along the four sides of the screen the strips are divided in three each, making twelve zones. The overview, notifications and control center at the top, the three dock/home zones at the bottom, and the keyboard zone at the right bottom are in the accent color, and the three on the left and the right top and middle belong to the app. The top and bottom strips run to the corners](../figures/edge-zones.en.svg)

A name is the edge followed by the place. The zones of a horizontal edge (top, bottom) are left, middle and right, and the zones of a vertical edge (left, right) are top, middle and bottom. In the config they are written like `top.left` and `right.bottom`, and in prose they are the "top left zone" and the "right bottom zone". The two zones at a corner are told apart by the order of the name: `top.right` is dragged downward, and `right.top` is dragged to the left.

| Edge | Zone | Default action |
| --- | --- | --- |
| Top | Left | Overview / whole ([Top bar](top-bar.en.md)) |
| | Middle | Notification center |
| | Right | Top bar peek / control center |
| Bottom | Left, middle, right | Dock / home ([Bottom edge](bottom-edge.en.md)) |
| Left | Top, middle, bottom | None (the app's) |
| Right | Top, middle | None (the app's) |
| | Bottom | Summon and dismiss the on-screen keyboard ([On-screen keyboard](osk.en.md)) |

The right bottom is the keyboard because it is where the right thumb reaches when the device is held in both hands ([principle](../design.en.md) 8), and in order to leave the bottom corners to the bottom edge gestures (home, dock).

### Rules

- **Directions are relative to the visible screen.** When the display is rotated, the side that is then on the right is the right edge.
- **Boundaries**: each edge has two boundaries as fractions of the edge's length (such as `edges.top.left_end`·`edges.top.right_start`), and the default is thirds. Putting the lower boundary before the upper one leaves no middle zone.
- **The zone is decided by where the hand lands** and does not change during the drag.
- **The width of the strip** is `gesture.edge_mm`. The top strip covers the top bar too ([Input ownership](input.en.md)).
- Where strips overlap at a **corner**, the horizontal edge (top, bottom) comes first.
- **Ownership**: a touch at the top belongs to the shell as soon as it lands. At the other edges, a finger in a zone that has an action is at first the app's, and becomes the shell's when it passes the move threshold inward.
- **A tap at the top does not use zones.** A tap is received by the element of the top bar (what is visible is the target), and the zone boundaries are used only for drags. So the boundaries in thirds can be out of line with the boundaries of the top bar's groups.
- **Hints**: the vertical hint of the right bottom zone is drawn over the extent of that zone. The bottom handle is one, in the middle.
- With `shell.edges` off, all twelve zones are off.
- On the lock screen only the bottom edge (unlocking) is listened to, whatever it is bound to.

### Actions and ladders

What a zone does is an action, and the steps during a drag and the decision on release come from the action, not the edge. So the same action gives the same result at the same distance in whichever zone it is put. The distance is measured inward from the end of the screen at any edge.

Every drag that has steps is written as one **ladder**. A ladder is **rungs** placed in order of distance and the **decision** on release. Rung 0 is the cancel where nothing happens, and each rung has three values.

![A finger dragging upward from the bottom edge. Two dotted lines divide the distance measured from the end of the screen into the cancel, dock and home rungs, and the finger is in the dock rung, so the dock has come up following it](../figures/edge-ladder.en.svg)

| Value of a rung | Meaning |
| --- | --- |
| Boundary | Released at or beyond this distance, it is this rung |
| Full at | The distance at which the picture that follows the finger (zoom, dock) fully reaches the look of this rung. It can be farther than the boundary |
| Tick | Whether a haptic tick is given on crossing the boundary (on going back too) |

There are two decisions.

- **Distance**: the rung at the place of release. In a ladder with fling on, a fast release inward (`gesture.flick_mm_s`) gives the deepest rung, and a fast release outward gives cancel. A dock dragged a short way is also released fairly fast, so projection cannot tell it from a short fling.
- **Projection**: the rung at the place the finger would have carried it to (current distance + speed × `gesture.projection_decel_s`).

| Action | Rungs: boundary → full at | Decision |
| --- | --- | --- |
| Dock and home | Dock: 2 mm → `gesture.dock_mm` (no tick), home: `dock_mm` → +25 mm | Distance, fling |
| Dock and home (`gesture.bottom_overview`) | Dock, overview: `dock_mm` → `home_mm` − 10 mm, home: `gesture.home_mm` → +10 mm | Distance, fling |
| Zoom | Overview: 10 → 30 mm, whole (only when it exists): 50 → 70 mm | Distance, fling |
| Notifications, control center | Top bar peek: 2 mm (no tick), panel: 40 mm | The panel decides |
| Keyboard | Keyboard: `gesture.keyboard_mm` | Projection when summoning, distance when dismissing one that is up |
| Drawer | Drawer: the same distance as a one-shot action | Projection |

- The picture follows the **depth** of the ladder (a value 0..N, the distance measured along the rungs' full-at points). The dock comes up over depth 0→1, and the zoom is the overview's zoom at 1 and the whole's zoom at 2. The boundaries and the picture come from the same table, so the two do not drift apart.
- Rungs that are included only when they exist (whole, a keyboard that is up) are put into the ladder when the drag starts.
- A panel is as tall as its content, so whether it opens on release is decided by the panel from its own height ([Top bar](top-bar.en.md)). The rungs of the ladder are used only for the ticks and for reporting the result.
- Taps exist only at the top edge: a touch at the top belongs to the shell as soon as it lands, so lifting with almost no movement is a tap.

### Binding actions to zones

What each zone does is written in `[edges]` of the config under the zone's name (`right.top = "toggle-fullscreen"`). The values are the same words as shortcuts: the name of an action, `spawn:<command>`, `cell:<n>`, `grid:<n>`, `send-to-grid:<n>`, `terminal:<command>`, `files`, `browser`, `drawer` or `drawer:<what to open>`, `none`.

- **An action that has a drag is done by dragging.** `overview` follows the ladder of zoom, `notifications` and `control-center` that of the panel, `home` that of dock and home, `toggle-keyboard` that of the keyboard, and with `drawer` the [drawer](drawer.en.md) of that zone comes out of that edge following the finger.
- **Anything else is done once.** If the projected position on release is past 15 mm it is done once, and a haptic tick is given on passing that boundary. Opening an app is this too.
- A touch in a zone that is `none` belongs to the app. A name that does not exist leaves a warning and is taken as `none`.
- The panels and the keyboard come out of their own side (top, bottom) whichever edge they are bound to. Whether to make them come out of the bound edge is not decided ([Open questions](open-questions.en.md)). The decision already works at any edge.
- Binding window switching (`cycle-windows`) only goes to the next window per swipe. Whether to have a separate screen for choosing from the edge is not decided ([Open questions](open-questions.en.md)).
- Whether to change the default assignment is not decided either ([Open questions](open-questions.en.md)).

### Choosing by keyboard

Edge mode (`edge-mode`, Mod+A by default) calls the action of an edge zone without touch. It shows the twelve zones where they are, each with its key and the name of its action, and arrows in eight directions in the middle of the screen. A key is always the direction as seen from the middle of the screen, and IJKL and the arrow keys are the same.

1. The first key chooses the edge: up, left, down, right.
2. The next key chooses a zone of that edge. The same direction as the edge is the middle zone, and a direction to the side is the zone on that side. A diagonal can also be pressed as two keys together.

| Zone | Keys |
| --- | --- |
| Top left | I, then J (or J and I together) |
| Top middle | I, then I |
| Left bottom | J, then K (or J and K together) |
| Left middle | J, then J |

- A direction to the side is decided as it is pressed. The same direction is decided on release: whichever key of a diagonal lands first, it does not go to the middle zone by mistake.
- The opposite direction switches to that edge. Backspace takes back the chosen edge, and Esc closes.
- Mod can stay held or be released. It never closes because time has passed.
- The chosen zone does the action bound in `[edges]` once. For a drawer, that zone's drawer comes out.
- A zone without an action is dim. Choosing it only gives the refusal tick, and the mode stays.
- Pressing a zone with a finger or the mouse chooses it too. Pressing anywhere else closes the mode.
- Pressing another shortcut closes the mode and runs that shortcut. Other keys do not go to the app.
- It appears on the display that has the keyboard, and not while locked.

## Three and four fingers

Inside the screen, it is decided by the number of fingers that landed together within the decision window ([Input ownership](input.en.md)). What they do is bindings, and below are the defaults.

| Gesture | Default action |
| --- | --- |
| Three fingers left and right | To the right or left cell (the direction of dragging the content: swiping left goes to the right cell) |
| Three fingers up and down | To the cell below or above |
| Four fingers up | Overview, and once more upward in the overview is whole |
| Four fingers down | Comes back one step at a time (whole → overview → cell view). In the cell view it is the same as three fingers |
| Four-finger pinch in | Overview, and pinching in once more is whole |
| Four-finger pinch out | In the cell view, grows the tile to fill the cell (`maximize-tile`); in the overview, goes one step closer |
| Four fingers left and right | The same as three fingers |
| Three-finger pinch in and out | None. It is easily confused with the app's two-finger pinch, and there is no fitting shell action to give it |

### Bindings

- One action is chosen per finger count (3, 4) and gesture (left, right, up, down, pinch in, pinch out): like `three.left = "focus-right"` in `[gestures]`. Actions have the same names as for shortcuts, and only actions marked as usable for gestures can be chosen.
- **Continuous actions** (the neighboring cell, the cell above or below, the overview) follow the finger 1:1 whichever gesture they are bound to, and on release commit or go back by distance and velocity.
- **Cell movement** goes one cell at a time regardless of the number of tiles in the cell, the neighboring cell comes in following the finger, and at the end of the grid it rubber-bands ([Grid](grid.en.md)).
- **One-shot actions** are done once if the projected position on release is past 15 mm, and a haptic tick is given on passing that boundary.
- **A gesture bound to the overview** goes one step farther away: from the cell view to the overview, and from the overview to whole. The opposite gesture (left↔right, up↔down, pinch in↔pinch out) goes one step closer inside the overview, and this comes before that gesture's own binding. In both steps the zoom follows the finger. With `overview.fit` on, the overview is the whole grid, so there is only one step ([Overview](overview.en.md)).
- **How the zoom follows the finger**: in a swipe, the bottom end of the window follows the finger to zoom out and in, and in a pinch the zoom follows the ratio of the spread (multiplied onto the zoom it started from), so the content stays under the fingers.
- **When it cannot be done there** (`overview` in whole, or in an overview that has no whole), the four-finger gesture follows the three-finger binding of the same direction. In home and on an empty cell, `overview` opens the overview.
- With multiple displays, a touch gesture that moves between cells acts only on the grid shown by the touched display ([Multiple displays](multi-display.en.md)).

## Decision

- **Progress** p (0~1) = distance moved / target distance.
- **Velocity** is a least-squares estimate over the samples of about the last 100 ms. The difference of the last two points jumps easily and is not used.
- **Commit**: on release, if the projected position (current position + velocity × `gesture.projection_decel_s`) is past the shorter of `gesture.commit_fraction` (half) of the dragged length and `gesture.commit_mm` (20 mm) on the screen, it commits; otherwise it returns to its place.
  - The mm cap is to keep the distance the hand travels the same even when the screen is large. With the fraction alone, the same flip takes a much longer distance on a large screen (a 13-inch 2-in-1, an interactive whiteboard). On a small screen, half remains the cap.
  - The mm cap is used by the things that drag the whole screen: three- and four-finger cell movement and overview zoom, raising home on an empty cell, unlocking. Things whose dragged length is similar on every device, such as the panels and the keyboard, the touchpad (the finger's distance is not a distance on the screen), and pinch zoom (it follows the ratio between the fingers) use the fraction only.
- **Rubber banding**: resistance is given at the end of the grid.
- **Spring**: the movement after release is a spring that inherits the hand's velocity, and the damping ratio is `gesture.spring_damping` (default 1, critical damping). Below 1 it goes a little past its place and comes back. What moves without a hand (a panel opened by a key, the camera's zoom, a movement whose target changed) is always critically damped, and with reduce motion on, so is a release. The common rules of springs are in [Common interaction](interaction.en.md).

### When there is no further cell

Keys (Mod+arrow), three fingers on the screen and on the touchpad, and one finger in the overview get the same feedback. Whichever way it is blocked, it has to be possible to tell that it was blocked.

- A haptic tick.
- A glow at the edge of the blocked side (`moves.edge_glow`): at the edge of the work area where windows are placed, a strip in the accent color fades inward and soon disappears. So the top side is right below the top bar, and when the keyboard is up the bottom side is above it.
- For keys, a bump: the current cell is pushed a little toward the blocked side and returns on a spring. With reduce motion on, it is not done.
- A finger is already pushing with the rubber band, so instead of a bump, the tick and the glow are given once when the rubber band passes the move threshold. When a key is held and it repeats, they are given again each time.

### How the zoom settles

While the camera's zoom (between the overview·home·whole and the cell view) is moving, windows are resampled and a little blurry. The tail of a spring is long while almost at rest, so a blurry window is seen standing still for a moment before it becomes sharp. So the tail is shortened.

- The error is measured in pixels at the edge of the screen (zoom error × half the long side of the display).
- When the error comes within `gesture.zoom_quicken_px`, the spring becomes `gesture.zoom_quicken` times stiffer while carrying on its current velocity, and when it comes within `gesture.zoom_settle_px` it snaps into place and stops.
- This is not used for the pull-back of movement between cells (`moves.zoom`, [Grid](grid.en.md)). The pull-back moves the far side of the window sideways, and if that movement speeds up at the end when the cell has almost arrived, it is noticeable. The cell is still sliding at that time, so the blur does not look stopped either; so it does not hurry and stops within a third of that.

A window drawn at other than its own size (the overview, while the zoom is moving) is drawn with Catmull-Rom interpolation instead of linear interpolation. Linear interpolation mixes neighboring pixels and smears text at even a slight departure from 1:1. A 1 px stroke off by half a pixel cannot be saved by any interpolation, so the blur does not go away entirely. With `display.sharp_scaling` off, it is drawn linearly. It is used only when drawing with the GPU, and the cost is the GPU time of drawing that window.

## Peek

The main use of the three-finger gesture is checking, not moving. The grid is not visible, so peek is the means of seeing "what is next door".

![Three fingers drag to the left so that the neighboring cell on the right has partly come in, and in the move map at the bottom middle of the screen the outline of the current cell is moving sideways. The rightward arrow below means that it returns to its place on release](../figures/peek.en.svg)

- Released below the threshold, it comes back to its place on a spring. This is normal behavior.
- It can be stopped or reversed midway. Crossing over to the opposite of the first direction shows the neighbor on the opposite side.
- The neighboring cell is drawn live from the start of the gesture.
- During the drag the grid's move map (`moves.map`, [Grid](grid.en.md)) appears and shows which cell this is. It gives only a sense of direction without adding chrome in normal use.

## Haptics

### When it vibrates

- **Tick**: the moment a gesture crosses a step boundary (dock→home at the bottom, overview·whole at the top left, the peek commit threshold, the start of rubber banding, the boundary of a one-shot action), when a screenshot is taken, when brightness or volume reaches an end (0, maximum) by key or slider, and when a tile seam drag reaches or passes ⅓·½·⅔ (not when it leaves).
- **Key**: when a finger touches a key of the on-screen keyboard. Weaker and shorter than a tick.
- **Double**: when something irreversible has finished. Closing a cell in the overview, and when the lock is released by password. An unlock by logind or a lock client is not something the user did, so it does not vibrate.
- **Buzz**: refusal and failure. A wrong password, and a shell gesture started while locked (edges other than the bottom edge, three and four fingers).
- It does not vibrate for things the user did not do, such as a notification arriving or a window opening.

The patterns are tick (18 ms), key (10 ms), double (a tick once more 40 ms later), and buzz (60 ms, 0.4 of the tick strength). For double, the motor driver may not repeat an effect, so the compositor plays it again with a timer.

### Switches and strength

- `haptics.enabled` is the switch for all vibration. Turning it off stops key vibration too. `haptics.keys` turns off only the keys, under it.
- There are two strengths: `haptics.strength` (tick·double·buzz) and `haptics.key_strength` (key). When they change, the effects uploaded to the motor are uploaded again.
- The vibration tile of the control center is the switch, and a long press chooses the strength ([control center](control-center.en.md)). Without a motor it is an unavailable tile.
- There is no setting that turns off only gesture ticks. Whether to have one is not decided ([Open questions](open-questions.en.md)).

### Device

The vibration motor is handled as a Linux force-feedback device. Inside the compositor there is one interface that plays a pattern by name, and the driver differences of each device are hidden below it. On a device without a motor it does nothing. For now it is used only inside the shell, and opening it to apps and agents is on the [Roadmap](roadmap.en.md).

## Touchpad

Three and four fingers on the touchpad are the same as three and four fingers on the screen ([principle](../design.en.md) 5). Swipes and pinches call the same bindings (`[gestures]`), follow the finger 1:1 in the same way, and use the same projection and commit rules on release.

- **Distance**: to go one screen, the fingers have to travel `touchpad.gesture_distance` (libinput units, pixels of the pointer). The axis is decided, after the fingers have gone a little, as the one they went farther along. A pinch multiplies libinput's scale onto the zoom as it is.
- **Cancel**: what libinput ended as cancelled because fingers were added or removed goes back to where it started.
- **The app's**: a two-finger pinch and a hold (regardless of the number of fingers) go to the app under the pointer through `zwp_pointer_gestures_v1`. A two-finger swipe is sent by libinput as scroll. A three-finger pinch belongs to the shell even though it has no default binding (as on the screen).
- Over the lock and login screens, or while a finger is down on the screen, touchpad gestures also belong to the app (the lock surface).
- What a gesture moves is the display the pointer is on.
