// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import shell from "@/data/shell.json";

// The shell, drawn plain, playing what a tapped label names. Zones, keys, the grid and the spring
// come from data/shell.json; the motions are scripted here, not the shell's own code. What a
// motion leaves stays, as on the device, until something closes it or "Start over".

const DEFAULTS = shell.defaults as Record<string, unknown>;
const num = (k: string) => Number(DEFAULTS[k]);
const ACTIONS = shell.actions as Record<string, { ko: string; en: string }>;
const label = (action: string) => ACTIONS[action]?.en ?? action;
const BINDINGS = shell.bindings as [string, string][];
const KEY_NAME: Record<string, string> = { Mod: "Super", Return: "Enter", grave: "`", Equal: "=", Minus: "-" };
const keyName = (combo: string) =>
  combo
    .split("+")
    .map((p) => KEY_NAME[p] ?? p)
    .join("+");

function keyOf(action: string): string | null {
  const found = BINDINGS.find(([, a]) => a === action);
  return found ? keyName(found[0]) : null;
}


// ---------- edges ----------

type Edge = "top" | "bottom" | "left" | "right";
const EDGES: Edge[] = ["top", "bottom", "left", "right"];
const ZONES: Record<Edge, [string, string, string]> = {
  top: ["left", "center", "right"],
  bottom: ["left", "center", "right"],
  left: ["top", "center", "bottom"],
  right: ["top", "center", "bottom"],
};

/** The drawer the page binds for its example: no zone holds one by default. */
const EXAMPLE_DRAWER = { key: "edges.left.center", action: "drawer:files" };

interface Span {
  edge: Edge;
  a: number;
  b: number;
  action: string;
  example: boolean;
}

/** Every edge's zones as bound, neighbours with the same action joined. */
function spans(): Span[] {
  const out: Span[] = [];
  for (const edge of EDGES) {
    const [first, center, last] = ZONES[edge];
    const end = num(`edges.${edge}.${first}_end`);
    const start = num(`edges.${edge}.${last}_start`);
    const zones: [string, number, number][] = [
      [first, 0, end],
      [center, end, start],
      [last, start, 1],
    ];
    for (const [zone, a, b] of zones) {
      const key = `edges.${edge}.${zone}`;
      const example = key === EXAMPLE_DRAWER.key && DEFAULTS[key] === "none";
      const action = example ? EXAMPLE_DRAWER.action : String(DEFAULTS[key]);
      const prev = out[out.length - 1];
      if (prev && prev.edge === edge && prev.action === action && !example && !prev.example) prev.b = b;
      else out.push({ edge, a, b, action, example });
    }
  }
  return out;
}
const SPANS = spans();
const TOP_SPLITS = [num("edges.top.left_end"), num("edges.top.right_start")];

function zoneOf(action: string): { edge: Edge; mid: number } | null {
  const s = SPANS.find((x) => x.action === action);
  return s ? { edge: s.edge, mid: (s.a + s.b) / 2 } : null;
}

const SHORT: Record<string, string> = {
  "toggle-keyboard": "Keyboard",
  [EXAMPLE_DRAWER.action]: "Drawer: Files",
  none: "free",
};
const zoneName = (action: string) => SHORT[action] ?? label(action);

// ---------- what the screen shows ----------

const ROWS = num("grid.rows");
const COLS = num("grid.columns");
const OMEGA = num("gesture.spring_omega");
const OVERVIEW_ZOOM = num("overview.zoom");
/** Not animated: which app the third tile is. */
const SNAP = new Set<string>(["third"]);
/** The shares cycle-split steps the focused tile through, as the layout crate has them. */
const SHARES = [1 / 3, 1 / 2, 2 / 3];
const MAP_ON = DEFAULTS["moves.map"] === true;
/** Longer than the shell's moves.map_ms: someone seeing the grid for the first time reads the map. */
const MAP_MS = 700;

const KEYS = ["cx", "cy", "zoom", "dock", "home", "notif", "control", "osk", "aw", "bh", "drawer", "grid", "sent", "third"] as const;
type Key = (typeof KEYS)[number];
type Vars = Record<Key, number>;
/** What a new scene closes; the grids and their windows stay. */
const PASSING: Key[] = ["zoom", "dock", "home", "notif", "control", "osk", "drawer"];

const HOME_CELL = Math.floor(ROWS / 2) * COLS + Math.floor(COLS / 2);
const BASE: Vars = {
  cx: HOME_CELL % COLS,
  cy: Math.floor(HOME_CELL / COLS),
  zoom: 0,
  dock: 0,
  home: 0,
  notif: 0,
  control: 0,
  osk: 0,
  aw: 0.5,
  bh: 1,
  drawer: 0,
  grid: 0,
  sent: 0,
  third: 0,
};

const APPS: Record<string, { name: string; hue: number }> = {
  browser: { name: "Browser", hue: 200 },
  notes: { name: "Notes", hue: 42 },
  files: { name: "Files", hue: 150 },
  terminal: { name: "Terminal", hue: 260 },
  mail: { name: "Mail", hue: 10 },
  calendar: { name: "Calendar", hue: 330 },
  music: { name: "Music", hue: 290 },
  photos: { name: "Photos", hue: 95 },
  maps: { name: "Maps", hue: 120 },
  chat: { name: "Chat", hue: 180 },
  docs: { name: "Docs", hue: 220 },
  settings: { name: "Settings", hue: 30 },
};
/** Each grid's cells, windows side by side. Grid 1's middle cell is drawn from the variables. */
const GRIDS: string[][][] = [
  [["mail", "calendar"], ["music"], ["photos", "files"], ["terminal"], [], ["maps"], ["chat", "docs"], [], ["settings"]],
  [[], ["docs"], [], ["photos"], ["chat"], [], [], ["music", "maps"], []],
];
const DOCK = ["browser", "notes", "files", "terminal", "music", "settings"];
const OPENED = DOCK.indexOf("files");

interface Geo {
  Wd: number;
  Hd: number;
  T: number;
  W: number;
  H: number;
  g: number;
  gw: number;
  gh: number;
  whole: number;
  dockH: number;
  kh: number;
  dgap: number;
  dw: number;
}

function geometry(Wd: number, Hd: number): Geo {
  const T = Math.max(18, Math.min(28, Hd * 0.05));
  const W = Math.max(1, Wd);
  const H = Math.max(1, Hd - T);
  const g = 0.04 * Math.min(W, H);
  const gw = COLS * W + (COLS - 1) * g;
  const gh = ROWS * H + (ROWS - 1) * g;
  const whole = Math.min(W / gw, H / gh) * 0.92;
  // On a narrow screen the dock's icons share the width.
  const dockH = Math.min(Math.max(40, Math.min(68, H * 0.13)), (W - 24) / (DOCK.length * 0.92 + 0.3));
  const dgap = 8;
  const dw = Math.min(W - 2 * dgap, Math.max(0.5 * W, 260));
  // Landscape takes the split thumb keyboard, lower than the full-width one of portrait.
  return { Wd, Hd, T, W, H, g, gw, gh, whole, dockH, kh: (W >= H ? 0.3 : 0.38) * H, dgap, dw };
}

const clamp = (x: number, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

/** The camera: the cell view at zoom 0, the overview at 1, the whole grid at 2. */
function camera(G: Geo, v: Vars) {
  const lo = Math.log(OVERVIEW_ZOOM);
  const lnz = v.zoom <= 1 ? v.zoom * lo : lerp(lo, Math.log(G.whole), v.zoom - 1);
  const t = clamp(v.zoom - 1);
  return {
    s: Math.exp(lnz),
    x: lerp(v.cx * (G.W + G.g) + G.W / 2, G.gw / 2, t),
    y: lerp(v.cy * (G.H + G.g) + G.H / 2, G.gh / 2, t),
  };
}

type Pt = [number, number];

/** A point of the world on the device, in pixels. */
function onDevice(G: Geo, v: Vars, wx: number, wy: number): Pt {
  const cam = camera(G, v);
  return [(wx - cam.x) * cam.s + G.W / 2, (wy - cam.y) * cam.s + G.H / 2 + G.T];
}

function cellOnDevice(G: Geo, v: Vars, i: number): Pt {
  const c = i % COLS;
  const r = Math.floor(i / COLS);
  const [x, y] = onDevice(G, v, c * (G.W + G.g) + G.W / 2, r * (G.H + G.g) + G.H / 2);
  return [x / G.Wd, y / G.Hd];
}

/** The top bar's left group: the home circle, then each grid's number and small grid. */
function barLeft(G: Geo) {
  const h = G.T;
  const r = Math.max(4.5, h * 0.24);
  const sq = Math.max(3, Math.min(7, (h - 10 - 2 * (ROWS - 1)) / ROWS));
  const mapW = COLS * sq + 2 * (COLS - 1);
  let x = 10 + 2 * r + 10;
  const grids = GRIDS.map(() => {
    const tag = { x, w: 13 };
    x += 13 + 4;
    const map = { x, w: mapW };
    x += mapW + 12;
    return { tag, map };
  });
  return { r, circle: { x: 10 + r, y: h / 2 }, sq, grids };
}

/** Grid 1's middle cell: Browser, Notes beside it, Files under Notes once opened. */
function middleCell(v: Vars) {
  const notes = 1 - v.sent;
  const files = 1 - v.bh;
  const aw = files > 0.01 ? v.aw : lerp(1, v.aw, notes);
  const bh = files > 0.01 ? lerp(0, v.bh, notes) : 1;
  return { aw, bh, files };
}

/** The seam beside Browser, across the cell's long side, from share `a` to `b`. */
function seam(G: Geo, a: number, b: number): [Pt, Pt] {
  if (G.W >= G.H) {
    return [
      [a, 0.3],
      [b, 0.3],
    ];
  }
  const y = (f: number) => (G.T + f * G.H) / G.Hd;
  return [
    [0.3, y(a)],
    [0.3, y(b)],
  ];
}

// ---------- scripts ----------

type At = Pt | ((G: Geo, v: Vars) => Pt);
type Step =
  | { kind: "drag"; from: Pt; to: Pt; ms: number; set: Partial<Vars>; fingers: number }
  | { kind: "lift"; ms: number; set: Partial<Vars> }
  | { kind: "tap"; at: At; ms: number; set: Partial<Vars> }
  | { kind: "keys"; text: string; ms: number; set: Partial<Vars> };

const drag = (from: Pt, to: Pt, ms: number, set: Partial<Vars>, fingers = 1): Step => ({
  kind: "drag",
  from,
  to,
  ms,
  set,
  fingers,
});
const lift = (set: Partial<Vars>, ms = 450): Step => ({ kind: "lift", ms, set });
const tap = (at: At, set: Partial<Vars>, ms = 650): Step => ({ kind: "tap", at, ms, set });
const keys = (text: string, set: Partial<Vars>, ms = 1100): Step => ({ kind: "keys", text, ms, set });

type Side = "u" | "d" | "l" | "r";

interface Spot {
  id: string;
  label: string;
  /** The arrow, or one point for a tap, in fractions of the device. */
  arrow: (G: Geo, v: Vars) => [Pt, Pt];
  fingers?: number;
  /** Where the label sits: past the arrow's tip, behind its tail, or a side of a tap. */
  pill?: "tip" | "tail" | Side;
  caption: string;
  steps: (G: Geo, v: Vars) => Step[];
  when?: (v: Vars) => boolean;
}

interface Scene {
  id: string;
  name: string;
  title: string;
  text: string;
  /** What the keys do here, each a button on the page: a browser cannot take Super. */
  keys: Press[];
  zones?: "top" | "all";
  /** It plays on grid 1's middle cell, which a new visit to it starts from. */
  middle?: boolean;
  spots: Spot[];
}

/** An arrow from the edge zone bound to `action`, `depth` of the device inward. */
function fromEdge(action: string, depth: number, shift = 0): [Pt, Pt] {
  const z = zoneOf(action);
  if (!z) return [
    [0.5, 0.5],
    [0.5, 0.5],
  ];
  const a = z.mid + shift;
  switch (z.edge) {
    case "top":
      return [
        [a, 0.02],
        [a, 0.02 + depth],
      ];
    case "bottom":
      return [
        [a, 0.985],
        [a, 0.985 - depth],
      ];
    case "left":
      return [
        [0.012, a],
        [0.012 + depth, a],
      ];
    case "right":
      return [
        [0.988, a],
        [0.988 - depth, a],
      ];
  }
}
const fixed = (arrow: [Pt, Pt]) => () => arrow;
const point = (p: Pt) => (): [Pt, Pt] => [p, p];
const px = (G: Geo, x: number, y: number): Pt => [x / G.Wd, y / G.Hd];

function swipe(id: string, dx: number, dy: number, text: string): Spot {
  const c: Pt = [0.5 + dx * 0.27, 0.53 + dy * 0.26];
  const tip: Pt = [c[0] - dx * 0.2, c[1] - dy * 0.2];
  const mid: Pt = [c[0] - dx * 0.32, c[1] - dy * 0.32];
  return {
    id,
    label: text,
    arrow: fixed([c, tip]),
    fingers: 3,
    pill: "tail",
    caption:
      "Three fingers pull the next cell in, one to one. Let go past halfway, or flick, and it settles; at the grid's end it only stretches and springs back.",
    steps: (_G, v) => {
      const cx = v.cx + dx;
      const cy = v.cy + dy;
      if (cx < 0 || cx >= COLS || cy < 0 || cy >= ROWS) {
        return [drag(c, mid, 600, { cx: v.cx + dx * 0.12, cy: v.cy + dy * 0.12 }, 3), lift({ cx: v.cx, cy: v.cy })];
      }
      return [drag(c, mid, 650, { cx: v.cx + dx * 0.45, cy: v.cy + dy * 0.45 }, 3), lift({ cx, cy }, 500)];
    },
  };
}

const topLeft = fromEdge("overview", 0.17, -0.06);
const topLeftFar = fromEdge("overview", 0.36, 0.06);
const bottom = fromEdge("home", 0.14);
const bottomFar = fromEdge("home", 0.4, 0.14);
const dockIcon = (G: Geo): Pt => {
  const step = G.dockH * 0.92;
  return px(G, G.W / 2 + (OPENED - (DOCK.length - 1) / 2) * step, G.T + G.H - 10 - G.dockH / 2);
};
const gridTag = (G: Geo, g: number): Pt => {
  const t = barLeft(G).grids[g].tag;
  return px(G, t.x + t.w / 2, G.T / 2);
};
const circle = (G: Geo): Pt => {
  const c = barLeft(G).circle;
  return px(G, c.x, c.y);
};
const hideButton = (G: Geo): Pt => px(G, G.dgap + G.dw - 22, G.T + G.dgap + 16);
const dockMiddle = (G: Geo): Pt => px(G, G.W * 0.5, G.T + G.H - 10 - G.dockH * 0.5);
const inMiddle = (v: Vars) => v.grid < 0.5 && v.cx === BASE.cx && v.cy === BASE.cy;

interface Press {
  action: string;
  text: string;
  label: string;
  set: (v: Vars) => Partial<Vars> | null;
  note?: string;
}
const press = (action: string, what: string, set: Press["set"], note?: string): Press => ({
  action,
  text: keyOf(action) ?? action,
  label: what,
  set,
  note,
});

const calm = (v: Vars) => PASSING.every((k) => v[k] < 0.5);

const SCENES: Scene[] = [
  {
    id: "cells",
    name: "Cells",
    title: "A grid of screens",
    text: `The screen is one cell of a ${ROWS}×${COLS} grid. Each cell keeps its own windows; you move between cells, not between windows piled on top of each other.`,
    keys: [],
    spots: [
      swipe("left", 1, 0, "Swipe left"),
      swipe("right", -1, 0, "Swipe right"),
      swipe("up", 0, 1, "Swipe up"),
      swipe("down", 0, -1, "Swipe down"),
    ],
  },
  {
    id: "zoom",
    name: "Step back",
    title: "See every cell at once",
    text: "Pull down from the top-left and the cell steps back into the overview; pull further and the whole grid fits. The zoom follows the finger; let go and it settles on the nearer stage.",
    keys: [
      press("overview", label("overview"), (v) => ({ zoom: v.zoom < 0.5 ? 1 : v.zoom < 1.5 ? 2 : 0 })),
      press("overview-whole", label("overview-whole"), (v) => ({ zoom: v.zoom > 1.5 ? 0 : 2 })),
    ],
    zones: "top",
    spots: [
      {
        id: "overview",
        label: label("overview"),
        arrow: fixed(topLeft),
        caption: "Pull down a little: the overview, with the cells around this one.",
        steps: () => [drag(topLeft[0], topLeft[1], 650, { zoom: 1 }), lift({ zoom: 1 })],
      },
      {
        id: "whole",
        label: label("overview-whole"),
        arrow: fixed(topLeftFar),
        caption: "Pull all the way: the whole grid.",
        steps: () => [
          drag(topLeftFar[0], [topLeftFar[0][0], 0.2], 450, { zoom: 1 }),
          drag([topLeftFar[0][0], 0.2], topLeftFar[1], 450, { zoom: 2 }),
          lift({ zoom: 2 }),
        ],
      },
    ],
  },
  {
    id: "tiles",
    name: "Tiles",
    middle: true,
    title: "Windows split the cell",
    text: "Tiles never overlap. A new window splits the window you are in, and you drag the seam to share the space. The other cells stay exactly as they were.",
    keys: [
      press("terminal", label("terminal"), (v) => (inMiddle(v) && v.bh > 0.99 && v.sent < 0.5 ? { bh: 0.5, third: 1 } : null)),
      press("cycle-split", label("cycle-split"), (v) => {
        if (!inMiddle(v)) return null;
        const next = (share: number) => SHARES.find((x) => x > share + 1e-6) ?? SHARES[0];
        // The focused tile is the one opened last: the third under Notes, else Notes beside Browser.
        if (v.bh < 0.99) return { bh: 1 - next(1 - v.bh) };
        return v.sent < 0.5 ? { aw: 1 - next(1 - v.aw) } : null;
      }),
    ],
    spots: [
      {
        id: "open",
        label: "Open an app",
        arrow: fixed(bottom),
        caption: "Open an app from the dock: it takes half of the focused window.",
        when: (v) => v.bh > 0.99 && v.sent < 0.5 && inMiddle(v),
        steps: () => [
          drag(bottom[0], bottom[1], 380, { dock: 1 }),
          lift({ dock: 1 }, 300),
          tap(dockIcon, { dock: 0, bh: 0.5, third: 0 }),
        ],
      },
      {
        id: "seam",
        label: "Drag the seam",
        arrow: (G, v) => seam(G, v.aw, v.aw < 0.6 ? 2 / 3 : 1 / 2),
        caption: "Drag the seam between two tiles: both follow the finger.",
        when: (v) => (v.sent < 0.5 || v.bh < 0.99) && inMiddle(v),
        steps: (G, v) => {
          const to = v.aw < 0.6 ? 2 / 3 : 1 / 2;
          return [drag(...seam(G, v.aw, to), 750, { aw: to }), lift({ aw: to })];
        },
      },
    ],
  },
  {
    id: "grids",
    name: "Grids",
    middle: true,
    title: "More than one grid",
    text: "A display can hold several grids, one shown at a time. The top bar draws each one small beside its number; tap a number, or press Super and the number.",
    keys: [
      press("grid:1", "Grid 1", (v) => (v.grid > 0.5 ? { grid: 0 } : null)),
      press("grid:2", "Grid 2", (v) => (v.grid < 0.5 ? { grid: 1 } : null)),
      press(
        "send-to-grid:2",
        "Send Notes to grid 2",
        (v) => (inMiddle(v) && v.sent < 0.5 && v.bh > 0.99 ? { sent: 1 } : null),
        "The focused window goes to grid 2 and you stay here, ready to send another. Settings can make you follow it.",
      ),
    ],
    spots: [
      {
        id: "grid2",
        label: "Grid 2",
        arrow: (G) => [gridTag(G, 1), gridTag(G, 1)],
        pill: "d",
        caption: "Tap 2 in the top bar: grid 2 comes forward, and grid 1 waits as it was.",
        when: (v) => v.grid < 0.5,
        steps: (G) => [tap(gridTag(G, 1), { grid: 1 })],
      },
      {
        id: "grid1",
        label: "Grid 1",
        arrow: (G) => [gridTag(G, 0), gridTag(G, 0)],
        pill: "d",
        caption: "Tap 1: back to grid 1, as you left it.",
        when: (v) => v.grid > 0.5,
        steps: (G) => [tap(gridTag(G, 0), { grid: 0 })],
      },
    ],
  },
  {
    id: "home",
    name: "Dock & home",
    title: "As far as you pull",
    text: "One swipe from the bottom edge has stages: a short pull shows the dock, a long one opens home. Where you let go decides. The circle at the top-left also opens home.",
    keys: [
      press("toggle-dock", label("toggle-dock"), (v) => ({ dock: v.dock > 0.5 ? 0 : 1, home: 0 })),
      press("home", label("home"), (v) => ({ home: v.home > 0.5 ? 0 : 1, dock: 0 })),
    ],
    spots: [
      {
        id: "dock",
        label: "Dock",
        arrow: fixed(bottom),
        caption: "A short swipe up: the dock.",
        steps: () => [drag(bottom[0], bottom[1], 450, { dock: 1 }), lift({ dock: 1 })],
      },
      {
        id: "home",
        label: label("home"),
        arrow: fixed(bottomFar),
        caption: "Keep going: home opens over the dock, where you start something new.",
        steps: () => [
          drag(bottomFar[0], [bottomFar[0][0], 0.84], 380, { dock: 1 }),
          drag([bottomFar[0][0], 0.84], bottomFar[1], 480, { dock: 0, home: 1 }),
          lift({ home: 1, dock: 0 }),
        ],
      },
      {
        id: "circle",
        label: "The circle",
        arrow: (G) => [circle(G), circle(G)],
        pill: "r",
        caption: "The circle at the top-left: home, and tap it again to go back.",
        steps: (G) => [tap(circle(G), { home: 1 })],
      },
    ],
  },
  {
    id: "edges",
    name: "Edges",
    title: "Twelve places to start",
    text: "Each of the four edges has three zones, and each zone can hold its own action. A free zone can hold a drawer: an app kept outside the grid that slides out over your work and back.",
    keys: [
      press("notifications", label("notifications"), (v) => ({ notif: v.notif > 0.5 ? 0 : 1, control: 0 })),
      press("control-center", label("control-center"), (v) => ({ control: v.control > 0.5 ? 0 : 1, notif: 0 })),
      press("toggle-drawer", "Drawer", (v) => ({ drawer: v.drawer > 0.5 ? 0 : 1 })),
    ],
    zones: "all",
    spots: [
      {
        id: "notifications",
        label: label("notifications"),
        arrow: fixed(fromEdge("notifications", 0.3)),
        caption: "Top center: the notification center.",
        steps: () => [drag(...fromEdge("notifications", 0.3), 550, { notif: 1 }), lift({ notif: 1 })],
      },
      {
        id: "control",
        label: label("control-center"),
        arrow: fixed(fromEdge("control-center", 0.2)),
        caption: "Top-right: the control center.",
        steps: () => [drag(...fromEdge("control-center", 0.2), 550, { control: 1 }), lift({ control: 1 })],
      },
      {
        id: "osk",
        label: "Keyboard",
        arrow: fixed(fromEdge("toggle-keyboard", 0.16)),
        caption:
          "Swipe in from the lower right: the keyboard follows the thumb in from the side, and the windows make room.",
        steps: () => [drag(...fromEdge("toggle-keyboard", 0.16), 550, { osk: 1 }), lift({ osk: 1 })],
      },
      {
        id: "drawer",
        label: "Drawer",
        arrow: fixed(fromEdge(EXAMPLE_DRAWER.action, 0.2)),
        caption:
          "No zone holds a drawer by default; here the middle of the left edge holds one with Files. Swipe in and Files slides out over your tiles, which stay as they were.",
        steps: () => [drag(...fromEdge(EXAMPLE_DRAWER.action, 0.2), 550, { drawer: 1 }), lift({ drawer: 1 })],
      },
    ],
  },
];

/** What closes whatever is open; shown instead of the scene's own labels until it is closed. */
const CLOSERS: Spot[] = [
  {
    id: "close-home",
    label: "Tap the circle",
    arrow: (G) => [circle(G), circle(G)],
    pill: "r",
    caption: "Tap the circle again to go back.",
    when: (v) => v.home > 0.5,
    steps: (G) => [tap(circle(G), { home: 0 })],
  },
  {
    id: "close-zoom",
    label: "Tap a cell",
    arrow: (G, v) => {
      const p = cellOnDevice(G, v, Math.round(v.cy) * COLS + Math.round(v.cx));
      return [p, p];
    },
    pill: "d",
    caption: "Tap any cell to go there.",
    when: (v) => v.zoom > 0.5 && v.home < 0.5,
    steps: (_G, v) => [tap((g, w) => cellOnDevice(g, w, Math.round(v.cy) * COLS + Math.round(v.cx)), { zoom: 0 })],
  },
  {
    id: "close-dock",
    label: "Swipe down",
    arrow: (G) => [dockMiddle(G), px(G, G.W * 0.5, G.Hd - 4)],
    pill: "tail",
    caption: "Swipe the dock down, or touch anywhere else, and it goes back the way it came.",
    when: (v) => v.dock > 0.5,
    steps: (G) => [drag(dockMiddle(G), px(G, G.W * 0.5, G.Hd - 4), 400, { dock: 0.4 }), lift({ dock: 0 })],
  },
  {
    id: "close-panel",
    label: "Tap outside",
    arrow: point([0.3, 0.75]),
    pill: "d",
    caption: "Touch outside the panel and it closes.",
    when: (v) => v.notif > 0.5 || v.control > 0.5,
    steps: () => [tap([0.3, 0.75], { notif: 0, control: 0 })],
  },
  {
    id: "close-osk",
    label: "Swipe right",
    arrow: fixed([
      [0.72, 0.8],
      [0.97, 0.8],
    ]),
    pill: "tail",
    caption: "Push the keyboard back into the right edge, or swipe it down.",
    when: (v) => v.osk > 0.5,
    steps: () => [drag([0.72, 0.8], [0.97, 0.8], 500, { osk: 0.3 }), lift({ osk: 0 })],
  },
  {
    id: "close-drawer",
    label: "Hide",
    arrow: (G) => [hideButton(G), hideButton(G)],
    pill: "d",
    caption:
      "A drawer closes only when told: hide it from its bar. Hidden, the app keeps running and comes back as it was.",
    when: (v) => v.drawer > 0.5,
    steps: (G) => [tap(hideButton(G), { drawer: 0 })],
  },
];

/** The label's box beside a point, kept inside the device. Its size is estimated from the text. */
function pillAt(G: Geo, x: number, y: number, dir: Side, text: string): CSSProperties {
  const w = text.length * 7.4 + 28;
  const h = 30;
  let left = dir === "l" ? x - 14 - w : dir === "r" ? x + 14 : x - w / 2;
  let top = dir === "u" ? y - 12 - h : dir === "d" ? y + 12 : y - h / 2;
  if (left < 6 || left + w > G.Wd - 6) {
    left = Math.min(Math.max(x - w / 2, 6), G.Wd - 6 - w);
    if (dir === "l" || dir === "r") top = y - 16 - h;
  }
  top = Math.min(Math.max(top, G.T + 4), G.Hd - 6 - h);
  return { left, top, minWidth: w };
}

// ---------- the player ----------

interface Play {
  spot: Spot;
  shown: Spot[];
  steps: Step[];
  i: number;
  t: number;
  from: Vars;
  tapped: boolean;
  at: Pt | null;
}
interface Finger {
  x: number;
  y: number;
  n: number;
  dx: number;
  dy: number;
  alpha: number;
  ring: number;
}

const ease = (p: number) => (p < 0.5 ? 2 * p * p : 1 - (-2 * p + 2) ** 2 / 2);

function shownFor(scene: Scene, v: Vars): Spot[] {
  if (!calm(v)) return CLOSERS.filter((s) => s.when?.(v));
  return scene.spots.filter((s) => s.when?.(v) ?? true);
}

export default function Show({ full = false }: { full?: boolean }) {
  const [sceneAt, setSceneAt] = useState(0);
  const [caption, setCaption] = useState<string | null>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [, setFrame] = useState(0);
  const device = useRef<HTMLDivElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const visible = useRef(true);

  const sim = useRef({
    cur: { ...BASE } as Vars,
    vel: Object.fromEntries(KEYS.map((k) => [k, 0])) as Vars,
    target: { ...BASE } as Vars,
    play: null as Play | null,
    finger: null as Finger | null,
    keys: null as { text: string; alpha: number; down: boolean } | null,
    /** The move map: how much it shows, whether it is up, and since when the screen rests. */
    map: { alpha: 0, up: false, rest: null as number | null },
    /** Nothing moves: the frame loop stops drawing until something does. */
    idle: false,
  });

  const scene = SCENES[sceneAt];
  const G = geometry(size.w, size.h);
  const geo = useRef(G);
  const sceneRef = useRef(scene);
  useEffect(() => {
    geo.current = G;
    sceneRef.current = scene;
  });

  useEffect(() => {
    const el = device.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const io = new IntersectionObserver(([e]) => {
      visible.current = e.isIntersecting;
    });
    io.observe(el);
    return () => io.disconnect();
  }, []);

  const start = useCallback((spot: Spot) => {
    const s = sim.current;
    if (s.play) return;
    s.play = {
      spot,
      shown: shownFor(sceneRef.current, s.target),
      steps: spot.steps(geo.current, { ...s.target }),
      i: 0,
      t: 0,
      from: { ...s.cur },
      tapped: false,
      at: null,
    };
    setCaption(spot.caption);
  }, []);

  const pressKey = (k: Press) => {
    const set = k.set(sim.current.target);
    if (!set) return;
    start({
      id: `key:${k.action}`,
      label: k.label,
      arrow: () => [
        [0, 0],
        [0, 0],
      ],
      caption: k.note ?? `${k.text}: ${k.label}.`,
      steps: () => [keys(k.text, set, 800)],
    });
  };

  const focusInside = useRef(false);
  useEffect(() => {
    if (focusInside.current && document.activeElement === document.body) {
      device.current?.querySelector<HTMLElement>(".show-spot")?.focus();
    }
  });

  const quiet = () => {
    const s = sim.current;
    s.play = null;
    s.finger = null;
    s.keys = null;
    setCaption(null);
  };

  const choose = (i: number) => {
    quiet();
    const s = sim.current;
    for (const k of PASSING) s.target[k] = 0;
    if (SCENES[i].middle) {
      for (const k of ["cx", "cy", "grid"] as Key[]) {
        s.cur[k] = s.target[k] = BASE[k];
        s.vel[k] = 0;
      }
      s.map = { alpha: 0, up: false, rest: null };
    }
    setSceneAt(i);
  };

  const startOver = () => {
    quiet();
    sim.current.target = { ...BASE };
  };

  /** A touch on the screen itself, outside the labels: what the shell would do with it. */
  const touchScreen = (e: React.MouseEvent) => {
    const s = sim.current;
    if (s.play) return;
    const what = (e.target as HTMLElement).closest<HTMLElement>("[data-tap]")?.dataset.tap ?? "";
    const t = s.target;
    const [kind, arg] = what.split(":");
    if (kind === "circle") {
      t.home = t.home > 0.5 ? 0 : 1;
      t.dock = 0;
    } else if (kind === "map" || kind === "tag") {
      const g = Number(arg);
      if (g !== Math.round(t.grid)) t.grid = g;
      else if (kind === "tag") t.zoom = 2;
      else t.zoom = t.zoom > 0.5 ? 0 : 1;
      t.home = 0;
    } else if (kind === "cell" && t.zoom > 0.5) {
      const i = Number(arg);
      t.cx = i % COLS;
      t.cy = Math.floor(i / COLS);
      t.zoom = 0;
    } else if (t.dock > 0.5 || t.notif > 0.5 || t.control > 0.5) {
      t.dock = t.notif = t.control = 0;
    } else return;
    setCaption(null);
  };

  useEffect(() => {
    let raf = 0;
    let last = performance.now();
    const tick = (now: number) => {
      raf = requestAnimationFrame(tick);
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      if (!visible.current || dt <= 0) return;
      const G = geo.current;
      const s = sim.current;
      const held = new Set<Key>();
      const p = s.play;
      if (p) {
        const step = p.steps[p.i];
        p.t += dt * 1000;
        if (step.kind === "drag") {
          const e = ease(clamp(p.t / step.ms));
          for (const k of Object.keys(step.set) as Key[]) {
            const x = lerp(p.from[k], step.set[k]!, e);
            s.vel[k] = (x - s.cur[k]) / dt;
            s.cur[k] = x;
            s.target[k] = x;
            held.add(k);
          }
          const dx = (step.to[0] - step.from[0]) * G.Wd;
          const dy = (step.to[1] - step.from[1]) * G.Hd;
          const len = Math.hypot(dx, dy) || 1;
          s.finger = {
            x: lerp(step.from[0], step.to[0], e),
            y: lerp(step.from[1], step.to[1], e),
            n: step.fingers,
            dx: dx / len,
            dy: dy / len,
            alpha: clamp(p.t / 120),
            ring: 0,
          };
        } else if (step.kind === "lift") {
          Object.assign(s.target, step.set);
          if (s.finger) s.finger.alpha = clamp(1 - p.t / 200);
        } else if (step.kind === "tap") {
          p.at ??= typeof step.at === "function" ? step.at(G, s.cur) : step.at;
          s.finger = {
            x: p.at[0],
            y: p.at[1],
            n: 1,
            dx: 1,
            dy: 0,
            alpha: clamp(Math.min(p.t / 150, (step.ms - p.t) / 200)),
            ring: clamp((p.t - 150) / 400),
          };
          if (!p.tapped && p.t >= 220) {
            p.tapped = true;
            Object.assign(s.target, step.set);
          }
        } else {
          s.keys = {
            text: step.text,
            alpha: clamp(Math.min(p.t / 150, (step.ms - p.t) / 250)),
            down: p.t > 250 && p.t < 520,
          };
          if (!p.tapped && p.t >= 400) {
            p.tapped = true;
            Object.assign(s.target, step.set);
          }
        }
        if (p.t >= step.ms) {
          p.i += 1;
          p.t = 0;
          p.tapped = false;
          p.at = null;
          p.from = { ...s.cur };
          if (p.i >= p.steps.length) {
            s.play = null;
            s.finger = null;
            s.keys = null;
          }
        }
      }
      for (const k of KEYS) {
        if (held.has(k)) continue;
        if (SNAP.has(k)) {
          s.cur[k] = s.target[k];
          continue;
        }
        const d = s.cur[k] - s.target[k];
        const e = Math.exp(-OMEGA * dt);
        const c = s.vel[k] + OMEGA * d;
        s.cur[k] = s.target[k] + (d + c * dt) * e;
        s.vel[k] = (s.vel[k] - OMEGA * c * dt) * e;
      }
      const moving = s.cur.zoom < 0.3 && (["cx", "cy", "grid"] as Key[]).some(
        (k) => held.has(k) || Math.abs(s.cur[k] - s.target[k]) > 0.002 || Math.abs(s.vel[k]) > 0.02,
      );
      const m = s.map;
      if (moving) {
        m.up = true;
        m.rest = null;
      } else if (m.up) {
        m.rest ??= now;
        if (now - m.rest > MAP_MS) m.up = false;
      }
      m.alpha = clamp(m.alpha + (m.up ? dt / 0.12 : -dt / 0.25));
      const still =
        !s.play &&
        m.alpha === 0 &&
        KEYS.every((k) => Math.abs(s.cur[k] - s.target[k]) < 1e-4 && Math.abs(s.vel[k]) < 1e-3);
      if (still && s.idle) return;
      s.idle = still;
      if (still) for (const k of KEYS) [s.cur[k], s.vel[k]] = [s.target[k], 0];
      setFrame((f) => (f + 1) % 1_000_000);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, []);

  const sm = sim.current;
  const v = sm.cur;
  const cam = camera(G, v);
  const finger = sm.finger;
  const ready = size.w > 0;
  const shown = sm.play ? sm.play.shown : shownFor(scene, sm.target);
  const playing = sm.play?.spot.id ?? null;
  const arrowVars = sm.play ? sm.play.from : sm.target;
  const placed = shown.map((sp) => {
    const [[x0, y0], [x1, y1]] = sp.arrow(G, arrowVars);
    return { sp, x0: x0 * G.Wd, y0: y0 * G.Hd, x1: x1 * G.Wd, y1: y1 * G.Hd };
  });
  const bar = barLeft(G);
  const here = Math.round(v.cy) * COLS + Math.round(v.cx);
  const currentGrid = Math.round(v.grid);
  const outline = clamp(v.zoom);
  /** The windows keep the height the keyboard leaves them. */
  const room = 1 - (v.osk * G.kh) / G.H;
  const mid = middleCell(v);
  const wide = G.W >= G.H;

  const has = (g: number, i: number) =>
    GRIDS[g][i].length > 0 || (g === 0 && i === HOME_CELL) || (g === 1 && i === HOME_CELL && v.sent > 0.5);

  /** A tile in a cell, given as if the cell were wide: a tall cell splits the other way. */
  const box = (key: string, app: string, x: number, y: number, w: number, h: number, alpha = 1) => {
    if (!wide) [x, y, w, h] = [y, x, h, w];
    const gi = 0.012 * Math.min(G.W, G.H);
    return w * G.W > 2 && h * G.H > 2 ? (
      <div
        key={key}
        className="show-win"
        style={{
          left: x * G.W + gi,
          top: y * G.H * room + gi,
          width: w * G.W - 2 * gi,
          height: h * G.H * room - 2 * gi,
          opacity: alpha,
          ["--hue" as string]: APPS[app].hue,
        }}
      >
        <span>{APPS[app].name}</span>
        <i />
        <i />
        <i />
      </div>
    ) : null;
  };

  const tiles = (g: number, cell: number) => {
    if (g === 0 && cell === HOME_CELL) {
      return [
        box("a", "browser", 0, 0, mid.aw, 1),
        v.sent < 0.02 ? box("b", "notes", mid.aw, 0, 1 - mid.aw, mid.bh) : null,
        box("c", v.third > 0.5 ? "terminal" : "files", mid.aw, mid.bh, 1 - mid.aw, 1 - mid.bh, clamp(mid.files * 6)),
      ];
    }
    const apps = [...GRIDS[g][cell]];
    if (g === 1 && cell === HOME_CELL && v.sent > 0.98) apps.push("notes");
    if (!apps.length) {
      return (
        <div className="show-cover" style={{ ["--dock" as string]: `${G.dockH}px` }}>
          <b>Cell {cell + 1}</b>
          <span style={{ gridTemplateColumns: `repeat(${COLS}, 1fr)`, aspectRatio: `${COLS * G.W} / ${ROWS * G.H}` }}>
            {GRIDS[g].map((_, i) => (
              <i key={i} className={i === cell ? "now" : ""} />
            ))}
          </span>
          <small>Swipe up to open home</small>
          <div className="show-cover-dock" style={{ height: G.dockH, gap: G.dockH * 0.2 }}>
            {DOCK.map((a) => (
              <i
                key={a}
                style={{ ["--hue" as string]: APPS[a].hue, width: G.dockH * 0.72, height: G.dockH * 0.72 }}
              />
            ))}
          </div>
        </div>
      );
    }
    return apps.map((a, i) => box(a, a, i / apps.length, 0, 1 / apps.length, 1));
  };

  /** What a cell holds, for the maps. */
  const holds = (g: number, i: number): string[] => {
    if (g === 0 && i === HOME_CELL) {
      return ["browser", ...(v.sent < 0.5 ? ["notes"] : []), ...(v.bh < 0.99 ? [v.third > 0.5 ? "terminal" : "files"] : [])];
    }
    return [...GRIDS[g][i], ...(g === 1 && i === HOME_CELL && v.sent > 0.5 ? ["notes"] : [])];
  };

  /** The shell's move map: the grid's number and its cells, the lit one where the screen is. */
  const moveMap = () => {
    const k = clamp(Math.min(G.W, G.H) / 700, 0.55, 1);
    const cw = 34 * k;
    const ch = Math.max(4, cw / (G.W / G.H));
    const gap = 5 * k;
    const pad = 14 * k;
    const numW = 26 * k;
    const mapW = COLS * cw + (COLS - 1) * gap;
    const mapH = ROWS * ch + (ROWS - 1) * gap;
    const w = 2 * pad + numW + 8 * k + mapW;
    const h = 2 * pad + Math.max(mapH, 30 * k);
    const left = (G.W - w) / 2;
    const top = G.T + 0.82 * G.H - h;
    const x0 = pad + numW + 8 * k;
    const y0 = (h - mapH) / 2;
    const lx = clamp(v.cx, 0, COLS - 1);
    const ly = clamp(v.cy, 0, ROWS - 1);
    return (
      <div
        className="show-movemap"
        style={{ left, top, width: w, height: h, opacity: sm.map.alpha, borderRadius: 14 * k }}
        aria-hidden="true"
      >
        <b style={{ left: pad, width: numW, fontSize: 22 * k }}>{currentGrid + 1}</b>
        {GRIDS[currentGrid].map((_, i) => (
          <span
            key={i}
            style={{
              left: x0 + (i % COLS) * (cw + gap),
              top: y0 + Math.floor(i / COLS) * (ch + gap),
              width: cw,
              height: ch,
              gap: Math.max(1, k * 1.5),
              flexDirection: wide ? "row" : "column",
            }}
          >
            {holds(currentGrid, i).map((a) => (
              <i key={a} />
            ))}
          </span>
        ))}
        <em
          style={{
            left: x0 + lx * (cw + gap) - 2,
            top: y0 + ly * (ch + gap) - 2,
            width: cw + 4,
            height: ch + 4,
          }}
        />
      </div>
    );
  };

  /** Notes on its way to grid 2's small grid in the top bar. */
  const flying = ((): CSSProperties | null => {
    if (v.sent < 0.02 || v.sent > 0.98) return null;
    const ox = (HOME_CELL % COLS) * (G.W + G.g);
    const oy = Math.floor(HOME_CELL / COLS) * (G.H + G.g);
    const along = (v.aw + 1) / 2;
    const [x0, y0] = onDevice(G, v, ox + (wide ? along : 0.5) * G.W, oy + (wide ? 0.5 : along) * G.H);
    const m = bar.grids[1].map;
    const e = ease(clamp(v.sent));
    const w = (wide ? 1 - v.aw : 1) * G.W * cam.s;
    const h = (wide ? 1 : 1 - v.aw) * G.H * cam.s;
    return {
      left: lerp(x0, m.x + m.w / 2, e) - w / 2,
      top: lerp(y0, G.T / 2, e) - h / 2,
      width: w,
      height: h,
      transform: `scale(${lerp(1, 0.03, e)})`,
      opacity: 1 - e * e,
    };
  })();

  return (
    <div ref={root} className={`show${full ? " full" : ""}`}>
      <div className="show-scenes" role="group" aria-label="Scenes">
        {SCENES.map((sc, i) => (
          <button
            key={sc.id}
            aria-pressed={i === sceneAt}
            className={i === sceneAt ? "on" : ""}
            onClick={() => choose(i)}
          >
            <b>{i + 1}</b> {sc.name}
          </button>
        ))}
        {full ? (
          <Link className="show-out" href="/">
            subline
          </Link>
        ) : (
          <Link className="show-out" href="/demo" target="_blank" rel="noopener">
            Open large ↗
          </Link>
        )}
      </div>

      <div
        ref={device}
        className="show-device"
        data-playing={playing ?? undefined}
        onFocus={() => (focusInside.current = true)}
        onBlur={(e) => {
          if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) focusInside.current = false;
        }}
        onClick={touchScreen}
      >
        {ready && (
          <>
            <div className="show-screen" style={{ top: G.T, height: G.H }} aria-hidden="true">
              {GRIDS.map((cells, g) => {
                const near = 1 - Math.abs(v.grid - g);
                if (near <= 0.001) return null;
                return (
                  <div
                    key={g}
                    className="show-layer"
                    style={{
                      opacity: clamp(near),
                      transform: `scale(${lerp(g === 0 ? 1.06 : 0.94, 1, clamp(near))})`,
                      zIndex: g === currentGrid ? 1 : 0,
                    }}
                  >
                    <div
                      className="show-world"
                      style={{
                        width: G.gw,
                        height: G.gh,
                        transform: `translate(${G.W / 2 - cam.x * cam.s}px, ${G.H / 2 - cam.y * cam.s}px) scale(${cam.s})`,
                      }}
                    >
                      {cells.map((_, i) => (
                        <div
                          key={i}
                          data-tap={`cell:${i}`}
                          className={`show-cell${i === here ? " here" : ""}`}
                          style={{
                            left: (i % COLS) * (G.W + G.g),
                            top: Math.floor(i / COLS) * (G.H + G.g),
                            width: G.W,
                            height: G.H,
                            outlineWidth: 2 / cam.s,
                            outlineColor: `rgb(255 255 255 / ${0.14 * outline})`,
                          }}
                        >
                          {tiles(g, i)}
                        </div>
                      ))}
                    </div>
                  </div>
                );
              })}

              <div
                className="show-drawer"
                style={{
                  left: G.dgap,
                  top: G.dgap,
                  width: G.dw,
                  height: G.H - 2 * G.dgap - v.osk * G.kh,
                  transform: `translateX(${-(1 - v.drawer) * (G.dw + G.dgap + 24)}px)`,
                  ["--hue" as string]: APPS.files.hue,
                }}
              >
                <div className="show-drawer-bar">
                  <i className="dim">×</i>
                  <span>Files</span>
                  <i>⤓</i>
                  <i>□</i>
                  <i>–</i>
                </div>
                <div className="show-drawer-body">
                  <i />
                  <i />
                  <i />
                  <i />
                </div>
              </div>

              <div className="show-home" style={{ opacity: v.home, transform: `scale(${1.06 - 0.06 * v.home})` }}>
                <div className="show-search">Find an app</div>
                <div className="show-apps">
                  {Object.entries(APPS).map(([k, a]) => (
                    <div key={k} style={{ ["--hue" as string]: a.hue }}>
                      <i />
                      <span>{a.name}</span>
                    </div>
                  ))}
                </div>
              </div>

              <div
                className="show-dock"
                style={{
                  height: G.dockH,
                  gap: G.dockH * 0.2,
                  transform: `translate(-50%, ${(1 - Math.max(v.dock, v.home)) * (G.dockH + 24)}px)`,
                }}
              >
                {DOCK.map((a) => (
                  <i
                    key={a}
                    style={{ ["--hue" as string]: APPS[a].hue, width: G.dockH * 0.72, height: G.dockH * 0.72 }}
                  />
                ))}
              </div>

              <div className="show-panel notif" style={{ transform: `translate(-50%, ${-(1 - v.notif) * 105}%)` }}>
                <b>{label("notifications")}</b>
                <div className="show-note">
                  <i style={{ ["--hue" as string]: APPS.mail.hue }} />
                  <span>
                    <b>Mail</b> Two new messages
                  </span>
                </div>
                <div className="show-note">
                  <i style={{ ["--hue" as string]: APPS.calendar.hue }} />
                  <span>
                    <b>Calendar</b> Review at 3:00
                  </span>
                </div>
              </div>

              <div className="show-panel control" style={{ transform: `translateY(${-(1 - v.control) * 105}%)` }}>
                <div className="show-tiles">
                  {["Wi-Fi", "Bluetooth", "Rotate", "Dark", "Keyboard", "Awake"].map((t, i) => (
                    <span key={t} className={i < 2 || i === 3 ? "on" : ""}>
                      {t}
                    </span>
                  ))}
                </div>
                <div className="show-slider">
                  <i style={{ width: "62%" }} />
                </div>
                <div className="show-slider">
                  <i style={{ width: "40%" }} />
                </div>
              </div>

              <div
                className={`show-osk${wide ? " split" : ""}`}
                style={{ height: G.kh, transform: `translateX(${(1 - v.osk) * 105}%)` }}
              >
                {(wide
                  ? [
                      ["qwert", "asdfg", "zxcv"],
                      ["yuiop", "hjkl", "bnm"],
                    ]
                  : [["qwertyuiop", "asdfghjkl", "zxcvbnm"]]
                ).map((rows, h) => (
                  <div key={h} className="show-osk-half">
                    {rows.map((row) => (
                      <div key={row}>
                        {row.split("").map((c) => (
                          <span key={c}>{c}</span>
                        ))}
                      </div>
                    ))}
                    <div>
                      <span className="space" />
                    </div>
                  </div>
                ))}
              </div>
            </div>

            <div className="show-bar" style={{ height: G.T }} aria-hidden="true">
              <span
                className={`show-circle${v.home > 0.5 ? " on" : ""}`}
                data-tap="circle"
                style={{ left: bar.circle.x - bar.r, width: bar.r * 2, height: bar.r * 2 }}
              />
              {bar.grids.map(({ tag, map }, g) => (
                <span key={g}>
                  <span
                    className={`show-tag${g === currentGrid ? " on" : ""}`}
                    data-tap={`tag:${g}`}
                    style={{ left: tag.x, width: tag.w }}
                  >
                    {g + 1}
                  </span>
                  <span
                    className="show-map"
                    data-tap={`map:${g}`}
                    style={{
                      left: map.x,
                      gridTemplateColumns: `repeat(${COLS}, ${bar.sq}px)`,
                      gridAutoRows: `${bar.sq}px`,
                    }}
                  >
                    {GRIDS[g].map((_, i) => (
                      <i key={i} className={g === currentGrid && i === here ? "now" : has(g, i) ? "full" : ""} />
                    ))}
                  </span>
                </span>
              ))}
              <span className="show-clock">9:41</span>
            </div>

            {scene.zones === "top" && (
              <div className="show-ticks" style={{ height: G.T }}>
                {TOP_SPLITS.map((x) => (
                  <i key={x} style={{ left: `${x * 100}%` }} />
                ))}
              </div>
            )}

            {scene.zones === "all" &&
              SPANS.map((z) => {
                const horizontal = z.edge === "top" || z.edge === "bottom";
                const a = `${z.a * 100}%`;
                const len = `${(z.b - z.a) * 100}%`;
                const middle = `${((z.a + z.b) / 2) * 100}%`;
                const stripe: CSSProperties = horizontal
                  ? { left: a, width: len, [z.edge]: 0 }
                  : { top: a, height: len, [z.edge]: 0 };
                const name: CSSProperties = horizontal
                  ? { left: middle, [z.edge]: z.edge === "top" ? G.T + 4 : 10 }
                  : { top: middle, [z.edge]: 10 };
                const cls = `${z.edge}${z.action === "none" ? " free" : ""}${z.example ? " example" : ""}`;
                return (
                  <span key={`${z.edge}-${z.a}`} aria-hidden="true">
                    <i className={`show-zone ${cls}`} style={stripe} />
                    <em className={`show-zone-name ${cls}`} style={{ ...name, opacity: calm(v) ? 1 : 0.25 }}>
                      {zoneName(z.action)}
                    </em>
                  </span>
                );
              })}

            {flying && (
              <div className="show-win show-flying" aria-hidden="true" style={{ ...flying, ["--hue" as string]: APPS.notes.hue }}>
                <span>{APPS.notes.name}</span>
              </div>
            )}

            {MAP_ON && sm.map.alpha > 0.01 && moveMap()}

            <i
              className="show-handle"
              aria-hidden="true"
              style={{ opacity: clamp(1 - 3 * Math.max(v.dock, v.home, v.zoom, v.osk)) }}
            />
            <i
              className="show-osk-hint"
              aria-hidden="true"
              style={{
                top: `${(zoneOf("toggle-keyboard")?.mid ?? 0.83) * 100}%`,
                opacity: clamp(1 - 3 * Math.max(v.osk, v.zoom)),
              }}
            />

            <svg className="show-arrows" viewBox={`0 0 ${G.Wd} ${G.Hd}`} aria-hidden="true">
              <defs>
                <marker
                  id="show-head"
                  viewBox="0 0 10 10"
                  refX="7"
                  refY="5"
                  markerWidth="5"
                  markerHeight="5"
                  orient="auto"
                >
                  <path d="M0 0 L10 5 L0 10 z" fill="currentColor" />
                </marker>
              </defs>
              {placed.map(({ sp, x0, y0, x1, y1 }) => {
                const dx = x1 - x0;
                const dy = y1 - y0;
                const len = Math.hypot(dx, dy);
                const cls = playing === sp.id ? "on" : playing ? "dim" : "";
                if (len < 1) {
                  return (
                    <g key={sp.id} className={cls}>
                      <circle className="ring" cx={x0} cy={y0} r={13} />
                    </g>
                  );
                }
                const nx = -dy / len;
                const ny = dx / len;
                const n = sp.fingers ?? 1;
                return (
                  <g key={sp.id} className={cls}>
                    <line x1={x0} y1={y0} x2={x1} y2={y1} markerEnd="url(#show-head)" />
                    {Array.from({ length: n }, (_, i) => (
                      <circle
                        key={i}
                        cx={x0 + nx * (i - (n - 1) / 2) * 16}
                        cy={y0 + ny * (i - (n - 1) / 2) * 16}
                        r={5}
                      />
                    ))}
                  </g>
                );
              })}
            </svg>

            {placed.map(({ sp, x0, y0, x1, y1 }) => {
              const dx = x1 - x0;
              const dy = y1 - y0;
              const side = sp.pill ?? "tip";
              let dir: Side;
              let p: Pt;
              if (side === "tip" || side === "tail") {
                const out = side === "tail" ? -1 : 1;
                p = side === "tail" ? [x0, y0] : [x1, y1];
                dir = Math.abs(dx) > Math.abs(dy) ? (dx * out > 0 ? "r" : "l") : dy * out > 0 ? "d" : "u";
              } else {
                p = [x0, y0];
                dir = side;
              }
              return (
                <button
                  key={sp.id}
                  className={`show-spot${playing === sp.id ? " on" : ""}`}
                  style={pillAt(G, p[0], p[1], dir, sp.label)}
                  aria-label={`${sp.label}: ${sp.caption}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    start(sp);
                  }}
                >
                  {sp.label}
                </button>
              );
            })}

            {sm.keys && (
              <div className={`show-press${sm.keys.down ? " down" : ""}`} aria-hidden="true" style={{ opacity: sm.keys.alpha }}>
                {sm.keys.text.split("+").map((k) => (
                  <kbd key={k}>{k}</kbd>
                ))}
              </div>
            )}

            {finger &&
              Array.from({ length: finger.n }, (_, i) => {
                const off = (i - (finger.n - 1) / 2) * 34;
                return (
                  <span
                    key={i}
                    className="show-finger"
                    aria-hidden="true"
                    style={{
                      left: finger.x * G.Wd - finger.dy * off,
                      top: finger.y * G.Hd + finger.dx * off,
                      opacity: finger.alpha,
                    }}
                  >
                    {finger.ring > 0 && finger.ring < 1 && (
                      <b style={{ transform: `scale(${1 + finger.ring * 1.6})`, opacity: 1 - finger.ring }} />
                    )}
                  </span>
                );
              })}
          </>
        )}
      </div>

      <div className="show-foot">
        <div className="show-caption">
          <h3>{scene.title}</h3>
          <p aria-live="polite">{caption ?? scene.text}</p>
          <p className="show-keys">
            <span>Tap a label on the screen, or a key here.</span>
            {scene.keys.map((k) => (
              <button
                key={k.action}
                className="show-key"
                disabled={!!sm.play || k.set(sm.target) === null}
                onClick={() => pressKey(k)}
              >
                <kbd>{k.text}</kbd> {k.label}
              </button>
            ))}
            <button className="show-again" onClick={startOver}>
              ↺ Start over
            </button>
          </p>
        </div>
      </div>
    </div>
  );
}
