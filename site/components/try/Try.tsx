// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import {
  APPS,
  DOCK,
  appOf,
  back,
  carry,
  close,
  cycleMode,
  defaultCell,
  facts,
  flag,
  focus,
  focusWindow,
  goCell,
  maximize,
  neighbour,
  num,
  open,
  rects,
  resize,
  setView,
  start,
  text,
  type Dir,
  type Facts,
  type Lang,
  type Panel,
  type Shell,
  type View,
} from "./model";
import { BINDINGS, MOD, STEPS, WORDS, actionOfKey, ways } from "./tour";

/** CSS pixels in a millimetre, as CSS defines them. */
const MM = 96 / 25.4;
const TOP_BAR = 28;
const SHOWN_MS = 900;
const PASSED_MS = 800;

interface Spring {
  x: number;
  v: number;
}

/** A critically damped step toward `to`: the shell's springs settle the same way. */
function stepSpring(s: Spring, to: number, dt: number, omega: number) {
  const d = s.x - to;
  const e = Math.exp(-omega * dt);
  const k = s.v + omega * d;
  s.x = to + (d + k * dt) * e;
  s.v = (s.v - omega * k * dt) * e;
}

interface Pointer {
  x: number;
  y: number;
  x0: number;
  y0: number;
  samples: { t: number; x: number; y: number }[];
}

type Drag =
  | { kind: "tap" }
  | { kind: "edge"; edge: "top" | "bottom" | "left" | "right"; action: string; base: number }
  | { kind: "three"; axis: "x" | "y" | null; cx0: number; cy0: number }
  | { kind: "none" };

type Edge = "top" | "bottom" | "left" | "right";
const ZONE_NAMES: Record<Edge, [string, string, string]> = {
  top: ["left", "center", "right"],
  bottom: ["left", "center", "right"],
  left: ["top", "center", "bottom"],
  right: ["top", "center", "bottom"],
};

function zoneAction(edge: Edge, along: number): string {
  const [first, center, last] = ZONE_NAMES[edge];
  const end = num(`edges.${edge}.${first}_end`);
  const startLast = num(`edges.${edge}.${last}_start`);
  const zone = along < end ? first : along >= startLast ? last : center;
  return text(`edges.${edge}.${zone}`);
}

/** The zoom ladder's depth: each stage settles at 30 and 70 mm. */
const zoomDepth = (mm: number) => (mm <= 30 ? mm / 30 : 1 + Math.min(1, (mm - 30) / 40));
const zoomStage = (mm: number) => (mm >= 50 ? 2 : mm >= 10 ? 1 : 0);
const LEVEL: Record<View, number> = { cell: 0, home: 0, overview: 1, whole: 2 };

export default function Try() {
  const [lang, setLang] = useState<Lang>("en");
  const [touch, setTouch] = useState(false);
  const [shell, setShellState] = useState<Shell>(start);
  const shellRef = useRef(shell);
  const setShell = useCallback((next: Shell | ((s: Shell) => Shell)) => {
    const value = typeof next === "function" ? next(shellRef.current) : next;
    shellRef.current = value;
    setShellState(value);
  }, []);
  const device = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  const sizeRef = useRef(size);
  sizeRef.current = size;

  const anim = useRef({
    camX: { x: 0, v: 0 },
    camY: { x: 0, v: 0 },
    camZ: { x: 0, v: 0 },
    dock: { x: 0, v: 0 },
    home: { x: 0, v: 0 },
    notifications: { x: 0, v: 0 },
    control: { x: 0, v: 0 },
    placed: false,
  });
  const override = useRef<{ cam?: { x: number; y: number; z: number }; dock?: number; home?: number; panel?: [Panel, number] }>({});
  const pointers = useRef(new Map<number, Pointer>());
  const drag = useRef<Drag>({ kind: "none" });
  const [, setFrame] = useState(0);

  // ---------- the walk ----------
  const [stepAt, setStepAt] = useState(0);
  const [cardShown, setCardShown] = useState(true);
  const [passed, setPassed] = useState(false);
  const walk = useRef<{ then: Facts; since: number }>({ then: facts(shell), since: 0 });

  useEffect(() => {
    setLang(navigator.language.toLowerCase().startsWith("ko") ? "ko" : "en");
    setTouch(window.matchMedia("(pointer: coarse)").matches);
  }, []);

  useEffect(() => {
    const el = device.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    anim.current.placed = false;
  }, [size.w, size.h]);

  const W = size.w;
  const H = Math.max(0, size.h - TOP_BAR);
  const gap = 0.04 * Math.min(W, H);
  const aspect = H > 0 ? W / H : 1;

  const cellOrigin = useCallback(
    (i: number) => {
      const s = shellRef.current;
      const r = Math.floor(i / s.cols);
      const c = i % s.cols;
      return { x: c * (W + gap), y: r * (H + gap) };
    },
    [W, H, gap],
  );

  const camera = useCallback(
    (view: View, current: number) => {
      const s = shellRef.current;
      const o = cellOrigin(current);
      if (view === "whole") {
        const gw = s.cols * W + (s.cols - 1) * gap;
        const gh = s.rows * H + (s.rows - 1) * gap;
        const z = Math.min(W / gw, H / gh) * 0.94;
        return { x: gw / 2, y: gh / 2, z: Math.log(z) };
      }
      const z = view === "overview" ? num("overview.zoom") : 1;
      return { x: o.x + W / 2, y: o.y + H / 2, z: Math.log(z) };
    },
    [W, H, gap, cellOrigin],
  );

  // ---------- the frame ----------
  useEffect(() => {
    let raf = 0;
    let last = performance.now();
    const omega = num("gesture.spring_omega");
    const tick = (t: number) => {
      const dt = Math.min(0.05, (t - last) / 1000);
      last = t;
      const a = anim.current;
      const s = shellRef.current;
      const o = override.current;
      if (W > 0) {
        const target = o.cam ?? camera(s.view, s.current);
        const before = [a.camX.x, a.camY.x, a.camZ.x, a.dock.x, a.home.x, a.notifications.x, a.control.x];
        if (!a.placed) {
          a.camX.x = target.x;
          a.camY.x = target.y;
          a.camZ.x = target.z;
          a.camX.v = a.camY.v = a.camZ.v = 0;
          a.placed = true;
        }
        if (o.cam) {
          a.camX = { x: target.x, v: 0 };
          a.camY = { x: target.y, v: 0 };
          a.camZ = { x: target.z, v: 0 };
        } else {
          stepSpring(a.camX, target.x, dt, omega);
          stepSpring(a.camY, target.y, dt, omega);
          stepSpring(a.camZ, target.z, dt, omega);
        }
        const set = (ch: Spring, over: number | undefined, to: number) => {
          if (over !== undefined) {
            ch.x = over;
            ch.v = 0;
          } else stepSpring(ch, to, dt, omega);
        };
        set(a.home, o.home, s.view === "home" ? 1 : 0);
        set(a.dock, o.dock, s.dock || s.view === "home" ? 1 : 0);
        set(a.notifications, o.panel?.[0] === "notifications" ? o.panel[1] : undefined, s.panel === "notifications" ? 1 : 0);
        set(a.control, o.panel?.[0] === "control-center" ? o.panel[1] : undefined, s.panel === "control-center" ? 1 : 0);
        const after = [a.camX.x, a.camY.x, a.camZ.x, a.dock.x, a.home.x, a.notifications.x, a.control.x];
        if (after.some((v, i) => Math.abs(v - before[i]) > 1e-4)) setFrame((f) => f + 1);
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [W, camera]);

  // ---------- actions ----------
  const run = useCallback(
    (action: string) => {
      const s = shellRef.current;
      const dirOf = (a: string) => a.split("-").at(-1) as Dir;
      switch (action) {
        case "focus-left":
        case "focus-right":
        case "focus-up":
        case "focus-down":
          return setShell(focus(s, dirOf(action)));
        case "move-tile-left":
        case "move-tile-right":
        case "move-tile-up":
        case "move-tile-down":
          return setShell(carry(s, dirOf(action), aspect));
        case "overview":
          return setShell(setView(s, s.view === "overview" || s.view === "whole" ? "cell" : "overview"));
        case "overview-whole":
          return setShell(setView(s, s.view === "whole" ? "overview" : "whole"));
        case "home":
          return setShell(setView(s, s.view === "home" ? "cell" : "home"));
        case "terminal":
          return setShell(open(s, "terminal", aspect));
        case "close-window":
          return setShell(close(s));
        case "focus-default-cell":
          return setShell({ ...s, current: defaultCell(s) });
        case "cycle-split":
          return setShell(resize(s, "cycle"));
        case "grow-tile":
          return setShell(resize(s, "grow"));
        case "shrink-tile":
          return setShell(resize(s, "shrink"));
        case "maximize-tile":
          return setShell(maximize(s));
        case "cycle-tile-mode":
          return setShell(cycleMode(s, aspect));
        case "notifications":
        case "control-center":
          return setShell({ ...s, panel: s.panel === action ? null : action, dock: false });
        case "toggle-dock":
          return setShell({ ...s, dock: !s.dock });
      }
    },
    [aspect, setShell],
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.code === "Escape" && !e.altKey && !e.ctrlKey && !e.metaKey) {
        setShell(back(shellRef.current));
        return;
      }
      const action = actionOfKey(e);
      if (!action) return;
      e.preventDefault();
      run(action);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [run, setShell]);

  // ---------- taps ----------
  const tapAt = useCallback(
    (x: number, y: number) => {
      const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-tap]");
      let s = shellRef.current;
      const tap = el?.dataset.tap ?? "";
      if (s.dock && !tap.startsWith("dock:") && s.view !== "home") {
        s = { ...s, dock: false };
        setShell(s);
      }
      if (s.panel && !tap.startsWith("panel")) return setShell({ ...s, panel: null });
      const [kind, arg] = tap.split(":");
      switch (kind) {
        case "app":
        case "dock":
          return setShell(open(s, arg, aspect));
        case "win":
          return setShell(focusWindow(s, Number(arg)));
        case "cell":
          return setShell(goCell(s, Number(arg)));
        case "home":
          return setShell(setView(s, s.view === "home" ? "cell" : "home"));
        case "grid":
          return setShell(setView(s, s.view === "overview" || s.view === "whole" ? "cell" : "overview"));
        case "home-bg":
          return setShell(setView(s, "cell"));
      }
    },
    [aspect, setShell],
  );

  // ---------- fingers and the mouse ----------
  const rect = () => device.current!.getBoundingClientRect();

  const velocity = (p: Pointer) => {
    const now = p.samples.at(-1)!;
    const old = p.samples.find((q) => now.t - q.t <= 100) ?? now;
    const dt = (now.t - old.t) / 1000;
    return dt > 0 ? { x: (now.x - old.x) / dt, y: (now.y - old.y) / dt } : { x: 0, y: 0 };
  };

  const inward = (edge: Edge, x: number, y: number) => {
    const r = rect();
    return { top: y - r.top, bottom: r.bottom - y, left: x - r.left, right: r.right - x }[edge];
  };

  const centroid = () => {
    let x = 0;
    let y = 0;
    for (const p of pointers.current.values()) {
      x += p.x;
      y += p.y;
    }
    const n = pointers.current.size || 1;
    return { x: x / n, y: y / n };
  };

  const onDown = (e: React.PointerEvent) => {
    if ((e.target as HTMLElement).closest(".try-card button, .try-card a, .try-guide")) return;
    e.preventDefault();
    device.current?.setPointerCapture(e.pointerId);
    const t = performance.now();
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY, x0: e.clientX, y0: e.clientY, samples: [{ t, x: e.clientX, y: e.clientY }] });
    const s = shellRef.current;
    if (pointers.current.size === 3 && e.pointerType === "touch") {
      override.current = {};
      const c = centroid();
      drag.current = { kind: "three", axis: null, cx0: c.x, cy0: c.y };
      return;
    }
    if (pointers.current.size > 1) return;
    const r = rect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    const band = Math.max(num("gesture.edge_mm") * MM, e.pointerType === "mouse" ? 8 : 16);
    let edge: Edge | null = null;
    if (y < TOP_BAR) edge = "top";
    else if (y > r.height - band) edge = "bottom";
    else if (x < band) edge = "left";
    else if (x > r.width - band) edge = "right";
    if (edge && flag("shell.edges")) {
      const along = edge === "top" || edge === "bottom" ? x / r.width : y / r.height;
      const action = zoneAction(edge, along);
      if (action !== "none") {
        drag.current = { kind: "edge", edge, action, base: LEVEL[s.view] };
        return;
      }
    }
    drag.current = { kind: "tap" };
  };

  const onMove = (e: React.PointerEvent) => {
    const p = pointers.current.get(e.pointerId);
    if (!p) return;
    p.x = e.clientX;
    p.y = e.clientY;
    p.samples.push({ t: performance.now(), x: p.x, y: p.y });
    if (p.samples.length > 20) p.samples.shift();
    const d = drag.current;
    const s = shellRef.current;
    if (d.kind === "edge") {
      const mm = Math.max(0, inward(d.edge, p.x, p.y)) / MM;
      const moved = Math.hypot(p.x - p.x0, p.y - p.y0) / MM;
      if (moved < num("gesture.move_threshold_mm")) return;
      if (d.action === "overview" && s.view !== "home") {
        const most = flag("overview.fit") ? 1 : 2;
        const depth = Math.min(most, d.base + zoomDepth(mm));
        const lo = Math.floor(depth);
        const hi = Math.min(most, lo + 1);
        const views: View[] = ["cell", "overview", "whole"];
        const a = camera(views[lo], s.current);
        const b = camera(views[hi], s.current);
        const f = depth - lo;
        override.current = { cam: { x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f, z: a.z + (b.z - a.z) * f } };
      } else if (d.action === "home" && s.view !== "home") {
        const dock = num("gesture.dock_mm");
        override.current = {
          dock: Math.min(1, mm / dock),
          home: Math.max(0, Math.min(1, (mm - dock) / 25)),
        };
      } else if (d.action === "notifications" || d.action === "control-center") {
        const height = panelHeight();
        override.current = { panel: [d.action, Math.min(1, mm * MM / height)] };
      }
    } else if (d.kind === "three") {
      const c = centroid();
      const dx = c.x - d.cx0;
      const dy = c.y - d.cy0;
      if (!d.axis) {
        if (Math.hypot(dx, dy) / MM < num("gesture.move_threshold_mm")) return;
        d.axis = Math.abs(dx) > Math.abs(dy) ? "x" : "y";
      }
      if (s.view !== "cell") return;
      const base = camera("cell", s.current);
      const delta = d.axis === "x" ? dx : dy;
      const dir: Dir = d.axis === "x" ? (delta < 0 ? "right" : "left") : delta < 0 ? "down" : "up";
      const free = neighbour(s, s.current, dir) !== null;
      const off = free ? delta : delta * 0.25;
      override.current = { cam: { x: base.x - (d.axis === "x" ? off : 0), y: base.y - (d.axis === "y" ? off : 0), z: base.z } };
    }
  };

  const onUp = (e: React.PointerEvent) => {
    const p = pointers.current.get(e.pointerId);
    if (!p) return;
    const d = drag.current;
    const s = shellRef.current;
    const moved = Math.hypot(p.x - p.x0, p.y - p.y0) / MM;
    const v = velocity(p);
    if (d.kind === "three") {
      if (pointers.current.size === 3 && d.axis && s.view === "cell") {
        const c = centroid();
        const delta = d.axis === "x" ? c.x - d.cx0 : c.y - d.cy0;
        const speed = d.axis === "x" ? v.x : v.y;
        const projected = Math.abs(delta + speed * num("gesture.projection_decel_s")) / MM;
        const length = (d.axis === "x" ? W : H) / MM;
        const swipe = d.axis === "x" ? (delta < 0 ? "left" : "right") : delta < 0 ? "up" : "down";
        const action = text(`gestures.three.${swipe}`);
        const dir = action.split("-").at(-1) as Dir;
        const next = neighbour(s, s.current, dir);
        if (next !== null && projected > Math.min(length * num("gesture.commit_fraction"), num("gesture.commit_mm"))) {
          setShell(goCell(s, next));
        }
      }
      override.current = {};
      drag.current = { kind: "none" };
    } else if (d.kind === "edge") {
      const mm = Math.max(0, inward(d.edge, p.x, p.y)) / MM;
      const toward = { top: v.y, bottom: -v.y, left: v.x, right: -v.x }[d.edge] / MM;
      const flick = num("gesture.flick_mm_s");
      if (moved < num("gesture.move_threshold_mm")) {
        override.current = {};
        if (d.edge === "top") tapAt(p.x, p.y);
      } else if (d.action === "overview" && s.view !== "home") {
        const most = flag("overview.fit") ? 1 : 2;
        let stage = zoomStage(mm);
        if (toward >= flick) stage = most;
        if (toward <= -flick) stage = 0;
        const level = stage === 0 ? d.base : Math.min(most, d.base + stage);
        setShell(setView(s, (["cell", "overview", "whole"] as View[])[level]));
      } else if (d.action === "home" && s.view !== "home") {
        if (toward >= flick || mm >= num("gesture.dock_mm")) setShell(setView(s, "home"));
        else if (toward > -flick && mm >= 2) setShell({ ...s, dock: true });
      } else if (d.action === "notifications" || d.action === "control-center") {
        const projected = mm + toward * num("gesture.projection_decel_s");
        if (projected * MM > panelHeight() * 0.5) setShell({ ...s, panel: d.action, dock: false });
      }
      override.current = {};
      drag.current = { kind: "none" };
    } else if (d.kind === "tap") {
      if (moved < num("gesture.move_threshold_mm")) tapAt(p.x, p.y);
      drag.current = { kind: "none" };
    }
    pointers.current.delete(e.pointerId);
    if (pointers.current.size === 0) drag.current = { kind: "none" };
  };

  const panelHeight = () => Math.min(H * 0.7, 420);

  // ---------- the walk ----------
  const now = facts(shell);
  const step = STEPS[stepAt];
  useEffect(() => {
    walk.current = { then: facts(shellRef.current), since: performance.now() };
    setPassed(false);
  }, [stepAt]);
  useEffect(() => {
    if (!step || step.read || passed) return;
    const wait = walk.current.since + SHOWN_MS - performance.now();
    const check = () => {
      if (step.done(walk.current.then, facts(shellRef.current))) {
        setPassed(true);
        setTimeout(() => setStepAt((i) => Math.min(STEPS.length, i + 1)), PASSED_MS);
      }
    };
    if (wait > 0) {
      const t = setTimeout(check, wait);
      return () => clearTimeout(t);
    }
    check();
  }, [shell, step, passed]);

  const w = WORDS[lang];
  const a = anim.current;
  const scale = Math.exp(a.camZ.x);
  const homeT = a.home.x;
  const dockT = Math.max(a.dock.x, homeT);
  const chapterSteps = step ? STEPS.filter((x) => x.chapter.id === step.chapter.id) : [];
  const how = step ? ways(step.data, lang, touch) : [];
  const unbound = step?.data.action && how.length === 0;

  return (
    <div className="try">
      <div
        ref={device}
        className="try-device"
        data-cell={shell.current}
        data-view={shell.view}
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
        onContextMenu={(e) => e.preventDefault()}
      >
        <div className="try-screen" style={{ top: TOP_BAR, height: H }}>
          <div
            className="try-world"
            style={{
              transform: `translate(${W / 2}px, ${H / 2}px) scale(${scale * (1 - 0.08 * homeT)}) translate(${-a.camX.x}px, ${-a.camY.x}px)`,
              opacity: 1 - homeT * 0.85,
            }}
          >
            {shell.cells.map((cell, i) => {
              const o = cellOrigin(i);
              const tiles = rects(cell);
              const here = i === shell.current;
              return (
                <div
                  key={i}
                  className={`try-cell${here ? " here" : ""}`}
                  data-tap={`cell:${i}`}
                  style={{ left: o.x, top: o.y, width: W, height: H }}
                >
                  {cell.order.length === 0 && <span className="try-empty">{w.empty}</span>}
                  {[...tiles].map(([win, r]) => {
                    const app = appOf(shell, win);
                    return (
                      <div
                        key={win}
                        data-tap={`win:${win}`}
                        className={`try-window${cell.focus === win ? " focused" : ""}`}
                        style={{
                          left: r.x * W,
                          top: r.y * H,
                          width: r.w * W,
                          height: r.h * H,
                          ["--hue" as string]: app.hue,
                        }}
                      >
                        <div className="try-title">{app[lang]}</div>
                        <div className="try-lines" />
                      </div>
                    );
                  })}
                </div>
              );
            })}
          </div>
          {homeT > 0.01 && (
            <div className="try-home" data-tap="home-bg" style={{ opacity: homeT, transform: `translateY(${(1 - homeT) * 40}px)` }}>
              <div className="try-search">{w.search}</div>
              <div className="try-apps">
                {APPS.map((app) => (
                  <div key={app.id} className="try-app" data-tap={`app:${app.id}`} style={{ ["--hue" as string]: app.hue }}>
                    <span className="try-icon">{app[lang].slice(0, 1)}</span>
                    <span>{app[lang]}</span>
                  </div>
                ))}
              </div>
            </div>
          )}
          {dockT > 0.01 && (
            <div className="try-dock" style={{ transform: `translate(-50%, ${(1 - dockT) * 120}%)`, opacity: Math.min(1, dockT * 2) }}>
              {DOCK.map((id) => {
                const app = APPS.find((x) => x.id === id)!;
                return (
                  <span key={id} className="try-icon" data-tap={`dock:${id}`} style={{ ["--hue" as string]: app.hue }}>
                    {app[lang].slice(0, 1)}
                  </span>
                );
              })}
            </div>
          )}
          {([["notifications", a.notifications.x], ["control-center", a.control.x]] as [Panel, number][]).map(
            ([panel, t]) =>
              t > 0.01 && (
                <div
                  key={panel}
                  className={`try-panel ${panel}`}
                  data-tap="panel"
                  style={{ height: panelHeight(), transform: `translateY(${(t - 1) * 100}%)` }}
                >
                  {panel === "notifications" ? (
                    <>
                      <Calendar lang={lang} />
                      <p className="try-muted">{w.noNotifications}</p>
                    </>
                  ) : (
                    <div className="try-tiles">
                      {["wifi", "bluetooth", "keyboard", "dnd", "rotation", "night"].map((k) => (
                        <span key={k} className="try-tile">
                          {TILES[k][lang]}
                        </span>
                      ))}
                    </div>
                  )}
                </div>
              ),
          )}
          {dockT < 0.5 && homeT < 0.5 && <div className="try-handle" />}
        </div>
        <TopBar shell={shell} />
        {step && cardShown && (
          <div className="try-card">
            <div className="try-card-top">
              <strong>{step.chapter[lang]}</strong>
              <span className="try-dots">
                {chapterSteps.map((x) => (
                  <i key={x.data.id} className={x === step ? "now" : STEPS.indexOf(x) < stepAt ? "past" : ""} />
                ))}
              </span>
              <a className="try-out" href={`${process.env.PAGES_BASE_PATH ?? ""}/`}>
                subline
              </a>
              <button className="try-lang" onClick={() => setLang(lang === "ko" ? "en" : "ko")}>
                {lang === "ko" ? "EN" : "한"}
              </button>
              <button className="try-x" aria-label={w.hide} onClick={() => setCardShown(false)}>
                ✕
              </button>
            </div>
            <p>{step.data[lang]}</p>
            <Figure figure={step.data.figure} shell={shell} action={step.data.action} />
            {step.notHere && <p className="try-muted">{w.notHere}</p>}
            {(how.length > 0 || unbound) && <p className="try-how">{unbound ? w.unbound : how.join(" · ")}</p>}
            <div className="try-card-buttons">
              {passed && <span className="try-check">✓</span>}
              <span className="try-grow" />
              {stepAt > 0 && <button onClick={() => setStepAt(stepAt - 1)}>{w.back}</button>}
              <button className={step.read ? "primary" : ""} onClick={() => setStepAt(stepAt + 1)}>
                {stepAt === STEPS.length - 1 ? w.done : step.read ? w.next : w.skip}
              </button>
            </div>
          </div>
        )}
        {!step && cardShown && (
          <div className="try-card">
            <p>{w.allDone}</p>
            <div className="try-card-buttons">
              <span className="try-grow" />
              <button onClick={() => setStepAt(0)}>{w.back}</button>
              <button className="primary" onClick={() => setCardShown(false)}>
                {w.done}
              </button>
            </div>
          </div>
        )}
        {!cardShown && (
          <button className="try-guide" onClick={() => setCardShown(true)}>
            {w.show}
          </button>
        )}
      </div>
      <p className="try-note">
        {w.modNote}{" "}
        <button
          className="try-link"
          onClick={() => {
            if (document.fullscreenElement) void document.exitFullscreen();
            else void device.current?.requestFullscreen?.();
          }}
        >
          {w.full}
        </button>
      </p>
    </div>
  );
}

const TILES: Record<string, { ko: string; en: string }> = {
  wifi: { ko: "Wi-Fi", en: "Wi-Fi" },
  bluetooth: { ko: "블루투스", en: "Bluetooth" },
  keyboard: { ko: "화상 키보드", en: "On-screen keyboard" },
  dnd: { ko: "방해 금지", en: "Do not disturb" },
  rotation: { ko: "화면 회전", en: "Rotation" },
  night: { ko: "야간 조명", en: "Night light" },
};

function Calendar({ lang }: { lang: Lang }) {
  const today = new Date();
  const first = new Date(today.getFullYear(), today.getMonth(), 1).getDay();
  const days = new Date(today.getFullYear(), today.getMonth() + 1, 0).getDate();
  const title = today.toLocaleDateString(lang === "ko" ? "ko-KR" : "en-US", { year: "numeric", month: "long" });
  return (
    <div className="try-calendar">
      <strong>{title}</strong>
      <div className="try-days">
        {Array.from({ length: first }, (_, i) => (
          <span key={`b${i}`} />
        ))}
        {Array.from({ length: days }, (_, i) => (
          <span key={i} className={i + 1 === today.getDate() ? "today" : ""}>
            {i + 1}
          </span>
        ))}
      </div>
    </div>
  );
}

function TopBar({ shell }: { shell: Shell }) {
  const [clock, setClock] = useState("");
  useEffect(() => {
    const set = () => setClock(new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }));
    set();
    const t = setInterval(set, 15000);
    return () => clearInterval(t);
  }, []);
  return (
    <div className="try-topbar" style={{ height: TOP_BAR }}>
      <span className="try-bar-home" data-tap="home">
        <svg viewBox="0 0 12 12" width="12" height="12" aria-hidden>
          {[0, 1, 2].flatMap((r) => [0, 1, 2].map((c) => <circle key={`${r}${c}`} cx={2 + c * 4} cy={2 + r * 4} r="1.2" />))}
        </svg>
      </span>
      <span className="try-bar-grid" data-tap="grid" style={{ gridTemplateColumns: `repeat(${shell.cols}, 4px)` }}>
        {shell.cells.map((c, i) => (
          <i key={i} className={`${i === shell.current ? "now" : ""}${c.order.length ? " full" : ""}`} />
        ))}
      </span>
      <span className="try-grow" />
      <span className="try-battery" />
      <span>{clock}</span>
    </div>
  );
}

const DIRS = [
  ["up", "focus-up"],
  ["left", "focus-left"],
  ["down", "focus-down"],
  ["right", "focus-right"],
] as const;

/** The step's picture, as the shell draws it beside the card's words. */
function Figure({ figure, shell, action }: { figure?: string; shell: Shell; action?: string }) {
  if (figure === "keys") {
    const carry = action?.startsWith("move-tile");
    const keyOf = (a: string) => BINDINGS.find(([c, b]) => b === a && /^Mod\+[A-Z]$/.test(c))?.[0].slice(4) ?? "?";
    const lit = action?.replace("move-tile", "focus");
    return (
      <div className="try-fig-keys">
        <span className="try-key wide lit">{MOD}</span>
        {carry && <span className="try-key wide lit">Shift</span>}
        <span className="try-keys-t">
          {DIRS.map(([dir, a]) => (
            <span key={dir} className={`try-key ${dir}${a === lit ? " lit" : ""}`}>
              {keyOf(a)}
            </span>
          ))}
        </span>
      </div>
    );
  }
  if (figure === "space" || figure === "overview" || figure === "whole") {
    const r = Math.floor(shell.current / shell.cols);
    const c = shell.current % shell.cols;
    return (
      <div className="try-fig-space" style={{ gridTemplateColumns: `repeat(${shell.cols}, 1fr)` }}>
        {shell.cells.map((cell, i) => {
          const near = Math.abs(Math.floor(i / shell.cols) - r) <= 1 && Math.abs((i % shell.cols) - c) <= 1;
          const seen = figure === "whole" || (figure === "overview" && near);
          return (
            <span key={i} className={`${i === shell.current ? "now" : ""}${seen ? " seen" : ""}`}>
              {[...rects(cell)].map(([win, t]) => (
                <i key={win} style={{ left: `${t.x * 100}%`, top: `${t.y * 100}%`, width: `${t.w * 100}%`, height: `${t.h * 100}%` }} />
              ))}
            </span>
          );
        })}
      </div>
    );
  }
  return null;
}
