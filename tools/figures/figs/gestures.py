# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Joonhoe Kim
"""Gestures: the twelve edge zones, the ladder of a drag, peek, deciding on release."""


def edge_zones(f):
    """The screen's four edge bands split in three; the zones with a default action in accent.

    The top and bottom bands run the full width: where bands meet in a corner, the horizontal edge wins.
    """
    f.width, f.height = 184, 104
    x0, y0, w, h = 8, 8, 168, 88
    inset, band, gap = 1.6, 7, 1.2
    f.rect(x0, y0, w, h, "f-line", 6)
    acts = "f-accent-fill"
    none = "f-fill"
    third = (w - 2 * inset - 2 * gap) / 3
    for i, cls in enumerate((acts, acts, acts)):
        f.rect(x0 + inset + i * (third + gap), y0 + inset, third, band, cls, 1.5)
    for i in range(3):
        f.rect(x0 + inset + i * (third + gap), y0 + h - inset - band, third, band, acts, 1.5)
    top = y0 + inset + band + gap
    side = (h - 2 * (inset + band + gap) - 2 * gap) / 3
    for i in range(3):
        f.rect(x0 + inset, top + i * (side + gap), band, side, none, 1.5)
        f.rect(x0 + w - inset - band, top + i * (side + gap), band, side, acts if i == 2 else none, 1.5)

    ly = y0 + inset + band + 9
    inner = (w - 2 * (inset + band)) / 3
    for i, label in enumerate((f.t("오버뷰", "overview"), f.t("알림", "notifications"), "control center")):
        f.text(x0 + inset + band + (i + 0.5) * inner, ly, label)
    f.text(x0 + w / 2, y0 + h - inset - band - 4, f.t("독 / 홈", "dock / home"))
    kx = x0 + w - inset - band - 3
    f.text(kx, top + 2 * (side + gap) + side / 2 + 2, f.t("키보드", "keyboard"), anchor="end")
    f.text(x0 + inset + band + 3, top + side + gap + side / 2 + 2, f.t("앱의 것", "the app's"), "f-note", "start")
    f.text(kx, top + side + gap + side / 2 + 2, f.t("앱의 것", "the app's"), "f-note", "end")


def edge_ladder(f):
    """A finger dragging up from the bottom edge: the distance from the edge picks the rung.

    Default bottom edge: below the first boundary nothing happens, then the dock, then home.
    The dock rises with the finger.
    """
    f.width, f.height = 120, 88
    left, right, top, bottom = 8, 78, 6, 80
    f.path(f"M{left} {top} V{bottom - 5} Q{left} {bottom} {left + 5} {bottom} H{right - 5} Q{right} {bottom} {right} {bottom - 5} V{top}")
    f.rect(left + 2, top, right - left - 4, bottom - top - 2, "f-fill", 1.5)
    dock, home = bottom - 6, bottom - 40
    finger = bottom - 24
    f.rect(left + 12, finger + 6, right - left - 24, bottom - finger - 10, "f-accent-fill", 2.5)
    for y in (dock, home):
        f.line(left - 2, y, right + 6, y, "f-dash")
    f.path(f"M{(left + right) / 2} {bottom - 1} V{finger + 4}", "f-trail")
    f.finger((left + right) / 2, finger)
    x = right + 10
    f.text(x, bottom - 1.5, f.t("취소", "cancel"), "f-note", "start")
    f.text(x, (dock + home) / 2 + 2, f.t("독", "dock"), anchor="start")
    f.text(x, (home + top) / 2 + 2, f.t("홈", "home"), anchor="start")


def peek(f):
    """Three fingers pull the right neighbour partway in; the move map at the bottom follows.

    Released short of the threshold, the cell springs back to where it was.
    """
    f.width, f.height = 120, 96
    f.rect(10, 10, 100, 64, "f-line", 7)
    f.rect(15, 15, 66, 54, "f-fill", 2)
    f.rect(85, 15, 20, 54, "f-accent-fill", 2)
    f.path("M100 26 h-18 M100 40 h-22 M100 54 h-18", "f-trail")
    for cx, cy in ((78, 26), (74, 40), (78, 54)):
        f.finger(cx, cy)
    mw, mh, mg = 6, 4, 1
    mx, my = 60 - (3 * mw + 2 * mg) / 2, 61 - mh
    for row in range(2):
        for col in range(3):
            f.rect(mx + col * (mw + mg), my + row * (mh + mg) - mh - mg, mw, mh, "f-paper", 0.8)
    f.rect(mx + (mw + mg) * 1.35 - 0.6, my - 0.6, mw + 1.2, mh + 1.2, "f-accent-line", 1)
    f.arrow("M50 81 H72")
    f.text(60, 91, f.t("놓으면 제자리로", "let go: back in place"), "f-note")


def release_projection(f):
    """Three releases against one threshold: the finger's position plus the distance its speed would carry.

    A quick short flick and a slow long drag both open; a slow short one goes back.
    """
    f.width, f.height = 160, 84
    start, end, threshold = 44, 128, 86
    f.line(threshold, 12, threshold, 78, "f-dash")
    f.text(threshold, 9, f.t("문턱", "threshold"), "f-note")
    rows = [
        (f.t("짧게 던지기", "quick flick"), 64, 108, f.t("열림", "opens")),
        (f.t("천천히 멀리", "slow, far"), 98, 112, f.t("열림", "opens")),
        (f.t("천천히 조금", "slow, short"), 56, 68, f.t("제자리", "goes back")),
    ]
    for i, (label, at, lands, result) in enumerate(rows):
        y = 26 + i * 22
        f.text(4, y + 2, label, "f-note", "start")
        f.line(start, y, end, y)
        f.circle(start, y, 1.6, "f-fill")
        f.path(f"M{start + 2} {y} H{at - 4}", "f-trail")
        f.arrow(f"M{at + 4} {y} H{lands}")
        f.finger(at, y, 3.4)
        f.text(end + 4, y + 2, result, "f-text" if lands > threshold else "f-note", "start")


FIGURES = {
    "edge-zones": edge_zones,
    "edge-ladder": edge_ladder,
    "peek": peek,
    "release-projection": release_projection,
}
