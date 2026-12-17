# Common interaction

[← Design](../design.en.md)

Several shell screens move and take input in the same way. The rules for scrolling, dragging and releasing, pages, long press, the wheel, Esc, the mouse and press sizes are written here once. The document of each screen writes only what differs from this.

## Following the finger

- What the shell moves (panels, lists, pages, tiles, the keyboard, the fields of the lock screen) follows the finger 1:1 while dragged. What is under the finger goes with the finger ([principle 2](../design.en.md#principles)).
- On release, it goes from that position to the target with a spring. The spring inherits the finger's velocity at release. A predefined animation is not replayed from the start.
- Touching something that is moving stops it at that position. Lifting without moving lets it finish going the way it was going. It can be caught again in the middle of an animation.
- The stiffness of the spring is `gesture.spring_omega`. [Reduce motion](color.en.md) ends the spring three times faster, but following the finger stays the same.

## Deciding on release

Things that open and close, and things that have stages, are decided by the position and velocity at release.

![Three drags are released in front of the same threshold. The short fling is released before the threshold, but its projected arrow crosses the threshold and it opens; the slow, long drag crosses the threshold and opens; the slow, short drag does not reach the threshold and goes back to its place](../figures/release-projection.en.svg)

- The position with the distance it would travel further at the release velocity added (projection, `gesture.projection_decel_s`) is checked against the threshold. So a short fling opens it, and a slow, long drag followed by a release opens it too.
- The threshold is measured from the side it was heading from. Closing something open takes as much travel as opening something closed.
- The threshold differs by screen.

  | What | Threshold |
  | --- | --- |
  | Panels pulled down from the top (notification center, control center) | one third |
  | Dragging right to go back from a detail or a submenu | one third |
  | Pushing cards and rows sideways to dismiss | one third of the width |
  | A banner up or down | one quarter |
  | Lowering the on-screen keyboard, unlocking, raising home | `gesture.commit_fraction`, or `gesture.commit_mm` when the drag length is long |

- Gestures whose stages are divided by distance (bottom edge, left of the top bar) are decided by the distance at release, and a fast fling (`gesture.flick_mm_s`) gives the deepest stage, while a fast fling back cancels. A haptic tick is given each time a stage boundary is passed ([Gestures](gestures.en.md)).

## Scrolling

Overflowing lists (the notification list, the control center, tray menus, files, clipboard history, the home grid, an overflowing dock, a large grid in the overview) all scroll with the same physics.

- While dragged, it follows the finger 1:1.
- Past the end it resists like a rubber band. The further past, the less it follows, and no matter how far it is dragged it does not go past one tenth of the scroll length (one twentieth for the dock).
- On release it inherits the velocity, glides, and stops at the projected position. That position is within the ends. If released while past the end, it returns to the end with a spring.
- Touching a gliding list stops it at that position, and that touch is not treated as a tap. This keeps the finger that touched to stop it from pressing what is under it.
- Content is clipped at the inner edge of the panel. The header does not scroll.

### Panel dragging and list scrolling

In a panel with an overflowing list (notification center, control center), vertical drags are divided between the panel and the list.

- The panel moves if the drag started on the header, if the list does not overflow, or if the list is scrolled to the end and pushed in the direction that puts the panel away.
- Any other vertical drag scrolls the list.
- Once decided by the first direction of movement, it does not change until the finger lifts. This keeps a finger that was scrolling to the end from going on to close the panel.
- Horizontal drags belong to dismissing cards or to pages.

## Pages

Things paged sideways (the tabs of the notification center, the months of the calendar, the tile pages of the control center) follow the same rules.

- While dragged, the page follows the finger 1:1 and the neighboring page comes in from the side. If the panel heights differ, the height moves between the two.
- On release, it goes with a spring to the page nearest the projected position. At most one page at a time.
- Beyond the first and the last page it stretches only a little. Things without an end (months) do not stretch.
- The page turns only when the movement is more horizontal than vertical.
- A finger that went sideways past the move threshold is not a tap even when there is only one page. This keeps a tile that was rubbed from being pressed.

## Going one level in and coming back

Screens that go one level in within a panel (the detail of the control center, the menu of the tray) have the same shape.

- On going in, the current content is pushed out to the left and the new content comes in from the right. The panel's height moves between the two contents. It does not change abruptly.
- The header is "‹ name". There are three ways to go back: pressing ‹, dragging right (it follows the finger and is decided by one third or a fling), and Esc.
- When the panel goes away, it forgets the level it was in. The next time it opens, it is the first screen.

## Press and long press

- A tap is a touch lifted within the move threshold (`gesture.move_threshold_mm`). Past the threshold it is a drag.
- A long press is 0.5 seconds. Only the on-screen keyboard uses 0.42 seconds: holding a key is the way to enter other characters, so it is used more often.
- If the finger passes the move threshold during a long press, the long press is dropped and it becomes a drag (panel, scroll, page).
- Lifting a finger that became a long press is not treated as a tap either.
- For things opened by long press (the detail of a control center tile, the menu of the tray), the inside of the thing fills from the left while pressed, and when full it opens with a haptic tick. The fill is a sign that shows what is about to happen.
- A long press that opens a menu (dock, apps in home, files, tiles and grid buttons in the overview) opens the menu after 0.5 seconds with one vibration.
- Things that cannot be undone (log out, restart, power off, closing all windows of a cell in the overview) can only be done by long press. If the finger lifts early while the button or row is filling, nothing happens. This keeps them from happening to a finger that brushed by mistake.
- Buttons that repeat while held (+ and − of the timer) repeat with the same delay and rate as key repeat.

## Pressing outside

- When a panel (notification center, control center, clipboard history) is out, pressing outside puts the panel away. That press does not go to the app.
- A card raised over a panel (the Wi-Fi connection card) closes on an outside press only when nothing has been entered. This keeps a stray finger from losing what was entered.
- A dock raised over the screen goes down when the outside is pressed, and that press goes to the window below.

## Mouse and finger

The same things work with the mouse as with a finger ([principle 5](../design.en.md#principles)).

| Finger | Mouse |
| --- | --- |
| Tap | Left click |
| Drag | Drag with the left button held |
| Long press (menu) | Right click |
| Push up, down or sideways to scroll | Wheel, two-finger scroll on a touchpad |

- Clicks, right clicks and the wheel over a shell screen belong to that screen. If that screen does not use them, nothing happens. They do not go to the window behind: what is visible receives.
- The top edge cannot be pulled down with a mouse. So pressing the top bar opens the same thing as pulling it down ([Top bar](top-bar.en.md)).
- Small targets a finger cannot pick (a single picture in the top bar) get a separate meaning for the mouse only. The finger belongs to the zone around it.

## Wheel

- The mouse wheel and two-finger scrolling on a touchpad are received by the shell screen under the pointer. Over a shell screen, they do not go to the app beneath.
- Over a scrollable list, it scrolls the list within its ends. One notch is 15 px, it follows with a spring, and unlike a finger it does not go past the end. The rubber band is there to let the hand feel the end, so the wheel has no use for it.
- While a finger holds the list, the wheel does nothing.
- For things that go one step at a time (pages, months, volume), one roll counts as one step. A touchpad sends many small scrolls, so what arrives for a short while after a step (0.35 seconds for pages, 60 ms for volume) is discarded.
- Where there is nothing to page or scroll (the tab header, a list that does not overflow), the wheel does nothing.
- The direction and speed of scrolling follow the device's settings (`mouse.natural_scroll`, `touchpad.scroll_factor` and the like) ([Input ownership](input.en.md)).

## Keys

- While a shell screen is receiving keys, those keys do not go to the app. The shell's shortcuts and the keys that cannot be inhibited stay as they are ([Keyboard and shortcuts](keys.en.md)).
- In screens where a list is selected from (the notifications tab, the files tab, clipboard history), ↑ and ↓ select, and the selection is shown with an accent-colored border. Enter is the same as pressing the selection, and Delete removes it.
- On a row that has a menu, the Menu key or Shift+F10 opens the menu.

### Esc

Esc backs out one level at a time.

1. It closes a floating card or menu (the Wi-Fi connection card, the menu of files).
2. It comes back from a level that was entered (the detail and the power menu of the control center, a submenu of the tray).
3. It closes the panel. An Esc the page did not use closes the panel from any tab.

- Sheet-like screens (capture mode, color picker, clipboard history, window switching) are closed by Esc.
- In home, it first ends the search, and if no search is in progress it leaves home.
- In the overview, the shell takes Esc and goes out one level only when `overview.esc` is on ([Overview](overview.en.md)). Any other Esc belongs to the app.

## Sizes and spacing

- The height of a row a finger presses is 44 logical px, and a tall row is 52. The shell's rows and buttons are not made smaller than this.
- Targets smaller than a row, like close in the overview, receive over a wider area (9 mm) than the visible picture. The receiving area does not go outside what it belongs to.
- Neighboring targets are divided at the middle between them. No gap that receives nothing is left between the two.
- Spacing, row height and long press time use the values of one place across the whole shell. Each screen does not keep its own values. This keeps the same thing from having a different feel on each screen.
- The shell's unit is the logical px (physical pixels ÷ scale). Distances tied to the finger (the move threshold, the distance of stages, the speed of a fling) are measured in mm and converted with the real size of each display.
