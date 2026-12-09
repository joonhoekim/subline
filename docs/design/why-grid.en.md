# Why a grid

[← Design](../design.en.md)

Work with many windows open and a desktop breaks down in one of two ways. Windows pile up in layers and the user hunts for the one they wanted, or the whole screen is laid out again every time a window opens and what they were just looking at moves. Holding a tablet makes it worse. A finger cannot grab the corner of a window.

subline's answer is a grid. This document covers where that answer came from. The rules of the behavior are in [Grid and cells](grid.en.md) and [Multiple displays](multi-display.en.md).

## What the grid looks like

![A 3×3 grid. The middle cell is the current screen, and that cell is split into two tiles. The other cells have tiles of their own.](../figures/grid.svg)

- One screen is one cell. The cells are laid out in a grid such as 3×3. It is the workspaces of other desktops spread out in rows and columns.
- A new window becomes a tile that divides the current cell. Windows do not overlap and do not float.
- A three-finger swipe pulls the next cell out, following the fingers. Swipe all the way and the view moves over, let go halfway and it springs back. Peeking at what is next door is the main use of this gesture.
- Putting four fingers down pulls the camera back and the grid comes into view ([Overview](overview.en.md)).

Mail goes in the left cell, code in the middle, documents on the right. The places do not change, so the hand remembers them first.

## Who decides where a window goes

Window management comes down to one question. When the user has not said what they want, where does a new window go? So far there are two answers.

| | floating | Automatic tiling |
| --- | --- | --- |
| Who decides | The user | The system |
| When it fails | The screen gets messy | What the user placed changes without permission |
| Where it is hard | Endless exceptions such as the first place to put a window, windows that went off screen, and unplugging a monitor | Negotiating with apps that insist on a minimum size and with windows such as dialogs |

Floating has survived for decades, but not because it is easy to learn. Beginners mostly use windows maximized, and users who had never used a desktop picked up the fullscreen of mobile right away.

It survived because its failure is mild. Users put up with mess, but they do not put up with losing control.

## The real criterion: what is not touched stays as it is

There is a bigger question than floating or tiling. Does what the user has not touched change?

- Automatic tiling is disorienting at first not because it is tiling but because the whole screen is laid out again every time a window opens.
- In niri the system does the placing, and yet a new window does not change the size or place of other windows. So it is as stable as floating and nothing overlaps.

subline makes this [principle](../design.en.md) 7 (spatial stability). A new window shrinks only the tiles of the current cell and does not touch other cells. This is because the cell the user is looking at is the least surprising place ([Grid and cells](grid.en.md#spatial-stability-and-its-exception)).

## A finger cannot grab a corner

Grabbing a window border to resize it assumes the precision of a mouse cursor. A fingertip is several times wider than that border. On touch, the freedom of floating becomes inconvenience as it is.

A grid does not demand precise handling. Windows are placed by dividing a cell, and shares are changed by dragging a seam or by 1/6 at a time.

## Old apps support this model

Linux apps are built on the premise of floating and assume that a window can be any size. Unlike mobile apps, which assume a fixed screen size, they hold up at 1/3 width or at 2/3 width. This is the basis for letting the tiles that divide a cell take 1/3, 1/2 and 2/3.

## What is deliberately not done

- **A ribbon that goes on sideways without end.** Laying columns side by side inside a cell, as niri does, has the same use as a grid one cell wide. With two models every behavior would have to be decided twice, so there is only the grid.
- **Floating windows.** Only two kinds of window overlap. [Picture-in-picture](pip.en.md) is small and always sits in a corner, and the [drawer](drawer.en.md) comes out of an edge and has one place. In neither does the user set place and size by hand, so the endless exceptions of floating are not brought in.
- **Grids that wander between displays.** A grid belongs to one display and moves only when the user moves it.
  - If all displays shared a view of one grid, a large monitor would show a single cell and that monitor would have no overview of the grid.
  - If a grid moved to the display that called it, the user could not remember what is on which screen. Spatial stability applies between displays too.

## Its place among other models

"Floating versus tiling" is a phrase with several axes mixed in. Separating the axes shows where subline stands.

| Axis | One side | The other side | subline |
| --- | --- | --- | --- |
| Who decides the placement | The user (floating) | The system (dynamic tiling) | The system, only inside the current cell |
| Overlap | Overlaps (stacking) | Does not overlap (tiling) | Does not overlap |
| Space | The size of the screen | An endless canvas (scrollable) | A grid of screen-sized cells |
| Windows seen at once | One (mobile fullscreen) | Several | The tiles of the current cell |

Floating is the default of GNOME and KDE, and tiling divides into manual tiling such as i3 and dynamic tiling such as dwm and xmonad. niri and PaperWM are scrollable tiling.

## Why on Linux

- **The desktop is tied to floating.** GNOME is the closest to touch but cannot take floating out of its defaults. The overview-centered design, the mobile shell that uses one app fullscreen, and the proposals for automatic tiling are traces of trying to get away from it. What holds it back is not technology but the inertia of a large user base.
- **Mobile approaches from the other side.** iOS and Android started from a fixed fullscreen and fixed splits, and as tablets become productivity devices they are bringing in windows that resize and overlap.
- **On Linux the window management model is a replaceable part.** Floating, tiling and scrolling exist side by side. On a platform where the shell is fixed to one, a third way cannot be tried.
