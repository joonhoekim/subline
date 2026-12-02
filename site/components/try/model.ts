// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
// The shell as /try plays it: a grid of cells, each split into tiles, and the views that look at
// it. The rules are the compositor's, written again; the names are the shell's so a drift is
// easy to find (docs: local/try-design.md).
import shell from "@/data/shell.json";

export type Lang = "ko" | "en";
export type View = "cell" | "overview" | "whole" | "home";
export type Mode = "bsp" | "main";
export type Dir = "left" | "right" | "up" | "down";
export type Panel = "notifications" | "control-center";

export const DEFAULTS = shell.defaults as Record<string, string | number | boolean>;
export const num = (key: string) => Number(DEFAULTS[key]);
export const text = (key: string) => String(DEFAULTS[key]);
export const flag = (key: string) => DEFAULTS[key] === true;

export interface App {
  id: string;
  ko: string;
  en: string;
  hue: number;
}

export const APPS: App[] = [
  { id: "terminal", ko: "터미널", en: "Terminal", hue: 160 },
  { id: "files", ko: "파일", en: "Files", hue: 40 },
  { id: "browser", ko: "브라우저", en: "Browser", hue: 210 },
  { id: "editor", ko: "편집기", en: "Editor", hue: 280 },
  { id: "music", ko: "음악", en: "Music", hue: 340 },
  { id: "notes", ko: "메모", en: "Notes", hue: 90 },
  { id: "mail", ko: "메일", en: "Mail", hue: 190 },
  { id: "settings", ko: "설정", en: "Settings", hue: 0 },
];
export const DOCK = ["terminal", "files", "browser", "settings"];

export type Node = { win: number } | { split: "h" | "v"; ratio: number; a: Node; b: Node };

export interface Cell {
  root: Node | null;
  /** Windows in the order they came: the main tile first in the main mode. */
  order: number[];
  focus: number | null;
  mode: Mode;
  maximized: boolean;
  mainShare: number;
}

export interface Shell {
  rows: number;
  cols: number;
  cells: Cell[];
  apps: Record<number, string>;
  next: number;
  current: number;
  view: View;
  panel: Panel | null;
  dock: boolean;
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

const emptyCell = (): Cell => ({
  root: null,
  order: [],
  focus: null,
  mode: text("tiles.mode") === "main" ? "main" : "bsp",
  maximized: false,
  mainShare: num("tiles.main_share"),
});

export const defaultCell = (s: Pick<Shell, "rows" | "cols">) =>
  Math.floor(s.rows / 2) * s.cols + Math.floor(s.cols / 2);

export function start(): Shell {
  const rows = num("grid.rows");
  const cols = num("grid.columns");
  const s: Shell = {
    rows,
    cols,
    cells: Array.from({ length: rows * cols }, emptyCell),
    apps: {},
    next: 1,
    current: 0,
    view: "cell",
    panel: null,
    dock: false,
  };
  s.current = defaultCell(s);
  return s;
}

const clone = (s: Shell): Shell => structuredClone(s);

function leaves(n: Node | null, out: number[] = []): number[] {
  if (!n) return out;
  if ("win" in n) out.push(n.win);
  else {
    leaves(n.a, out);
    leaves(n.b, out);
  }
  return out;
}

function bspRects(n: Node, r: Rect, out: Map<number, Rect>) {
  if ("win" in n) {
    out.set(n.win, r);
    return;
  }
  if (n.split === "h") {
    const w = r.w * n.ratio;
    bspRects(n.a, { ...r, w }, out);
    bspRects(n.b, { ...r, x: r.x + w, w: r.w - w }, out);
  } else {
    const h = r.h * n.ratio;
    bspRects(n.a, { ...r, h }, out);
    bspRects(n.b, { ...r, y: r.y + h, h: r.h - h }, out);
  }
}

/** Each window's tile in its cell, 0..1 both ways; `aspect` is the cell's width over height. */
export function rects(cell: Cell): Map<number, Rect> {
  const out = new Map<number, Rect>();
  const whole = { x: 0, y: 0, w: 1, h: 1 };
  if (cell.maximized && cell.focus !== null) {
    out.set(cell.focus, whole);
    return out;
  }
  if (cell.mode === "main" && cell.order.length > 1) {
    const [main, ...rest] = cell.order;
    out.set(main, { x: 0, y: 0, w: cell.mainShare, h: 1 });
    rest.forEach((win, i) =>
      out.set(win, { x: cell.mainShare, y: i / rest.length, w: 1 - cell.mainShare, h: 1 / rest.length }),
    );
    return out;
  }
  if (cell.root) bspRects(cell.root, whole, out);
  return out;
}

function insertBsp(n: Node, at: number, win: number, aspect: number, r: Rect): Node {
  if ("win" in n) {
    if (n.win !== at) return n;
    return { split: r.w * aspect >= r.h ? "h" : "v", ratio: 0.5, a: n, b: { win } };
  }
  const [ra, rb] = n.split === "h"
    ? [{ ...r, w: r.w * n.ratio }, { ...r, x: r.x + r.w * n.ratio, w: r.w * (1 - n.ratio) }]
    : [{ ...r, h: r.h * n.ratio }, { ...r, y: r.y + r.h * n.ratio, h: r.h * (1 - n.ratio) }];
  return { ...n, a: insertBsp(n.a, at, win, aspect, ra), b: insertBsp(n.b, at, win, aspect, rb) };
}

function removeBsp(n: Node | null, win: number): Node | null {
  if (!n) return null;
  if ("win" in n) return n.win === win ? null : n;
  const a = removeBsp(n.a, win);
  const b = removeBsp(n.b, win);
  if (!a) return b;
  if (!b) return a;
  return { ...n, a, b };
}

function swapBsp(n: Node | null, x: number, y: number): Node | null {
  if (!n) return null;
  if ("win" in n) return n.win === x ? { win: y } : n.win === y ? { win: x } : n;
  return { ...n, a: swapBsp(n.a, x, y)!, b: swapBsp(n.b, x, y)! };
}

function addTo(cell: Cell, win: number, aspect: number) {
  cell.maximized = false;
  if (!cell.root || cell.focus === null) cell.root = { win };
  else cell.root = insertBsp(cell.root, cell.focus, win, aspect, { x: 0, y: 0, w: 1, h: 1 });
  cell.order.push(win);
  cell.focus = win;
}

function takeFrom(cell: Cell, win: number) {
  cell.root = removeBsp(cell.root, win);
  cell.order = cell.order.filter((w) => w !== win);
  if (cell.focus === win) cell.focus = cell.order.at(-1) ?? null;
  if (cell.order.length < 2) cell.maximized = false;
}

export function open(s0: Shell, app: string, aspect: number): Shell {
  const s = clone(s0);
  const win = s.next++;
  s.apps[win] = app;
  addTo(s.cells[s.current], win, aspect);
  s.view = "cell";
  s.dock = false;
  s.panel = null;
  return s;
}

export function close(s0: Shell, win?: number): Shell {
  const s = clone(s0);
  const cellIndex = win === undefined ? s.current : s.cells.findIndex((c) => c.order.includes(win));
  const cell = s.cells[cellIndex];
  const target = win ?? cell?.focus;
  if (!cell || target === null || target === undefined) return s0;
  takeFrom(cell, target);
  delete s.apps[target];
  return s;
}

export function neighbour(s: Shell, cell: number, dir: Dir): number | null {
  const r = Math.floor(cell / s.cols);
  const c = cell % s.cols;
  const [dr, dc] = { left: [0, -1], right: [0, 1], up: [-1, 0], down: [1, 0] }[dir];
  const nr = r + dr;
  const nc = c + dc;
  if (nr < 0 || nc < 0 || nr >= s.rows || nc >= s.cols) return null;
  return nr * s.cols + nc;
}

/** The tile beside `win` in its cell that way: the one sharing most of that side. */
function besideIn(cell: Cell, win: number, dir: Dir): number | null {
  const all = rects(cell);
  const f = all.get(win);
  if (!f || cell.maximized) return null;
  const eps = 1e-6;
  let best: number | null = null;
  let most = 0;
  for (const [other, r] of all) {
    if (other === win) continue;
    const touches = {
      left: Math.abs(r.x + r.w - f.x) < eps,
      right: Math.abs(f.x + f.w - r.x) < eps,
      up: Math.abs(r.y + r.h - f.y) < eps,
      down: Math.abs(f.y + f.h - r.y) < eps,
    }[dir];
    if (!touches) continue;
    const across = dir === "left" || dir === "right"
      ? Math.min(f.y + f.h, r.y + r.h) - Math.max(f.y, r.y)
      : Math.min(f.x + f.w, r.x + r.w) - Math.max(f.x, r.x);
    if (across > most + eps) {
      most = across;
      best = other;
    }
  }
  return best;
}

/** Through the tiles of the cell, then past its edge into the next cell. */
export function focus(s0: Shell, dir: Dir): Shell {
  const s = clone(s0);
  const cell = s.cells[s.current];
  const beside = cell.focus === null ? null : besideIn(cell, cell.focus, dir);
  if (beside !== null) {
    cell.focus = beside;
    return s;
  }
  const next = neighbour(s, s.current, dir);
  if (next === null) return s0;
  s.current = next;
  return s;
}

/** The cell beside, as a finger or a key that goes by cells. */
export function goCell(s0: Shell, cell: number): Shell {
  if (cell === s0.current && s0.view === "cell") return s0;
  const s = clone(s0);
  s.current = cell;
  s.view = "cell";
  return s;
}

export function carry(s0: Shell, dir: Dir, aspect: number): Shell {
  const s = clone(s0);
  const cell = s.cells[s.current];
  const win = cell.focus;
  if (win === null) return s0;
  const beside = besideIn(cell, win, dir);
  if (beside !== null) {
    cell.root = swapBsp(cell.root, win, beside);
    const i = cell.order.indexOf(win);
    const j = cell.order.indexOf(beside);
    [cell.order[i], cell.order[j]] = [cell.order[j], cell.order[i]];
    return s;
  }
  const next = neighbour(s, s.current, dir);
  if (next === null) return s0;
  takeFrom(cell, win);
  addTo(s.cells[next], win, aspect);
  s.current = next;
  return s;
}

const SHARES = [1 / 3, 1 / 2, 2 / 3];

function share(cell: Cell): { get: number; set: (v: number) => void } | null {
  const win = cell.focus;
  if (win === null || cell.order.length < 2) return null;
  if (cell.mode === "main") {
    const main = cell.order[0] === win;
    return {
      get: main ? cell.mainShare : 1 - cell.mainShare,
      set: (v) => (cell.mainShare = main ? v : 1 - v),
    };
  }
  const parent = (n: Node): Extract<Node, { split: unknown }> | null => {
    if ("win" in n) return null;
    if (("win" in n.a && n.a.win === win) || ("win" in n.b && n.b.win === win)) return n;
    return parent(n.a) ?? parent(n.b);
  };
  const p = cell.root && parent(cell.root);
  if (!p) return null;
  const first = "win" in p.a && p.a.win === win;
  return {
    get: first ? p.ratio : 1 - p.ratio,
    set: (v) => (p.ratio = first ? v : 1 - v),
  };
}

export function resize(s0: Shell, how: "cycle" | "grow" | "shrink"): Shell {
  const s = clone(s0);
  const sh = share(s.cells[s.current]);
  if (!sh) return s0;
  const now = sh.get;
  if (how === "cycle") {
    const i = SHARES.findIndex((v) => v > now + 1e-6);
    sh.set(SHARES[i === -1 ? 0 : i]);
  } else {
    sh.set(Math.min(5 / 6, Math.max(1 / 6, now + (how === "grow" ? 1 / 6 : -1 / 6))));
  }
  return s;
}

export function maximize(s0: Shell): Shell {
  const s = clone(s0);
  const cell = s.cells[s.current];
  if (cell.focus === null) return s0;
  cell.maximized = !cell.maximized;
  return s;
}

/** The other way of splitting, its tiles laid out afresh. */
export function cycleMode(s0: Shell, aspect: number): Shell {
  const s = clone(s0);
  const cell = s.cells[s.current];
  cell.mode = cell.mode === "bsp" ? "main" : "bsp";
  cell.maximized = false;
  if (cell.mode === "bsp") {
    const focused = cell.focus;
    const order = cell.order;
    cell.root = null;
    cell.order = [];
    cell.focus = null;
    for (const win of order) addTo(cell, win, aspect);
    cell.focus = focused;
  }
  return s;
}

export function setView(s0: Shell, view: View): Shell {
  if (s0.view === view && !s0.panel && !s0.dock) return s0;
  return { ...s0, view, panel: null, dock: false };
}

/** Out one level: the whole grid to the overview, the overview to the cell, home to the cell. */
export function back(s0: Shell): Shell {
  if (s0.panel) return { ...s0, panel: null };
  if (s0.dock) return { ...s0, dock: false };
  const to: Record<View, View> = { whole: "overview", overview: "cell", home: "cell", cell: "cell" };
  return setView(s0, to[s0.view]);
}

export function focusWindow(s0: Shell, win: number): Shell {
  const s = clone(s0);
  const at = s.cells.findIndex((c) => c.order.includes(win));
  if (at < 0) return s0;
  s.current = at;
  s.cells[at].focus = win;
  s.view = "cell";
  return s;
}

export const focused = (s: Shell) => s.cells[s.current].focus;
export const windowCount = (s: Shell) => s.cells.reduce((n, c) => n + c.order.length, 0);
export const appOf = (s: Shell, win: number) => APPS.find((a) => a.id === s.apps[win]) ?? APPS[0];

// ---------- what the tour reads ----------

export interface Facts {
  view: "cell" | "home" | "overview";
  whole: boolean;
  panel: Panel | null;
  windows: number;
  focused: number | null;
  cell: number;
  isDefault: boolean;
  width: string | null;
  maximized: boolean;
  mode: Mode;
  place: number | null;
}

export function facts(s: Shell): Facts {
  const cell = s.cells[s.current];
  const sh = share(structuredClone(cell));
  const win = cell.focus;
  return {
    view: s.view === "whole" ? "overview" : s.view,
    whole: s.view === "whole",
    panel: s.panel,
    windows: windowCount(s),
    focused: win,
    cell: s.current,
    isDefault: s.current === defaultCell(s),
    width: sh ? sh.get.toFixed(3) : null,
    maximized: cell.maximized,
    mode: cell.mode,
    place: win === null ? null : s.cells.findIndex((c) => c.order.includes(win)),
  };
}

/** A `done` condition of steps.toml, or null for one the page cannot tell. */
export function condition(text: string): ((then: Facts, now: Facts) => boolean) | null {
  switch (text) {
    case "view:home":
    case "view:overview":
    case "view:cell": {
      const v = text.slice(5);
      return (_, n) => n.view === v;
    }
    case "view:!home":
    case "view:!overview":
    case "view:!cell": {
      const v = text.slice(6);
      return (_, n) => n.view !== v;
    }
    case "whole":
      return (_, n) => n.whole;
    case "panel:notifications":
    case "panel:control-center": {
      const p = text.slice(6);
      return (_, n) => n.panel === p;
    }
    case "default":
      return (_, n) => n.isDefault;
    case "more:windows":
      return (t, n) => n.windows > t.windows;
    case "fewer:windows":
      return (t, n) => n.windows < t.windows;
    case "changed:focused":
      return (t, n) => n.focused !== null && n.focused !== t.focused;
    case "changed:cell":
      return (t, n) => n.cell !== t.cell;
    case "changed:width":
      return (t, n) => n.focused === t.focused && n.width !== t.width;
    case "changed:maximized":
      return (t, n) => n.maximized !== t.maximized;
    case "changed:mode":
      return (t, n) => n.cell === t.cell && n.mode !== t.mode;
    case "changed:place":
      return (t, n) => n.focused !== null && n.focused === t.focused && n.place !== t.place;
    default:
      return null;
  }
}
