# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Joonhoe Kim
"""Input: who owns a touch, how the on-screen keyboard sits and moves windows, the input pad, the
conversion helper."""


def keys(f, x, y, w, h, cols, rows, cls="f-paper"):
    """A plain grid of keys filling the box."""
    pad = 1.1
    kw, kh = (w - pad) / cols, (h - pad) / rows
    for r in range(rows):
        for c in range(cols):
            f.rect(x + pad + c * kw, y + pad + r * kh, kw - pad, kh - pad, cls, 0.6)


def app_finger(f, cx, cy, r=4.2):
    f.circle(cx, cy, r, "f-paper")
    f.circle(cx, cy, r, "f-line")


def touch_owner(f):
    """Two tiles; the top strip, the bottom strip and the lower right zone are the shell's, the border band between tiles is shared."""
    f.rect(8, 4, 104, 64, "f-line", 5)
    f.rect(11, 7, 47.5, 58, "f-fill", 1.5)
    f.rect(61.5, 7, 47.5, 58, "f-fill", 1.5)
    f.rect(58.5, 7, 3, 58, "f-warm-fill", 1)
    f.rect(11, 7, 98, 6, "f-accent-fill", 1.5)
    f.rect(11, 59, 98, 6, "f-accent-fill", 1.5)
    f.rect(103, 34, 6, 23, "f-accent-fill", 1.5)
    f.arrow("M60 63 V52")
    f.arrow("M106 48 H97")
    app_finger(f, 34, 36)
    for cx, cy in ((69, 38), (80, 31), (91, 38)):
        f.finger(cx, cy)
    legend = [
        ("f-accent-fill", f.t("셸", "shell")),
        ("f-fill", f.t("앱", "app")),
        ("f-warm-fill", f.t("경계 띠", "tile border")),
    ]
    x = 10
    for cls, label in legend:
        f.rect(x, 73, 5, 5, cls, 1)
        f.text(x + 7, 77.5, label, "f-note", "start")
        x += 30


def osk_shape(f):
    """Landscape: a split thumb keyboard at both ends. Portrait: a full-width keyboard."""
    f.height = 78
    f.rect(4, 14, 66, 44, "f-line", 4)
    f.rect(7, 17, 60, 22, "f-fill", 1.5)
    for x in (7, 49):
        f.rect(x, 41, 18, 14, "f-accent-fill", 1.5)
        keys(f, x, 41, 18, 14, 4, 3)
    f.rect(80, 4, 36, 58, "f-line", 4)
    f.rect(83, 7, 30, 31, "f-fill", 1.5)
    f.rect(83, 40, 30, 19, "f-accent-fill", 1.5)
    keys(f, 83, 40, 30, 19, 6, 4)
    f.text(37, 71, f.t("가로", "landscape"))
    f.text(98, 71, f.t("세로", "portrait"))


def text_lines(f, x, y, w):
    for i, frac in enumerate((0.8, 0.65, 0.75)):
        f.line(x, y + i * 4, x + w * frac, y + i * 4)


def osk_adjust(f):
    """resize: the window shrinks above the keyboard. pan: the whole view slides up over the keyboard."""
    f.height = 70
    f.rect(6, 14, 52, 38, "f-line", 3)
    f.rect(8.5, 16.5, 47, 17.5, "f-fill", 1.5)
    text_lines(f, 12, 21, 38)
    f.line(30, 27, 30, 31, "f-warm-line")
    f.rect(8.5, 36, 47, 13.5, "f-accent-fill", 1.5)
    keys(f, 8.5, 36, 47, 13.5, 10, 3)
    f.text(32, 63, "resize")

    f.rect(64.5, 16.5, 47, 23, "f-fill", 1.5)
    text_lines(f, 68, 21, 38)
    f.line(86, 27, 86, 31, "f-warm-line")
    f.rect(64.5, 36, 47, 13.5, "f-accent-fill", 1.5)
    keys(f, 64.5, 36, 47, 13.5, 10, 3)
    f.rect(62, 14, 52, 38, "f-line", 3)
    f.rect(64.5, 6.5, 47, 33, "f-trail", 1.5)
    f.arrow("M117 44 V28")
    f.text(88, 63, "pan")


def input_pad(f):
    """The tablet's panel becomes a keyboard and touchpad; the external display shows the desktop and the pointer."""
    f.width = 150
    f.rect(4, 20, 70, 48, "f-line", 4)
    f.rect(7, 23, 64, 3.5, "f-fill", 1)
    for i in range(3):
        f.rect(9 + i * 6, 28.5, 4.5, 3.5, "f-accent-line" if i == 0 else "f-line", 0.8)
    f.rect(64, 28.5, 5, 3.5, "f-line", 0.8)
    f.rect(9, 34, 60, 9, "f-accent-fill", 1.5)
    f.text(39, 40.8, f.t("터치패드", "touchpad"))
    keys(f, 7.5, 44.5, 63, 20.5, 12, 5, "f-fill")

    f.rect(86, 8, 60, 40, "f-line", 3)
    f.rect(89, 11, 27, 34, "f-fill", 1.5)
    f.rect(118, 11, 25, 34, "f-fill", 1.5)
    f.line(116, 48, 116, 56)
    f.line(106, 56, 126, 56)
    f.path("M123 22 V31 L125.3 28.9 L127 32.6 L128.6 31.9 L126.9 28.3 L130 28.1 Z", "f-accent-fill")
    f.path("M123 22 V31 L125.3 28.9 L127 32.6 L128.6 31.9 L126.9 28.3 L130 28.1 Z", "f-accent-line")
    f.arrow("M71 38 Q100 44 119 29")
    f.text(39, 78, f.t("입력판", "input pad"))
    f.text(116, 66, f.t("외부 디스플레이", "external display"))


def ime_processes(f):
    """The compositor and subline-ime joined by pipes; librime inside the helper, mozc_server its child."""
    f.rect(2, 16, 42, 34, "f-line", 4)
    f.text(23, 35.5, f.t("컴포지터", "compositor"))
    f.rect(64, 6, 54, 38, "f-accent-line", 4)
    f.text(91, 16.5, "subline-ime")
    f.rect(70, 23, 42, 15, "f-accent-fill", 2)
    f.text(91, 32.5, "librime")
    f.rect(64, 62, 54, 16, "f-fill", 4)
    f.text(91, 72, "mozc_server")
    f.arrow("M46 30 H61")
    f.arrow("M62 36 H47")
    f.text(54.5, 25, f.t("파이프", "pipes"), "f-note")
    f.arrow("M91 45.5 V60")
    f.text(87, 55, f.t("자식 프로세스", "child process"), "f-note", "end")


FIGURES = {
    "touch-owner": touch_owner,
    "osk-shape": osk_shape,
    "osk-adjust": osk_adjust,
    "input-pad": input_pad,
    "ime-processes": ime_processes,
}
