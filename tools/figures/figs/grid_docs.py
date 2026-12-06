# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Joonhoe Kim
"""Grid and multi-display: the two split modes, resizing the grid, a display unplugged."""

CW, CH = 43.2, 27
M = 2 / 3
BSP = [
    [(0, 0, 1, 1)],
    [(0, 0, 0.5, 1), (0.5, 0, 0.5, 1)],
    [(0, 0, 0.5, 1), (0.5, 0, 0.5, 0.5), (0.5, 0.5, 0.5, 0.5)],
    [(0, 0, 0.5, 1), (0.5, 0, 0.5, 0.5), (0.5, 0.5, 0.25, 0.5), (0.75, 0.5, 0.25, 0.5)],
]
MAIN = [
    [(0, 0, 1, 1)],
    [(0, 0, M, 1), (M, 0, 1 - M, 1)],
    [(0, 0, M, 1), (M, 0, 1 - M, 0.5), (M, 0.5, 1 - M, 0.5)],
    [(0, 0, M, 1), (M, 0, 1 - M, 1 / 3), (M, 1 / 3, 1 - M, 1 / 3), (M, 2 / 3, 1 - M, 1 / 3)],
]


def stages(f, y0, layouts):
    """Cells side by side, each split into tiles (x, y, w, h as fractions); the last tile is the new one."""
    for i, tiles in enumerate(layouts):
        x0 = 8 + i * (CW + 12)
        f.rect(x0, y0, CW, CH, "f-line", 2.5)
        for n, (x, y, w, h) in enumerate(tiles):
            tx, ty, tw, th = x0 + 1.5 + x * (CW - 3), y0 + 1.5 + y * (CH - 3), w * (CW - 3), h * (CH - 3)
            f.rect(tx + 0.5, ty + 0.5, tw - 1, th - 1, "f-accent-fill" if n == len(tiles) - 1 else "f-fill", 1)
            f.text(tx + tw / 2, ty + th / 2 + 2.3, str(n + 1))
        if i:
            f.arrow(f"M{x0 - 10} {y0 + CH / 2} h7")


def tiles_modes(f):
    """Windows opening one by one in a bsp cell and in a main cell; the new tile is the accented one."""
    f.width, f.height = 8 + 4 * CW + 3 * 12 + 8, 13 + 2 * CH + 18 + 7
    f.text(8, 9, f.t("이분할", "bsp"), anchor="start")
    stages(f, 13, BSP)
    f.text(8, 9 + CH + 18, f.t("주 타일", "main"), anchor="start")
    stages(f, 13 + CH + 18, MAIN)


GW, GH, GG = 12, 8, 2


def grid(f, x0, y0, n, filled, frame=None):
    """An n x n grid; filled maps (col, row) to a list of tile classes (one tile, or two side by side)."""
    for row in range(n):
        for col in range(n):
            x, y = x0 + col * (GW + GG), y0 + row * (GH + GG)
            centre = col == row == n // 2
            f.rect(x, y, GW, GH, "f-accent-line" if centre else "f-line", 1.5)
            tiles = filled.get((col, row), [])
            w = (GW - 2) / max(len(tiles), 1)
            for i, cls in enumerate(tiles):
                f.rect(x + 1 + i * w + (0.4 if i else 0), y + 1, w - (0.4 if len(tiles) > 1 else 0), GH - 2, cls, 0.8)
    if frame:
        c0, r0, k = frame
        f.rect(x0 + c0 * (GW + GG) - 1, y0 + r0 * (GH + GG) - 1, k * (GW + GG) - GG + 2, k * (GH + GG) - GG + 2, "f-warm-line", 2)


def size(n):
    return n * (GW + GG) - GG, n * (GH + GG) - GG


def grid_grow(f):
    """3x3 to 5x5: the middle stays the middle and the old cells keep their places; new cells are empty."""
    w3, h3 = size(3)
    w5, h5 = size(5)
    f.width, f.height = 8 + w3 + 24 + w5 + 8, h5 + 12
    cells3 = {(1, 1): ["f-accent-fill", "f-accent-fill"], (0, 0): ["f-fill"], (2, 0): ["f-fill", "f-fill"], (2, 2): ["f-fill"]}
    y3 = 6 + (h5 - h3) / 2
    grid(f, 8, y3, 3, cells3)
    f.arrow(f"M{8 + w3 + 5} {6 + h5 / 2} h14")
    x5 = 8 + w3 + 24
    grid(f, x5, 6, 5, {(c + 1, r + 1): v for (c, r), v in cells3.items()}, frame=(1, 1, 3))


def grid_shrink(f):
    """5x5 to 3x3: windows of the outer cells go to the nearest remaining cell and split it like a new window."""
    w3, h3 = size(3)
    w5, h5 = size(5)
    f.width, f.height = 8 + w5 + 24 + w3 + 8, h5 + 12
    cells5 = {(2, 2): ["f-accent-fill"], (1, 1): ["f-fill"], (0, 0): ["f-warm-fill"], (4, 2): ["f-warm-fill"], (3, 1): ["f-fill"]}
    grid(f, 8, 6, 5, cells5, frame=(1, 1, 3))

    def centre(x0, y0, col, row):
        return x0 + col * (GW + GG) + GW / 2, y0 + row * (GH + GG) + GH / 2

    for (a, b) in (((0, 0), (1, 1)), ((4, 2), (3, 2))):
        x1, y1 = centre(8, 6, *a)
        x2, y2 = centre(8, 6, *b)
        dx, dy = x2 - x1, y2 - y1
        f.arrow(f"M{x1:.2f} {y1:.2f} L{x1 + dx * 0.8:.2f} {y1 + dy * 0.8:.2f}")
    f.arrow(f"M{8 + w5 + 5} {6 + h5 / 2} h14")
    grid(f, 8 + w5 + 24, 6 + (h5 - h3) / 2, 3, {
        (1, 1): ["f-accent-fill"], (0, 0): ["f-fill", "f-warm-fill"], (2, 0): ["f-fill"], (2, 1): ["f-warm-fill"],
    })


def display(f, x, y, w, h, tiles, chips):
    """A display showing a cell of two tiles, and under it one chip per grid it holds (the shown one filled)."""
    f.rect(x, y, w, h, "f-line", 2.5)
    f.rect(x + 2, y + 2, (w - 4) * 0.55 - 0.5, h - 4, tiles, 1)
    f.rect(x + 2 + (w - 4) * 0.55 + 0.5, y + 2, (w - 4) * 0.45 - 0.5, h - 4, tiles, 1)
    cx = x + w / 2 - (len(chips) * 10 - 2) / 2
    for i, (n, shown) in enumerate(chips):
        f.rect(cx + i * 10, y + h + 3, 8, 8, "f-accent-fill" if shown else "f-line", 1.5)
        f.text(cx + i * 10 + 4, y + h + 9.3, str(n))


def display_unplug(f):
    """Unplugging the monitor: its grids go to the tablet unchanged and hidden; plugging it back returns them."""
    f.width, f.height = 168, 56
    base = 40
    display(f, 8, base - 20, 30, 20, "f-fill", [(1, True)])
    display(f, 42, base - 28, 46, 28, "f-warm-fill", [(2, True), (3, False)])
    f.arrow("M96 22 h22")
    f.text(107, 17, f.t("뽑기", "unplug"))
    f.arrow("M118 34 h-22")
    f.text(107, 43, f.t("다시 꽂기", "plug in"))
    display(f, 128, base - 20, 30, 20, "f-fill", [(1, True), (2, False), (3, False)])


def cell_at(f):
    """A 3x3 grid, each cell named by where it is from the middle; the middle accented, x and y as arrows."""
    w, h, gap = 30, 19, 3
    x0, y0 = 14, 6
    f.width, f.height = x0 + 3 * w + 2 * gap + 16, y0 + 3 * h + 2 * gap + 12
    for row in range(3):
        for col in range(3):
            x, y = x0 + col * (w + gap), y0 + row * (h + gap)
            middle = (row, col) == (1, 1)
            f.rect(x, y, w, h, "f-accent-fill" if middle else "f-fill", 2)
            f.text(x + w / 2, y + h / 2 + 2.3, f"{col - 1},{1 - row}")
    right = x0 + 3 * w + 2 * gap
    bottom = y0 + 3 * h + 2 * gap
    cx, cy = x0 + w + gap + w / 2, y0 + h + gap + h / 2
    f.arrow(f"M{cx + 9} {bottom + 6} H{right + 2}")
    f.text(right + 6, bottom + 8, "x")
    f.arrow(f"M{right + 6} {cy + 6} V{y0 + 2}")
    f.text(right + 11.5, y0 + 6, "y")


FIGURES = {
    "cell-at": cell_at,
    "tiles-modes": tiles_modes,
    "grid-grow": grid_grow,
    "grid-shrink": grid_shrink,
    "display-unplug": display_unplug,
}
