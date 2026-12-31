# Cursor themes and settings per mouse

[← Design](../design.en.md)

Which pictures the cursor is drawn with, when it moves and when it stops, and what each mouse can have of its own. The size of the cursor is in [Screen color and ease of viewing](color.en.md#text-and-cursor-size), and the settings common to mice and touchpads in [Input ownership](input.en.md#mouse-and-touchpad).

## Choosing a theme

`appearance.cursor_theme` chooses one theme by name. Left empty (the default) it is the system's theme (`XCURSOR_THEME`, else Adwaita). The name is looked up in this order.

1. Built-in themes: `pixel`, `cat` (a dot cat), `space` (a rocket), `dungeon`, `pizza`, `sprout`, `reef`, `jelly`. Jelly follows the accent color of the [look](looks.en.md).
2. Your own: `~/.config/subline/cursors/<name>/theme.toml`.
3. Installed Xcursor themes.

A theme that cannot be read leaves a warning saying what is wrong, and the system's theme is drawn. The cursor page of the settings app is where one is chosen, and it previews the motion too. When the `theme.toml` of your own theme is saved, it is read again at once. When only a picture file beside it was changed, `theme.toml` has to be saved once as well.

## Moving and stopping

Each shape has up to three kinds of frames.

| Frames | When |
| --- | --- |
| `frames` | Repeated while in use. The first frame is the picture when standing still |
| `moving` | In place of `frames` while the pointer moves (until 150 ms after its last motion) |
| `rest` | Once, on coming to rest. The last frame stays |

- **Coming to rest**: when it has not moved, pressed or scrolled for 3 seconds, it finishes the turn under way, shows `rest` once and stops. Without `rest` it stops at the first frame. A turn is not cut halfway, so it does not freeze in an awkward pose.
- **A cursor at rest causes no drawing**: there is no timer for a next frame, so the screen is not drawn again. While it moves, too, drawing happens only when the frame changes.
- **Shapes that say something is at work** (`wait`, `progress`) move for up to 60 seconds. If they stopped after 3, the work would look stuck.
- **With reduced motion** (`appearance.motion` is `reduced` or `off`), every shape stays at its first frame. The cursor of a pen over an app that takes pens always does.
- The same rules are used for installed Xcursor themes.

A cursor surface that an app draws itself belongs to the app, so subline cannot stop it.

## Making a theme

It is text, complete in one file. Pictures are written inside as grids of letters or SVG, or `.svg` and `.png` files beside it are called by name.

```toml
version = 1
name = "My arrow"
base = "pixel"

[palette]
"#" = "#202028"
w = "#ffffff"
a = "accent"

[art]
mine = """
#....
##...
#w#..
#wa#.
#####
"""
dot = """
aa
aa
"""

[default]
hotspot = [0, 0]
frames = ["mine", "mine + dot@6,6"]
frame_ms = [400, 120]
rest = "mine"
```

- **Shapes** are tables with CSS cursor names (`default`, `pointer`, `text`, `ew-resize`, …). The closest one stands in for a shape that is missing, `default` last. With `base` the theme starts from a built-in one and only what is written changes. Colors and pictures of the same name also change in the shapes of the `base`.
- **A frame** is the name of a picture, and `"picture + picture@x,y"` lays them over one another. Times are given in `frame_ms`, `moving_ms` and `rest_ms`, one for all or one per frame (120 ms by default, 16 ms at the shortest).
- **The unit of size** is 1/24 of the cursor size (changed with `units`). Grids and PNGs grow only by whole multiples so that the dots stay even, and SVG is drawn at any size.
- **Colors** are `#rrggbb`, `#rrggbbaa`, or the look's `accent`, `text` and `ground`. In SVG the classes `look-accent` (fill), `look-accent-line` (stroke) and `look-accent-stop` (gradient) take that color. `text` and `ground` work the same.
- An unknown key, a missing picture or a letter not in the palette is taken as a typo: the whole theme is not read and the place is told. `subline cursor check FOLDER` shows the same before choosing it.

## The same theme in apps

Apps that draw their own cursor read Xcursor themes. With `appearance.sync_apps` on, the chosen theme is written as an Xcursor theme to `~/.local/share/icons/subline-<name>` and told through `cursor-theme` in gsettings. Apps that subline launches are also given `XCURSOR_THEME`. When an app already running reads the changed theme is up to the app.

The theme apps had before is written down in the state directory when they are first told, and comes back when the theme is emptied. A value another tool chose in the meantime stays. A folder in `~/.local/share/icons` that subline did not write is not overwritten.

## Using it on other systems

`subline cursor list` shows the names of the themes, and `subline cursor export NAME --to FORM [FOLDER]` writes a built-in theme or your own in another form.

| Form | What comes out | How to install |
| --- | --- | --- |
| `xcursor` | An Xcursor theme folder (24–96 px) | Put it in `~/.local/share/icons` and choose it in that desktop |
| `windows` | 17 `.cur` and `.ani` files and an `install.inf` | Right-click `install.inf` to install it and choose it in Mouse Properties |
| `macos` | One `.cape` file | macOS has no cursor themes, so an app called Mousecape is needed |

Motion is carried over only as far as the form can hold it. Other systems do not tell a cursor whether the pointer moves or rests, so `moving` and `rest` are left out. Instead, shapes that are not at work stay at their first frame for 4 seconds each turn. A `.cape` cannot hold a different time per frame, so only the shapes that say something is at work move. A theme that follows the accent is fixed at the color of the moment it is exported.

The Windows and macOS files are made to the specification of the form and have not been tried on real machines.

## Settings per mouse

One `[[mouse.devices]]` table is one mouse. The name is the one the device reports, and `subline msg inputs` and the settings app show it.

```toml
[[mouse.devices]]
name = "Logitech MX Master 3"
speed = 0.3
natural_scroll = true
middle_pan = true
cursor = "cat"
buttons = { side = "overview", extra = "click:middle" }
```

- **Values**: any key of `[mouse]` can have a different value for this mouse only, and what is not written follows `[mouse]`.
- **Cursor**: moving that mouse changes the cursor to its theme. Apps are told only `appearance.cursor_theme`, so it does not change over an app that draws its own cursor.
- **Buttons**: `right`, `middle`, `side`, `extra`, `forward`, `back` and `task` can be given another button's click (`click:middle`), an [action](keys.en.md) that a shortcut can be bound to, or `none`. The left button cannot be changed: if it were changed by mistake, there would be no button to press to undo it. When the settings change after a press, the release still goes the way decided at the press. On the lock and login screens the given actions do nothing.
- **Told apart by name**: two of the same model have the same name and cannot be told apart. The port or the serial number is not used, because the port changes when plugged in elsewhere and many mice have no serial number.
- Touchpads follow the one `touchpad.*` and have the common cursor.
