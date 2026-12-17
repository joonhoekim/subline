# Bottom edge and dock

[← Design](../design.en.md)

This document covers the one gesture of dragging up from the bottom edge, and the dock it brings out. Normally only a thin handle is visible and the dock is hidden below it. In home the dock is always out ([Home](home.en.md)).

## Two stages

A single drag has two stages, depending on the distance dragged.

![A screen with only a thin handle below the window; a screen with the dock out beside a finger that dragged up a little from the bottom; a screen where, dragged further up, the window shrinks and home's apps are revealed behind it](../figures/bottom-edge-stages.en.svg)

| Stage | Judgment | Result |
| --- | --- | --- |
| Dock | Released before `gesture.dock_mm` | The dock comes out and stays. The app is as it was |
| Home | Released beyond it | Home |

- The overview is not on this ladder. The overview is reached by dragging down the top left, with four fingers, and with Mod+O ([Overview](overview.en.md)).
- Turning on `gesture.bottom_overview` makes three stages: released between the dock threshold and `gesture.home_mm` it is the overview, and beyond that it is home.
- The stages are the same when there are no windows at all. In an empty cell the dock is already out, so during the drag no window shrinks and home comes up following the finger.

## Judgment

- The judgment is made by the distance when the finger is lifted. Time-based judgments such as a pause (hold) are not used: the same distance always gives the same result.
- A fast fling up (`gesture.flick_mm_s` or more) is home regardless of distance, and a fast return down is a cancel. The reason a fling is told apart by speed: a short drag for the dock is also fairly fast when the finger is lifted, so the projection of the release point alone cannot tell a short dock drag from a short fling.
- Before the judgment, the finger can be moved back down at any time to cancel.
- A haptic tick is given each time a stage boundary is crossed ([Gestures](gestures.en.md)).
- The gesture works along the whole edge, regardless of where the handle is. This includes the area near the bottom corners that the thumbs reach when the device is held in both hands in landscape.
- There is no action that switches apps by swiping left and right along the bottom edge. It collides with operating apps.

## The edge strip goes to the app first

A finger that touches the edge strip (`gesture.edge_mm`) belongs to the app at first. This keeps the dock from opening when a button at the bottom of a window was meant to be pressed.

- The app receives the touch until it moves by `gesture.move_threshold_mm`.
- If it went up in the meantime, the app's touch is withdrawn (`wl_touch.cancel`) and it becomes an edge gesture.
- If it is simply lifted, it is the app's tap, and if it goes sideways or down, it is the app's drag (a horizontal scrollbar, a slider).
- It is the same rule as the keyboard section of the right edge ([On-screen keyboard](osk.en.md)).

## Animation

- The screen changes continuously with the dragged distance. In the dock section the dock comes up following the finger (it is fully out at the dock threshold), and beyond that the window shrinks and fades and home is revealed.
- With the overview stage on, in that section the current window shrinks toward its place in the cell view, and in the home section the cell view sinks and home is revealed.
- When the finger is lifted, the motion continues from what is visible now to the judged state. The same animation is not played twice.
- From where it was released, the dock carries on the finger's speed and springs fully out or back down. It slides with the same spring when it comes out and hides by a shortcut, an outside touch, or a swipe down: it leaves the way it came in. Visible icons can be pressed while it is sliding too.

## The dock that stays

- Swiping down hides it.
- Touching outside the dock also hides it, and that touch goes on to the app.
- If the dock's menu is open, an outside touch only closes the menu and does not go to the app.

## Composition of the dock

- Pinned apps come first (in the order pinned), then a thin vertical divider, then running apps that are not pinned (in the order their windows were placed).
- Whether a pinned app and a running window are the same app is told by the desktop entry (desktop id, `StartupWMClass`, the last segment of the id). Apps without an entry are told apart by app_id.
- A running app shows a dot below its icon, and the app of the focused window shows a short bar. A pinned app that is not running has no mark.
- An app whose icon is missing or still being read shows the first letter of its name on a rounded square in the app's color, as in home.
- If there are neither pinned apps nor running apps, no empty plate is drawn.

## Appearance and position

- A rounded plate, slightly brighter than the panel, floats at the bottom. This keeps it from being lost on a dark screen. With `dock.backdrop = "outline"` it is a plate in the panel color with a thin bright border.
- On a touch display, if the edge strip is taller than the margin below the plate, the plate sits above the strip: everything drawn as the dock is received by the dock. The end of home's app grid, the hint of an empty cell, and the list and grid of the overview move up with that height too.

## Taps and the menu

- While pressed, the icon shrinks a little, and on release it springs back.
- Tapping a running app goes to that app's window. If it is already in front, it goes to that app's next window.
- Tapping a pinned app that is not running launches it. As in home, the tile is created at once and the card grows from the dock icon ([Home](home.en.md)).
- A long press ([Common interaction](interaction.en.md)) opens a menu above the icon: the app's name, "Close all windows" (only when running), "Pin to dock" or "Unpin". Lifting without moving leaves the menu open. Tapping outside closes it.
- For an app with two or more windows, the menu lists numbered window titles in the order the dock cycles through them. A missing title falls back to the app name. If the list spans several pages, Next page wraps to the first page after the last. Selecting a window closes the dock and focuses that window.
- The menu appears growing from the icon, and on closing it shrinks and fades. It is the same as the app menu of home.

## Dragging to move

If the finger moves past the move threshold while still long-pressing, the menu closes and the icon is lifted and follows the finger 1:1. The other icons step aside with a spring to clear the place where it would be dropped, and the divider and the width of the plate move along. The drop position is decided by the center of the lifted icon.

| Where it is dropped | Result |
| --- | --- |
| The pinned section (before the divider) | Pinned at that position. A pinned app changes its order, and a running app that was not pinned is pinned there |
| After the divider, or completely off the dock above it | Unpin |
| A target in the overview (a tile, an empty cell, a list row) | Opens that app at that place. Pinning stays as it is (composing a split, in [Overview](overview.en.md)) |
| Where there is no target in the overview (empty background, the top bar) | Unpin |

- While at a place that would unpin, the icon shrinks and fades and "Unpin" appears above it. If the app is running, an empty spot is shown at its place among the running apps; if not, the plate shrinks. Dragging it back cancels.
- What will happen on drop is always shown at that place (a preview or "Unpin"). The rule is there so that nothing comes as a surprise.
- An app without a desktop entry cannot be opened, so in the overview too it can only be unpinned.
- On drop, the icon springs from under the finger into its new place. An app that leaves the dock shrinks away where it was dropped.
- In an overflowing dock, holding an icon near either end scrolls the row, faster the closer to the end.
- Dragging an app icon in from home is the same. However, dropping it outside the dock changes nothing (dragging to the dock, in [Home](home.en.md)).

## Pinned list

- The pinned list is `[dock] pinned` (desktop ids or app_ids).
- When pinning, unpinning or reordering by the menu or by dragging, the compositor rewrites that line of the config file. The rest of the content and the comments stay as they are. It can be edited in the settings app too.

## Overflow

If the apps do not fit the screen width, the dock row is dragged sideways to scroll. The scroll physics follow [Common interaction](interaction.en.md). Icons are clipped at the inner edge of the plate. Swiping down still hides the dock.

## When cells move

The dock does not slide with the cell. If the dock slid along when moving between cells, it would look as if it jumped into the next cell.

- When a cell move (three fingers, Mod+arrow, pressing an app of another cell in the dock) starts, the dock fades.
- While a finger drags the cell, it fades quickly following the dragged distance; after release or when moving by key, it fades with a fast spring.
- When the cell stops, it appears smoothly in place, rising from slightly below.
- The dock of the overview does not fade. Actions that touch the dock stay as they are.

## Handle

- The handle is only a visual cue. It is drawn as an overlay on the app and reserves no space.
- It can be hidden by a setting (`hints.handle`), and the gesture stays the same when it is hidden.
- The handle is drawn as usual over a [fullscreen](fullscreen.en.md) window too, and the edge gesture works from the first drag.

## With the mouse

A dock raised over the cell view also belongs to the shell for the mouse, because it must behave as it looks.

- A click is the same as a tap.
- A right click opens the icon's menu, as a long press does.
- The wheel moves an overflowing dock sideways. The window below receives nothing.
- Pressing outside the dock lowers the dock, and the press goes to the window below. It is the same as with a finger.

## Multiple displays

- There is one dock per display. Running apps are shown from all grids, with those of that display's grid first.
- Pressing a running app goes to where that window is: if it is visible on another display, focus goes there, and if it is in a grid no display shows, that grid is brought to this display ([Multiple displays](multi-display.en.md)).
- The bottom edge gesture exists only on touch displays, and belongs to the display that was touched.

## With another shell

- Turning off `shell.dock` means the dock comes out nowhere. Home by the bottom drag stays as it is.
- Turning off `shell.edges` makes the bottom edge itself belong to the app (and to another shell) ([Wayland protocols](protocols.en.md)).

The top edge is out of reach of the thumbs when the device is held in both hands. The control center is not used often, so the cost of moving the hand is accepted, and the dock and home, which are used often, are placed at the bottom where the thumbs reach ([principle 8](../design.en.md)).
