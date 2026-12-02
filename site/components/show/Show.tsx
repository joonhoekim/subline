// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState } from "react";
import shell from "@/data/shell.json";

// The shell, drawn plain, playing what a hovered or tapped arrow names. Zones, keys, the grid and the
// spring come from data/shell.json; the motions are scripted here, not the shell's own code.

const DEFAULTS = shell.defaults as Record<string, unknown>;
const num = (k: string) => Number(DEFAULTS[k]);
const ACTIONS = shell.actions as Record<string, { ko: string; en: string }>;
const label = (action: string) => ACTIONS[action]?.en ?? action;
const BINDINGS = shell.bindings as [string, string][];
const KEY_NAME: Record<string, string> = { Mod: "Super", Return: "Enter", grave: "`", Equal: "=", Minus: "-" };

function keyOf(action: string): string | null {
  const found = BINDINGS.find(([, a]) => a === action);
  return found ? found[0].split("+").map((p) => KEY_NAME[p] ?? p).join("+") : null;
}

type Edge = "top" | "bottom" | "left" | "right";
const ZONES: Record<Edge, [string, string, string]> = {
  top: ["left", "center", "right"],
  bottom: ["left", "center", "right"],
  left: ["top", "center", "bottom"],
  right: ["top", "center", "bottom"],
};

/** The span along its edge (0..1) of the zones bound to `action`. */
function zoneOf(action: string): { edge: Edge; mid: number } | null {
  for (const edge of Object.keys(ZONES) as Edge[]) {
    const [first, center, last] = ZONES[edge];
    const end = num(`edges.${edge}.${first}_end`);
    const start = num(`edges.${edge}.${last}_start`);
    const spans: [string, number, number][] = [
      [first, 0, end],
      [center, end, start],
      [last, start, 1],
    ];
    const hit = spans.filter(([z]) => DEFAULTS[`edges.${edge}.${z}`] === action);
    if (hit.length) return { edge, mid: (hit[0][1] + hit[hit.length - 1][2]) / 2 };
  }
  return null;
}

/** The splits along the top edge, for the zone ticks. */
const TOP_SPLITS = [num("edges.top.left_end"), num("edges.top.right_start")];

const ROWS = num("grid.rows");
const COLS = num("grid.columns");
const OMEGA = num("gesture.spring_omega");
const OVERVIEW_ZOOM = num("overview.zoom");

// ---------- what the screen shows ----------

const KEYS = ["cx", "cy", "zoom", "dock", "home", "notif", "control", "osk", "aw", "bh"] as const;
type Key = (typeof KEYS)[number];
type Vars = Record<Key, number>;

const HOME_CELL = { cx: Math.floor(COLS / 2), cy: Math.floor(ROWS / 2) };
const BASE: Vars = { ...HOME_CELL, zoom: 0, dock: 0, home: 0, notif: 0, control: 0, osk: 0, aw: 0.5, bh: 1 };

interface Win {
  name: string;
  hue: number;
}
const APPS: Record<string, Win> = {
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
/** The other cells' windows, side by side. The home cell is drawn from the variables. */
const CELLS: string[][] = [
  ["mail", "calendar"],
  ["music"],
  ["photos", "files"],
  ["terminal"],
  [],
  ["maps"],
  ["chat", "docs"],
  [],
  ["settings"],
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
}

function geometry(Wd: number, Hd: number): Geo {
  const T = Math.max(16, Math.min(26, Hd * 0.045));
  const W = Wd;
  const H = Math.max(1, Hd - T);
  const g = 0.04 * Math.min(W, H);
  const gw = COLS * W + (COLS - 1) * g;
  const gh = ROWS * H + (ROWS - 1) * g;
  const whole = Math.min(W / gw, H / gh) * 0.92;
  const dockH = Math.max(40, Math.min(68, H * 0.13));
  return { Wd, Hd, T, W, H, g, gw, gh, whole, dockH };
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

/** A cell's centre on the device, as fractions, with the camera at `v`. */
function cellOnDevice(G: Geo, v: Vars, c: number, r: number): Pt {
  const cam = camera(G, v);
  const x = (c * (G.W + G.g) + G.W / 2 - cam.x) * cam.s + G.W / 2;
  const y = (r * (G.H + G.g) + G.H / 2 - cam.y) * cam.s + G.H / 2 + G.T;
  return [x / G.Wd, y / G.Hd];
}

// ---------- scripts ----------

type Pt = [number, number];
type Step =
  | { kind: "drag"; from: Pt; to: Pt; ms: number; set: Partial<Vars>; fingers: number }
  | { kind: "lift"; ms: number; set: Partial<Vars> }
  | { kind: "tap"; at: (G: Geo, v: Vars) => Pt; ms: number; set: Partial<Vars> }
  | { kind: "wait"; ms: number };

const drag = (from: Pt, to: Pt, ms: number, set: Partial<Vars>, fingers = 1): Step => ({
  kind: "drag",
  from,
  to,
  ms,
  set,
  fingers,
});
const lift = (set: Partial<Vars>, ms = 450): Step => ({ kind: "lift", ms, set });
const tap = (at: (G: Geo, v: Vars) => Pt, set: Partial<Vars>, ms = 650): Step => ({ kind: "tap", at, ms, set });
const wait = (ms: number): Step => ({ kind: "wait", ms });

interface Spot {
  id: string;
  label: string;
  arrow: [Pt, Pt];
  fingers?: number;
  /** Where the label sits: past the arrow's tip, or behind its tail. */
  pill?: "tip" | "tail";
  caption: string;
  steps: Step[];
}

interface Scene {
  id: string;
  name: string;
  title: string;
  text: string;
  init?: Partial<Vars>;
  keys: string[];
  ticks?: boolean;
  spots: Spot[];
}

/** An arrow from an edge zone bound to `action`, `depth` of the device inward. */
function fromEdge(action: string, depth: number, shift = 0): [Pt, Pt] {
  const z = zoneOf(action);
  if (!z) return [[0.5, 0.5], [0.5, 0.5]];
  const a = z.mid + shift;
  switch (z.edge) {
    case "top":
      return [[a, 0.035], [a, 0.035 + depth]];
    case "bottom":
      return [[a, 0.985], [a, 0.985 - depth]];
    case "left":
      return [[0.012, a], [0.012 + depth, a]];
    case "right":
      return [[0.988, a], [0.988 - depth, a]];
  }
}

function swipe(id: string, dx: number, dy: number, text: string): Spot {
  const c: Pt = [0.5 + dx * 0.27, 0.53 + dy * 0.26];
  const tip: Pt = [c[0] - dx * 0.2, c[1] - dy * 0.2];
  const mid: Pt = [c[0] - dx * 0.32, c[1] - dy * 0.32];
  return {
    id,
    label: text,
    arrow: [c, tip],
    fingers: 3,
    pill: "tail",
    caption:
      "Three fingers pull the next cell in, one to one. Let go past halfway, or flick, and it settles; let go early and it springs back.",
    steps: [
      drag(c, mid, 650, { cx: BASE.cx + dx * 0.45, cy: BASE.cy + dy * 0.45 }, 3),
      lift({ cx: BASE.cx + dx, cy: BASE.cy + dy }, 400),
      wait(900),
    ],
  };
}

const topLeft = fromEdge("overview", 0.17, -0.06);
const topLeftFar = fromEdge("overview", 0.36, 0.06);
const bottom = fromEdge("home", 0.14);
const bottomFar = fromEdge("home", 0.4, 0.14);
const dockIcon = (G: Geo): Pt => {
  const step = G.dockH * 0.92;
  const x = G.W / 2 + (OPENED - (DOCK.length - 1) / 2) * step;
  const y = G.T + G.H - 10 - G.dockH / 2;
  return [x / G.Wd, y / G.Hd];
};

const SCENES: Scene[] = [
  {
    id: "cells",
    name: "Cells",
    title: "A grid of screens",
    text: `The screen is one cell of a ${ROWS}×${COLS} grid. Each cell keeps its own windows, and you move between cells, not between windows piled on top of each other.`,
    keys: ["focus-left", "focus-right", "focus-up", "focus-down"],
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
    text: "Pull down from the top-left and the cell steps back into the overview; pull further and the whole grid fits. The zoom follows the finger, so you can stop anywhere.",
    keys: ["overview", "overview-whole"],
    ticks: true,
    spots: [
      {
        id: "overview",
        label: label("overview"),
        arrow: topLeft,
        caption: "Pull down a little: the overview, with the cells around this one.",
        steps: [drag(topLeft[0], topLeft[1], 650, { zoom: 1 }), lift({ zoom: 1 }), wait(1300)],
      },
      {
        id: "whole",
        label: label("overview-whole"),
        arrow: topLeftFar,
        caption: "Pull all the way: the whole grid. Tap a cell to go there.",
        steps: [
          drag(topLeftFar[0], [topLeftFar[0][0], 0.2], 450, { zoom: 1 }),
          drag([topLeftFar[0][0], 0.2], topLeftFar[1], 450, { zoom: 2 }),
          lift({ zoom: 2 }),
          wait(700),
          tap((G, v) => cellOnDevice(G, v, 0, 0), { zoom: 0, cx: 0, cy: 0 }),
          wait(1100),
        ],
      },
    ],
  },
  {
    id: "tiles",
    name: "Tiles",
    title: "Windows split the cell",
    text: "Nothing floats. A new window splits the window you are in, and you drag the seam to share the space. The other cells stay exactly as they were.",
    keys: ["terminal", "cycle-split"],
    spots: [
      {
        id: "open",
        label: "Open an app",
        arrow: bottom,
        caption: "Open an app from the dock: it takes half of the focused window.",
        steps: [
          drag(bottom[0], bottom[1], 380, { dock: 1 }),
          lift({ dock: 1 }, 300),
          tap(dockIcon, { dock: 0, bh: 0.5 }),
          wait(1400),
        ],
      },
      {
        id: "seam",
        label: "Drag the seam",
        arrow: [
          [0.5, 0.55],
          [0.68, 0.55],
        ],
        caption: "Drag the seam between two tiles: both follow the finger.",
        steps: [drag([0.5, 0.55], [0.68, 0.55], 750, { aw: 0.68 }), lift({ aw: 0.68 }), wait(1100)],
      },
    ],
  },
  {
    id: "home",
    name: "Dock & home",
    title: "As far as you pull",
    text: "One swipe from the bottom edge has stages: a short pull shows the dock, a long one opens home. Where you let go decides.",
    keys: ["toggle-dock", "home"],
    spots: [
      {
        id: "dock",
        label: "Dock",
        arrow: bottom,
        caption: "A short swipe up: the dock.",
        steps: [drag(bottom[0], bottom[1], 450, { dock: 1 }), lift({ dock: 1 }), wait(1300)],
      },
      {
        id: "home",
        label: label("home"),
        arrow: bottomFar,
        caption: "Keep going: the dock gives way to home, where you start something new.",
        steps: [
          drag(bottomFar[0], [bottomFar[0][0], 0.84], 380, { dock: 1 }),
          drag([bottomFar[0][0], 0.84], bottomFar[1], 480, { dock: 0, home: 1 }),
          lift({ home: 1, dock: 0 }),
          wait(1400),
        ],
      },
    ],
  },
  {
    id: "top",
    name: "Top edge",
    title: "Three places on one edge",
    text: "The top edge is split into zones, each with its own job: the overview, notifications, the control center. Every zone of every edge can be rebound in Settings.",
    keys: ["overview", "notifications", "control-center"],
    ticks: true,
    spots: [
      {
        id: "overview",
        label: label("overview"),
        arrow: fromEdge("overview", 0.17),
        caption: "Top-left: the overview.",
        steps: [
          drag(...fromEdge("overview", 0.17), 600, { zoom: 1 }),
          lift({ zoom: 1 }),
          wait(1100),
        ],
      },
      {
        id: "notifications",
        label: label("notifications"),
        arrow: fromEdge("notifications", 0.3),
        caption: "Top centre: the notification center.",
        steps: [drag(...fromEdge("notifications", 0.3), 550, { notif: 1 }), lift({ notif: 1 }), wait(1400)],
      },
      {
        id: "control",
        label: label("control-center"),
        arrow: fromEdge("control-center", 0.2),
        caption: "Top-right: the control center.",
        steps: [drag(...fromEdge("control-center", 0.2), 550, { control: 1 }), lift({ control: 1 }), wait(1400)],
      },
    ],
  },
  {
    id: "keyboard",
    name: "Keyboard",
    title: "Where the thumbs are",
    text: "Frequent actions start where your thumbs reach while both hands hold the device. Swipe in from the lower right edge for the on-screen keyboard.",
    keys: ["toggle-keyboard"],
    spots: [
      {
        id: "osk",
        label: "Keyboard",
        arrow: fromEdge("toggle-keyboard", 0.16),
        caption: "Swipe in from the lower right: the keyboard rises. Push it back right, or swipe it down, to put it away.",
        steps: [
          drag(...fromEdge("toggle-keyboard", 0.16), 550, { osk: 1 }),
          lift({ osk: 1 }),
          wait(1600),
        ],
      },
    ],
  },
];

/** The label's box beside a point, kept inside the device. Its size is estimated from the text. */
function pillAt(G: Geo, x: number, y: number, dir: "u" | "d" | "l" | "r", text: string) {
  const w = text.length * 7.4 + 28;
  const h = 30;
  let left = dir === "l" ? x - 12 - w : dir === "r" ? x + 12 : x - w / 2;
  let top = dir === "u" ? y - 10 - h : dir === "d" ? y + 10 : y - h / 2;
  if (left < 6 || left + w > G.Wd - 6) {
    left = Math.min(Math.max(x - w / 2, 6), G.Wd - 6 - w);
    if (dir === "l" || dir === "r") top = y - 16 - h;
  }
  top = Math.min(Math.max(top, G.T + 4), G.Hd - 6 - h);
  return { left, top, minWidth: w };
}

// ---------- the player ----------

interface Play {
  scene: number;
  spot: string;
  steps: Step[];
  i: number;
  t: number;
  from: Vars;
  tapped: boolean;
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

export default function Show({ full = false }: { full?: boolean }) {
  const [sceneAt, setSceneAt] = useState(0);
  const [caption, setCaption] = useState<string | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [, setFrame] = useState(0);
  const device = useRef<HTMLDivElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const visible = useRef(false);
  const autoplayed = useRef(false);
  const reduced = useRef(false);

  const sim = useRef({
    cur: { ...BASE } as Vars,
    vel: Object.fromEntries(KEYS.map((k) => [k, 0])) as Vars,
    target: { ...BASE } as Vars,
    play: null as Play | null,
    finger: null as Finger | null,
  });

  const scene = SCENES[sceneAt];
  const sceneAtRef = useRef(sceneAt);
  sceneAtRef.current = sceneAt;
  const initOf = (i: number): Vars => ({ ...BASE, ...SCENES[i].init });

  useEffect(() => {
    const el = device.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    reduced.current = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    return () => ro.disconnect();
  }, []);

  const start = useCallback((sceneIndex: number, spot: Spot) => {
    const s = sim.current;
    if (s.play && s.play.spot === spot.id && s.play.scene === sceneIndex) return;
    s.play = { scene: sceneIndex, spot: spot.id, steps: spot.steps, i: 0, t: 0, from: { ...s.cur }, tapped: false };
    setCaption(spot.caption);
    setPlaying(spot.id);
  }, []);

  const choose = useCallback(
    (i: number, auto = true) => {
      const s = sim.current;
      s.play = null;
      s.finger = null;
      s.target = initOf(i);
      setSceneAt(i);
      setCaption(null);
      setPlaying(null);
      if (auto && !reduced.current) {
        window.setTimeout(() => {
          if (!sim.current.play) start(i, SCENES[i].spots[0]);
        }, 450);
      }
    },
    [start],
  );

  // The first scene plays once by itself when it comes into view.
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const io = new IntersectionObserver(([e]) => {
      visible.current = e.isIntersecting;
      if (e.isIntersecting && !autoplayed.current && !reduced.current) {
        autoplayed.current = true;
        window.setTimeout(() => {
          if (!sim.current.play) start(0, SCENES[0].spots[0]);
        }, 700);
      }
    });
    io.observe(el);
    return () => io.disconnect();
  }, [start]);

  const G = geometry(size.w, size.h);

  useEffect(() => {
    let raf = 0;
    let last = performance.now();
    const tick = (now: number) => {
      raf = requestAnimationFrame(tick);
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      if (!visible.current || dt <= 0) return;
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
          const dx = step.to[0] - step.from[0];
          const dy = step.to[1] - step.from[1];
          const len = Math.hypot(dx * G.Wd, dy * G.Hd) || 1;
          s.finger = {
            x: lerp(step.from[0], step.to[0], e),
            y: lerp(step.from[1], step.to[1], e),
            n: step.fingers,
            dx: (dx * G.Wd) / len,
            dy: (dy * G.Hd) / len,
            alpha: clamp(p.t / 120),
            ring: 0,
          };
        } else if (step.kind === "lift") {
          Object.assign(s.target, step.set);
          if (s.finger) s.finger.alpha = clamp(1 - p.t / 200);
        } else if (step.kind === "tap") {
          const [x, y] = step.at(G, s.cur);
          s.finger = { x, y, n: 1, dx: 1, dy: 0, alpha: clamp(Math.min(p.t / 150, (step.ms - p.t) / 200)), ring: clamp((p.t - 150) / 400) };
          if (!p.tapped && p.t >= 220) {
            p.tapped = true;
            Object.assign(s.target, step.set);
          }
        } else if (s.finger) {
          s.finger.alpha = Math.max(0, s.finger.alpha - dt * 5);
        }
        if (p.t >= step.ms) {
          p.i += 1;
          p.t = 0;
          p.tapped = false;
          p.from = { ...s.cur };
          if (p.i >= p.steps.length) {
            s.play = null;
            s.finger = null;
            s.target = initOf(sceneAtRef.current);
            setPlaying(null);
          }
        }
      }
      for (const k of KEYS) {
        if (held.has(k)) continue;
        const d = s.cur[k] - s.target[k];
        const e = Math.exp(-OMEGA * dt);
        const c = s.vel[k] + OMEGA * d;
        s.cur[k] = s.target[k] + (d + c * dt) * e;
        s.vel[k] = (s.vel[k] - OMEGA * c * dt) * e;
      }
      setFrame((f) => (f + 1) % 1_000_000);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [size.w, size.h]);

  const v = sim.current.cur;
  const cam = camera(G, v);
  const finger = sim.current.finger;
  const ready = size.w > 0;

  const tiles = (cell: number) => {
    const gi = 0.012 * Math.min(G.W, G.H);
    const box = (key: string, app: string, x: number, y: number, w: number, h: number, alpha = 1) =>
      w * G.W > 2 && h * G.H > 2 ? (
        <div
          key={key}
          className="show-win"
          style={{
            left: x * G.W + gi,
            top: y * G.H + gi,
            width: w * G.W - 2 * gi,
            height: h * G.H - 2 * gi,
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
    if (cell === HOME_CELL.cy * COLS + HOME_CELL.cx) {
      const fade = (x: number) => clamp(x * 6);
      return [
        box("a", "browser", 0, 0, v.aw, 1),
        box("b", "notes", v.aw, 0, 1 - v.aw, v.bh, fade(1 - v.aw)),
        box("c", "files", v.aw, v.bh, 1 - v.aw, 1 - v.bh, fade(1 - v.bh)),
      ];
    }
    const apps = CELLS[cell] ?? [];
    if (!apps.length) return <div className="show-empty">Empty cell</div>;
    return apps.map((a, i) => box(a, a, i / apps.length, 0, 1 / apps.length, 1));
  };

  const here = Math.round(v.cy) * COLS + Math.round(v.cx);
  const outline = clamp(v.zoom);

  return (
    <div ref={root} className={`show${full ? " full" : ""}`}>
      <div className="show-scenes" role="tablist" aria-label="Scenes">
        {SCENES.map((sc, i) => (
          <button
            key={sc.id}
            role="tab"
            aria-selected={i === sceneAt}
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

      <div ref={device} className="show-device" data-playing={playing ?? undefined}>
        {ready && (
          <>
            <div className="show-screen" style={{ top: G.T, height: G.H }}>
              <div
                className="show-world"
                style={{
                  width: G.gw,
                  height: G.gh,
                  transform: `translate(${G.W / 2 - cam.x * cam.s}px, ${G.H / 2 - cam.y * cam.s}px) scale(${cam.s})`,
                }}
              >
                {Array.from({ length: ROWS * COLS }, (_, i) => (
                  <div
                    key={i}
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
                    {tiles(i)}
                  </div>
                ))}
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
                  transform: `translate(-50%, ${(1 - v.dock) * (G.dockH + 24)}px)`,
                }}
              >
                {DOCK.map((a) => (
                  <i key={a} style={{ ["--hue" as string]: APPS[a].hue, width: G.dockH * 0.72, height: G.dockH * 0.72 }} />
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

              <div className="show-osk" style={{ transform: `translateY(${(1 - v.osk) * 105}%)` }}>
                {["qwertyuiop", "asdfghjkl", "zxcvbnm"].map((row) => (
                  <div key={row}>
                    {row.split("").map((c) => (
                      <span key={c}>{c}</span>
                    ))}
                  </div>
                ))}
                <div>
                  <span className="wide" />
                </div>
              </div>
            </div>

            <div className="show-bar" style={{ height: G.T }}>
              <span className="show-map" aria-hidden="true">
                {Array.from({ length: ROWS * COLS }, (_, i) => (
                  <i key={i} className={i === here ? "on" : ""} />
                ))}
              </span>
              <span>9:41</span>
            </div>

            {scene.ticks && (
              <div className="show-ticks" style={{ height: G.T }}>
                {TOP_SPLITS.map((x) => (
                  <i key={x} style={{ left: `${x * 100}%` }} />
                ))}
              </div>
            )}

            <svg className="show-arrows" viewBox={`0 0 ${G.Wd} ${G.Hd}`} aria-hidden="true">
              <defs>
                <marker id="show-head" viewBox="0 0 10 10" refX="7" refY="5" markerWidth="5" markerHeight="5" orient="auto">
                  <path d="M0 0 L10 5 L0 10 z" fill="currentColor" />
                </marker>
              </defs>
              {scene.spots.map((sp) => {
                const [[x0, y0], [x1, y1]] = sp.arrow;
                const dx = (x1 - x0) * G.Wd;
                const dy = (y1 - y0) * G.Hd;
                const len = Math.hypot(dx, dy) || 1;
                const nx = -dy / len;
                const ny = dx / len;
                const n = sp.fingers ?? 1;
                return (
                  <g key={sp.id} className={playing === sp.id ? "on" : playing ? "dim" : ""}>
                    <line x1={x0 * G.Wd} y1={y0 * G.Hd} x2={x1 * G.Wd} y2={y1 * G.Hd} markerEnd="url(#show-head)" />
                    {Array.from({ length: n }, (_, i) => (
                      <circle key={i} cx={x0 * G.Wd + nx * (i - (n - 1) / 2) * 16} cy={y0 * G.Hd + ny * (i - (n - 1) / 2) * 16} r={5} />
                    ))}
                  </g>
                );
              })}
            </svg>

            {scene.spots.map((sp) => {
              const [[x0, y0], [x1, y1]] = sp.arrow;
              const tail = sp.pill === "tail";
              const [px, py] = tail ? [x0, y0] : [x1, y1];
              const dx = (x1 - x0) * G.Wd;
              const dy = (y1 - y0) * G.Hd;
              const out = tail ? -1 : 1;
              const horizontal = Math.abs(dx) > Math.abs(dy);
              const dir = horizontal ? (dx * out > 0 ? "r" : "l") : dy * out > 0 ? "d" : "u";
              return (
                <button
                  key={sp.id}
                  className={`show-spot${playing === sp.id ? " on" : ""}`}
                  style={pillAt(G, px * G.Wd, py * G.Hd, dir, sp.label)}
                  aria-label={`${sp.label}: ${sp.caption}`}
                  onPointerEnter={(e) => {
                    if (e.pointerType === "mouse") start(sceneAt, sp);
                  }}
                  onClick={() => start(sceneAt, sp)}
                  onFocus={() => start(sceneAt, sp)}
                >
                  {sp.label}
                </button>
              );
            })}

            {finger &&
              Array.from({ length: finger.n }, (_, i) => {
                const off = (i - (finger.n - 1) / 2) * 34;
                return (
                  <span
                    key={i}
                    className="show-finger"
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

      <div className="show-caption" aria-live="polite">
        <h3>{scene.title}</h3>
        <p>{caption ?? scene.text}</p>
        <p className="show-keys">
          <span>Hover or tap an arrow.</span>
          {scene.keys
            .map((a) => [a, keyOf(a)] as const)
            .filter(([, k]) => k)
            .map(([a, k]) => (
              <span key={a}>
                <kbd>{k}</kbd> {label(a)}
              </span>
            ))}
        </p>
      </div>
    </div>
  );
}
