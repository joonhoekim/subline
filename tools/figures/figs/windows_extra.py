# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Joonhoe Kim
"""Windows outside the grid and over it: the drawer, picture-in-picture, the top bar."""


def screen(f, top_bar=True):
    """A display with its top bar; returns the work area (x, y, w, h) under it."""
    f.rect(10, 8, 100, 68, "f-line", 6)
    if top_bar:
        f.rect(14, 12, 92, 4, "f-fill", 1)
        return 14, 18, 92, 54
    return 14, 12, 92, 60


def drawer(f):
    """A finger pulls the drawer down from the top edge; it lies over the tiles with a gap around it."""
    x, y, w, h = screen(f)
    f.rect(x, y, w / 2 - 1.5, h, "f-fill", 2)
    f.rect(x + w / 2 + 1.5, y, w / 2 - 1.5, h, "f-fill", 2)
    gap = 2.5
    dx, dy, dw, dh = x + gap, y + gap, w - 2 * gap, h / 2
    f.rect(dx, dy, dw, dh, "f-paper", 2)
    f.rect(dx, dy, dw, 5, "f-accent-fill", 2)
    f.rect(dx, dy + 3, dw, 2, "f-accent-fill", 0)
    f.rect(dx, dy, dw, dh, "f-accent-line", 2)
    f.path(f"M60 10 V{dy + dh - 5}", "f-trail")
    f.finger(60, dy + dh)


def drawer_bar(f):
    """The drawer's bar: close the app alone at the front, the title, then take out, maximize, hide."""
    f.width, f.height = 120, 58
    f.rect(6, 6, 108, 46, "f-paper", 3)
    f.rect(6, 6, 108, 13, "f-accent-fill", 3)
    f.rect(6, 15, 108, 4, "f-accent-fill", 0)
    f.rect(6, 6, 108, 46, "f-accent-line", 3)
    cy = 12.5
    f.path(f"M10 {cy - 2.5} l5 5 M15 {cy - 2.5} l-5 5", "f-line")
    f.text(21, cy + 2.2, f.t("파일", "Files"), "f-text", "start")
    f.rect(78.5, cy - 2.5, 7, 5, "f-accent-line", 1)
    f.line(82, cy - 2.5, 82, cy + 2.5, "f-accent-line")
    f.rect(91.5, cy - 2.5, 5, 5, "f-accent-line", 1)
    f.line(103.5, cy, 108.5, cy, "f-accent-line")
    for bx, by, label, anchor in (
        (12.5, 27, f.t("앱 끄기", "close app"), "start"),
        (82, 30, f.t("타일로 꺼내기", "take out"), "end"),
        (94, 38, f.t("최대화", "maximize"), "end"),
        (106, 46, f.t("숨기기", "hide"), "end"),
    ):
        side = 1 if anchor == "start" else -1
        f.path(f"M{bx} 21 V{by} h{side * 2}", "f-line")
        f.text(bx + side * 3.5, by + 1.9, label, "f-note", anchor)


def pip(f):
    """Picture-in-picture in the bottom-right corner; the next ones take the other corners in order."""
    x, y, w, h = screen(f)
    f.rect(x, y, w / 2 - 1.5, h, "f-fill", 2)
    f.rect(x + w / 2 + 1.5, y, w / 2 - 1.5, h, "f-fill", 2)
    pw, ph, m = 25, 14, 3
    corners = [
        (x + w - m - pw, y + h - m - ph),
        (x + m, y + h - m - ph),
        (x + w - m - pw, y + m),
        (x + m, y + m),
    ]
    for i, (cx, cy) in enumerate(corners):
        if i == 0:
            f.rect(cx, cy, pw, ph, "f-accent-fill", 2)
            f.rect(cx, cy, pw, ph, "f-accent-line", 2)
            f.path(f"M{cx + pw / 2 - 2} {cy + ph / 2 - 3} l5 3 l-5 3 z", "f-paper")
        else:
            f.rect(cx, cy, pw, ph, "f-paper", 2)
            f.rect(cx, cy, pw, ph, "f-trail", 2)
        f.text(cx + pw / 2, cy + ph / 2 + 2.2, str(i + 1) if i else "", "f-text")


def top_bar(f):
    """The top bar in three zones; dragging down from each opens a different panel."""
    f.width, f.height = 150, 56
    f.path("M4 56 V10 a6 6 0 0 1 6 -6 H140 a6 6 0 0 1 6 6 V56", "f-line")
    f.rect(8, 8, 134, 8, "f-accent-fill", 2)
    zone = 142 / 3
    for i in (1, 2):
        f.line(4 + zone * i, 18, 4 + zone * i, 54, "f-line")
    cy = 12
    f.circle(13, cy, 2, "f-paper")
    for r in range(3):
        for c in range(3):
            cls = "f-paper" if (r, c) == (1, 1) else "f-fill"
            f.rect(18 + c * 2.6, cy - 3.4 + r * 2.6, 1.8, 1.8, cls, 0.3)
    mid = 4 + zone * 1.5
    for k in range(3):
        f.rect(mid - 9 + k * 5, cy - 2, 4, 4, "f-paper" if k == 1 else "f-fill", 1)
    f.circle(mid + 8.5, cy, 2, "f-warm-fill")
    for k in range(4):
        f.rect(112 + k * 4.5, cy - 1.5, 3, 3, "f-fill", 0.8)
    f.rect(130, cy - 1.6, 8, 3.2, "f-paper", 0.8)
    labels = [f.t("오버뷰", "overview"), f.t("알림 센터", "notifications"), "control center"]
    for i, label in enumerate(labels):
        cx = 4 + zone * (i + 0.5)
        f.arrow(f"M{cx} 21 V34")
        f.text(cx, 44, label)


FIGURES = {"drawer": drawer, "drawer-bar": drawer_bar, "pip": pip, "top-bar": top_bar}
