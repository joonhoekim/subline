# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Joonhoe Kim
"""The shell's own views: the overview's zoom steps, the bottom edge, home and the empty cell."""

TILES = {(0, 0): 1, (2, 0): 2, (0, 1): 1, (1, 1): 2, (2, 2): 1, (1, 2): 2}
CURRENT = (1, 1)


def cell_tiles(f, x, y, w, h, count, current):
    """A cell's tiles side by side; the current cell's in accent with the focus line on the first."""
    pad = h * 0.06
    rx = max(0.6, h * 0.06)
    if count == 1:
        rects = [(x + pad, y + pad, w - 2 * pad, h - 2 * pad)]
    else:
        split = 0.5 if current else 0.6
        left = w * split - 1.5 * pad
        rects = [
            (x + pad, y + pad, left, h - 2 * pad),
            (x + 2 * pad + left, y + pad, w - 3 * pad - left, h - 2 * pad),
        ]
    for rx_, ry, rw, rh in rects:
        f.rect(rx_, ry, rw, rh, "f-accent-fill" if current else "f-fill", rx)
    if current:
        rx_, ry, rw, rh = rects[0]
        f.rect(rx_, ry, rw, rh, "f-accent-line", rx)


def grid_view(f, key, sx, sy, sw, sh, cw, ch, gap, at, dock):
    """A 3x3 grid seen through a screen: cells cw x ch, the current cell's corner at `at`."""
    with f.clipped(sx, sy, sw, sh):
        ox, oy = at[0] - CURRENT[0] * (cw + gap), at[1] - CURRENT[1] * (ch + gap)
        for row in range(3):
            for col in range(3):
                x, y = ox + col * (cw + gap), oy + row * (ch + gap)
                count = TILES.get((col, row), 0)
                if count:
                    cell_tiles(f, x, y, cw, ch, count, (col, row) == CURRENT)
                else:
                    f.rect(x + ch * 0.06, y + ch * 0.06, cw - ch * 0.12, ch - ch * 0.12, "f-line", max(0.6, ch * 0.08))
        if dock:
            dock_plate(f, sx + sw / 2, sy + sh - 1.5, 22, 4, 4)
    f.rect(sx, sy, sw, sh, "f-line", 3)


def dock_plate(f, cx, bottom, w, h, icons, cls="f-line", icon_cls="f-fill"):
    """The dock: a plate floating over the bottom with a row of icons."""
    x, y = cx - w / 2, bottom - h
    f.rect(x, y, w, h, "f-paper", h / 2)
    f.rect(x, y, w, h, cls, h / 2)
    size, step = h * 0.5, w / (icons + 1)
    for i in range(icons):
        f.rect(x + step * (i + 1) - size / 2, y + (h - size) / 2, size, size, icon_cls, size * 0.3)


def panels(f, labels):
    """Three screens in a row with arrows between them and a label under each."""
    f.width, f.height = 180, 56
    xs = [6, 66, 126]
    for i, label in enumerate(labels):
        f.text(xs[i] + 24, 49, label)
        if i:
            f.arrow(f"M{xs[i] - 9} 22 L{xs[i] - 2} 22")
    return [(x, 6, 48, 32) for x in xs]


def overview_zoom(f):
    """The camera stepping back: the cell view, the overview at half size, the whole grid."""
    screens = panels(f, [f.t("칸 화면", "cell view"), f.t("오버뷰", "overview"), f.t("한눈에 보기", "whole grid")])
    sx, sy, sw, sh = screens[0]
    grid_view(f, "cell", sx, sy, sw, sh, sw, sh, 3, (sx, sy), False)
    sx, sy, sw, sh = screens[1]
    cw, ch = sw * 0.5, sh * 0.5
    grid_view(f, "over", sx, sy, sw, sh, cw, ch, 2, (sx + (sw - cw) / 2, sy + (sh - ch) / 2), True)
    sx, sy, sw, sh = screens[2]
    cw, ch, gap = 11, 11 * 2 / 3, 1.5
    gw, gh = 3 * cw + 2 * gap, 3 * ch + 2 * gap
    top = sy + (sh - 6 - gh) / 2
    grid_view(f, "whole", sx, sy, sw, sh, cw, ch, gap, (sx + (sw - gw) / 2 + cw + gap, top + ch + gap), True)


def bottom_edge_stages(f):
    """One drag up from the bottom edge: the handle at rest, a short drag leaves the dock, a long one home."""
    screens = panels(f, [f.t("핸들", "handle"), f.t("짧게 놓으면 독", "short: dock"), f.t("더 끌면 홈", "further: home")])
    sx, sy, sw, sh = screens[0]
    f.rect(sx + 1.5, sy + 1.5, sw - 3, sh - 3, "f-fill", 2)
    f.rect(sx + sw / 2 - 8, sy + sh - 4, 16, 2, "f-accent-fill", 1)
    f.rect(sx, sy, sw, sh, "f-line", 3)

    sx, sy, sw, sh = screens[1]
    f.rect(sx + 1.5, sy + 1.5, sw - 3, sh - 3, "f-fill", 2)
    dock_plate(f, sx + 20, sy + sh - 1.5, 26, 5.5, 4, "f-accent-line", "f-accent-fill")
    fx, fy = sx + 40, sy + sh - 11
    f.line(fx, sy + sh, fx, fy + 4.2, "f-trail")
    f.finger(fx, fy)
    f.rect(sx, sy, sw, sh, "f-line", 3)

    sx, sy, sw, sh = screens[2]
    for row in range(3):
        for col in range(6):
            f.rect(sx + 6 + col * 6.6, sy + 4 + row * 6.2, 3.8, 3.8, "f-accent-fill", 1)
    f.rect(sx + sw * 0.25, sy + 6, sw * 0.5, sh * 0.5, "f-fill", 1.5)
    f.rect(sx + sw * 0.25, sy + 6, sw * 0.5, sh * 0.5, "f-line", 1.5)
    dock_plate(f, sx + 20, sy + sh - 1.5, 26, 5.5, 4)
    fx, fy = sx + 40, sy + 9
    f.line(fx, sy + sh, fx, fy + 4.2, "f-trail")
    f.finger(fx, fy)
    f.rect(sx, sy, sw, sh, "f-line", 3)


def icon_row(f, cx, y, count, cls, size=5, step=9):
    x0 = cx - ((count - 1) * step + size) / 2
    for i in range(count):
        f.rect(x0 + i * step, y, size, size, cls, 1.2)


def home_layout(f):
    """Home from the top: clock and date, the search field, the frequent apps over a rule, every app, the dock."""
    f.width, f.height = 160, 74
    sx, sy, sw, sh = 6, 6, 93, 62
    cx = sx + sw / 2
    f.rect(sx + 1.2, sy + 1.2, sw - 2.4, 3, "f-fill", 1.5)
    f.text(cx, sy + 12.5, "9:41")
    f.text(cx, sy + 18, f.t("12월 2일 수요일", "Wednesday, December 2"), "f-note")
    f.rect(cx - 22, sy + 21.5, 44, 5.5, "f-accent-line", 2.75)
    icon_row(f, cx, sy + 32.5, 6, "f-accent-fill")
    f.line(cx - 26, sy + 40.5, cx + 26, sy + 40.5)
    icon_row(f, cx, sy + 43, 6, "f-fill")
    icon_row(f, cx, sy + 49.5, 6, "f-fill")
    dock_plate(f, cx, sy + sh - 1.5, 34, 5, 5)
    f.rect(sx, sy, sw, sh, "f-line", 3)
    lx = sx + sw + 5
    f.text(lx, sy + 17, f.t("시계와 날짜", "clock, date"), anchor="start")
    f.text(lx, sy + 26.5, f.t("검색 상자", "search"), anchor="start")
    f.text(lx, sy + 37.5, f.t("자주 쓰는 앱", "frequent apps"), anchor="start")
    f.text(lx, sy + 50, f.t("모든 앱", "all apps"), anchor="start")
    f.text(lx, sy + 60.5, f.t("독", "dock"), anchor="start")


def cover(f, sx, sy, sw, dy):
    """The cell cover moved up by dy: clock, date, the cell's name, the grid map, the hint."""
    cx = sx + sw / 2
    f.text(cx, sy + 13 - dy, "9:41")
    f.text(cx, sy + 19 - dy, f.t("12월 2일 수요일", "Wednesday, December 2"), "f-note")
    f.text(cx, sy + 28.5 - dy, f.t("칸 5", "Cell 5"))
    size, gap = 3, 0.9
    x0 = cx - (3 * size + 2 * gap) / 2
    for row in range(3):
        for col in range(3):
            lit = (col, row) == CURRENT
            f.rect(x0 + col * (size + gap), sy + 31.5 - dy + row * (size + gap), size, size, "f-accent-fill" if lit else "f-fill", 0.6)
    f.text(cx, sy + 48 - dy, f.t("위로 밀어 홈 열기", "Swipe up for Home"), "f-note")


def top_bar(f, sx, sy, sw):
    f.rect(sx + 1.2, sy + 1.2, sw - 2.4, 2.5, "f-fill", 1.25)


def home_over_cover(f):
    """The empty cell's cover, and home pulled up from below like a page, pushing the cover up."""
    f.width, f.height = 198, 76
    sw, sh, sy = 84, 56, 6
    left, right = 6, 108
    top_bar(f, left, sy, sw)
    cover(f, left, sy, sw, 0)
    dock_plate(f, left + sw / 2, sy + sh - 1.2, 30, 4, 4)
    f.rect(left, sy, sw, sh, "f-line", 3)
    f.text(left + sw / 2, 71, f.t("칸 표지", "cell cover"))

    f.arrow(f"M{left + sw + 5} 34 L{right - 5} 34")

    dy = 32
    with f.clipped(right, sy, sw, sh):
        cover(f, right, sy, sw, dy)
        top = sy + sh - dy
        cx = right + sw / 2
        f.rect(right + 0.6, top, sw - 1.2, sh, "f-paper", 3)
        f.rect(right + 0.6, top, sw - 1.2, sh, "f-accent-line", 3)
        f.text(cx, top + 8.5, "9:41")
        f.rect(cx - 20, top + 11.5, 40, 4.5, "f-accent-line", 2.25)
        icon_row(f, cx, top + 19, 6, "f-accent-fill", 4.2, 7)
        dock_plate(f, cx, sy + sh - 1.2, 30, 4, 4)
    top_bar(f, right, sy, sw)
    fx, fy = right + sw - 12, top + 8
    f.line(fx, sy + sh, fx, fy + 4.2, "f-trail")
    f.finger(fx, fy)
    f.rect(right, sy, sw, sh, "f-line", 3)
    f.text(cx, 71, f.t("끌어 올리면 홈", "pull up: home"))


FIGURES = {
    "overview-zoom": overview_zoom,
    "bottom-edge-stages": bottom_edge_stages,
    "home-layout": home_layout,
    "home-over-cover": home_over_cover,
}
