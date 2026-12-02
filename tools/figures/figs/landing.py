# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Joonhoe Kim
"""The three ideas: the grid, gestures that follow the finger, one program."""

W, H, GAP = 30, 19, 6


def cell(col, row):
    return 8 + col * (W + GAP), 6 + row * (H + GAP)


def grid(f):
    """A 3x3 grid of screen-sized cells; the middle one, the one on screen, split into two tiles."""
    tiles = {(0, 0): 1, (2, 0): 2, (0, 1): 1, (2, 2): 1, (1, 2): 2}
    for row in range(3):
        for col in range(3):
            x, y = cell(col, row)
            if (col, row) == (1, 1):
                f.rect(x - 1.5, y - 1.5, W + 3, H + 3, "f-accent-line", 3)
                f.rect(x + 1.5, y + 1.5, W / 2 - 2.5, H - 3, "f-accent-fill", 1.5)
                f.rect(x + W / 2 + 1, y + 1.5, W / 2 - 2.5, H - 3, "f-accent-fill", 1.5)
                continue
            f.rect(x, y, W, H, "f-line", 2)
            n = tiles.get((col, row), 0)
            if n == 1:
                f.rect(x + 2, y + 2, W - 4, H - 4, "f-fill", 1)
            elif n == 2:
                f.rect(x + 2, y + 2, W * 0.6 - 3, H - 4, "f-fill", 1)
                f.rect(x + W * 0.6 + 1, y + 2, W * 0.4 - 3, H - 4, "f-fill", 1)


def swipe(f):
    """Three fingers dragging the next cell in from the right; the current one moves away with them."""
    f.rect(10, 10, 100, 64, "f-line", 7)
    f.rect(15, 15, 56, 54, "f-fill", 2)
    f.rect(75, 15, 30, 54, "f-accent-fill", 2)
    f.path("M96 28 h-26 M96 42 h-30 M96 56 h-26", "f-trail")
    for cx, cy in ((68, 28), (64, 42), (68, 56)):
        f.finger(cx, cy)


def one_program(f):
    """Compositor, window manager and shell stacked as one program; the settings app beside it."""
    f.rect(8, 8, 74, 68, "f-accent-line", 5)
    layers = [f.t("셸", "shell"), f.t("창 관리자", "window manager"), f.t("컴포지터", "compositor")]
    for i, name in enumerate(layers):
        f.rect(13, 13 + i * 21, 64, 16, "f-accent-fill" if i == 0 else "f-fill", 2)
        f.text(45, 24 + i * 21, name)
    f.rect(86, 33, 31, 22, "f-line", 3)
    f.text(101.5, 46.5, f.t("설정 앱", "settings"))


FIGURES = {"grid": grid, "swipe": swipe, "one-program": one_program}
