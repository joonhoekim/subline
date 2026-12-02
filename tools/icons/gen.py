#!/usr/bin/env python3
"""Writes the subline app icons as SVG beside this file: a 12x12 dot grid, one red and one blue dot each.
subline's own is also the website's icon (site/app/icon.svg).

Each map is 12x12: '#' on, '+' dim, '.' off, 'R' red, 'B' blue.
Given a subline-terminal checkout, also copies its icon into that repo's tools/.

    tools/icons/gen.py [path/to/subline-terminal]
"""
import shutil
import sys
from pathlib import Path

ON, RED, BLUE = "#ffffff", "#ff453a", "#3d8bff"
GLOW = 0.22
GLOW_ACCENT = min(1.0, GLOW * 1.6)
R, R_HALO = 3.1, 4.9

MAPS = {
    "subline": [
        "............",
        "............",
        "............",
        "....###R....",
        ".++.####.++.",
        ".++.####.++.",
        ".++.####.++.",
        "............",
        "............",
        ".B#########.",
        "............",
        "............",
    ],
    "io.github.joonhoekim.SublineTerminal": [
        "............",
        "............",
        "..........R.",
        ".#..........",
        "..#.........",
        "...#........",
        "..#.........",
        ".#..........",
        "............",
        ".....####B..",
        "............",
        "............",
    ],
    "io.github.joonhoekim.SublineSettings": [
        "............",
        "............",
        ".......#....",
        ".++++++R+++.",
        ".......#....",
        "...#........",
        ".++B+++++++.",
        "...#........",
        ".....#......",
        ".#####+++++.",
        ".....#......",
        "............",
    ],
}

KIND = {"#": "on", "+": "dim", "R": "red", "B": "blue"}


def num(v):
    return f"{v:.2f}".rstrip("0").rstrip(".")


def dot(x, y, r):
    cx, cy = 17.25 + 8.5 * x, 17.25 + 8.5 * y
    return f"M{num(cx - r)} {num(cy)}a{num(r)} {num(r)} 0 1 0 {num(2 * r)} 0a{num(r)} {num(r)} 0 1 0 {num(-2 * r)} 0"


def icon(rows):
    paths = {k: [] for k in ("off", "dim", "on", "red", "blue", "onHalo", "redHalo", "blueHalo")}
    for y, row in enumerate(rows):
        for x, c in enumerate(row):
            k = KIND.get(c, "off")
            paths[k].append(dot(x, y, R))
            if k in ("on", "red", "blue"):
                paths[k + "Halo"].append(dot(x, y, R_HALO))
    layers = [
        ("off", f'fill="#ffffff" fill-opacity="0.1"'),
        ("dim", f'fill="#f0f0f0" fill-opacity="0.38"'),
        ("onHalo", f'fill="{ON}" fill-opacity="{num(GLOW)}"'),
        ("redHalo", f'fill="{RED}" fill-opacity="{num(GLOW_ACCENT)}"'),
        ("blueHalo", f'fill="{BLUE}" fill-opacity="{num(GLOW_ACCENT)}"'),
        ("on", f'fill="{ON}"'),
        ("red", f'fill="{RED}"'),
        ("blue", f'fill="{BLUE}"'),
    ]
    out = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">',
        '<rect x="4" y="4" width="120" height="120" rx="28" fill="#000000" stroke="#ffffff" stroke-opacity="0.16" stroke-width="2"/>',
    ]
    out += [f'<path {attrs} d="{"".join(paths[k])}"/>' for k, attrs in layers if paths[k]]
    out.append("</svg>")
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    here = Path(__file__).parent
    for name, rows in MAPS.items():
        assert len(rows) == 12 and all(len(r) == 12 for r in rows), name
        (here / f"{name}.svg").write_text(icon(rows))
        print(here / f"{name}.svg")
    site_icon = here.parent.parent / "site" / "app" / "icon.svg"
    shutil.copy(here / "subline.svg", site_icon)
    print(site_icon)
    if len(sys.argv) > 1:
        dest = Path(sys.argv[1]) / "tools"
        shutil.copy(here / "io.github.joonhoekim.SublineTerminal.svg", dest)
        print(dest / "io.github.joonhoekim.SublineTerminal.svg")
