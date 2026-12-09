# Drag and drop

[← Design](../design.en.md)

Drags started by an app (files, text, tabs, images) are accepted between apps and within one app.

## Starting and following

- A drag starts only from a press that an app holds: a pointer with a mouse button held down, or a finger touching the app. When it becomes a drag (long press, movement threshold) is decided by the app.
- A press on a shell screen does not go to an app, so it cannot start a drag.
- A drag follows the pointer or the finger that started it. Other fingers go to the drag (they are not used) and do not move the keyboard focus. Mouse buttons during a drag belong to the drag.
- The icon the app gave is drawn at that point, offset by the amount the app set, above windows, shell screens, layer surfaces and the OSD. The cursor is shown above it.

## Where to drop

- The only places to drop are app surfaces. The surface at the point is looked for in this order.
  1. An overlay layer surface.
  2. If a surface of the shell (the top bar, an open panel, the on-screen keyboard, a notification banner, the dock) covers it, none.
  3. The surface the pointer would enter: in the cell view the top layer, windows and the bottom layer, in home and the overview only the overlay and top layers, over the lock and login screens none.
- Dropping where there is no place to drop cancels the drag. When it is dropped where an app has agreed to take it, the source hears that it was dropped and then that the receiving app has finished, in that order.
- A drop leaves the keyboard focus and the view as they are. Drag and drop is not a press, and it is the same as the rule that an app in the back does not come to the front by itself (activation in [Wayland protocols](protocols.en.md)).
- Even while the drag is still, if the window under it moves (the cell view moves or the layout changes), the surface at the point is looked up again every frame, and if it has changed the drag enters the new surface.

## Cancel

A drag is canceled in the following cases. The source hears the cancel, and the app under it hears that the drag has left.

- Esc. It is taken after system keys and before shortcuts, and does not go to the app.
- The source disappears (the app destroys the source or dies).
- Lock. The drag is canceled before the fingers and the pointer are released.
- The screen turns off, another VT, the display is removed.
- A shell gesture takes the fingers (below).

## Fingers and shell gestures

- Shell gestures do not take a drag away. For an edge drag, only a finger that touches while no finger is touching belongs to the shell, and a three-finger gesture counts only the fingers that touch within the decision window after the first finger ([Input ownership](input.en.md)). So every finger that touches during a drag started by a long press belongs to the drag.
- If three fingers touch within the decision window and the shell takes them, the app hears a touch cancel, and a drag that had started by then is canceled.

## Not carried to another cell

An app's drag and drop does not carry over to another cell or grid. Moving a window to another cell or grid is done by the rearranging in the overview, long-pressing a tile and dragging it ([Overview](overview.en.md)), and by keys. If a drag in the cell view could carry across cells, it would easily carry when not intended.

- So during a drag there is no way to go to the overview and no way to carry over to another grid.
- With **edge dwell** (`dnd.edge_dwell`, off by default) turned on, holding a drag at an edge of the display for a moment moves the grid one cell that way. It is the same motion as a three-finger swipe going on release, and while the drag stays there it goes one more cell at a time. It happens only in the cell view.
- Edge dwell triggers by mistake when dwelling to drop near the edge of a window (a scrollbar, a tab row) or when passing slowly on the way across to another display. So it is off by default. Whether to keep the setting is not decided ([Open questions](open-questions.en.md)).

## X11 apps

X11 apps go through xwayland-satellite. satellite bridges only the clipboard and the primary selection and does not bridge XDND, so drag and drop between an X11 app and a Wayland app does not work. Between X11 apps it happens inside one Xwayland, so subline does not know about it.
