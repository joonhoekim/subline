// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
// The tour's steps (crates/tutorial/steps.toml, through data/shell.json) and the card's "how",
// as crates/tutorial/src/ways.rs tells it with the default settings.
import shell from "@/data/shell.json";
import { DEFAULTS, condition, flag, type Facts, type Lang } from "./model";

interface StepData {
  id: string;
  ko: string;
  en: string;
  touch_ko?: string;
  touch_en?: string;
  action?: string;
  with?: string[];
  done?: string[];
  read?: boolean;
  figure?: string;
}
interface ChapterData {
  id: string;
  ko: string;
  en: string;
  step: StepData[];
}

export interface Step {
  chapter: ChapterData;
  data: StepData;
  /** Read and "Next": the step has no condition, or one the page cannot tell. */
  read: boolean;
  /** It has a condition the page cannot tell yet. */
  notHere: boolean;
  done: (then: Facts, now: Facts) => boolean;
}

/** The chapters the page plays so far. */
const PLAYED = ["space", "tiles", "screen", "top"];

export const STEPS: Step[] = (shell.tour.chapter as ChapterData[])
  .filter((c) => PLAYED.includes(c.id))
  .flatMap((chapter) =>
    chapter.step.map((data) => {
      const conds = (data.done ?? []).map(condition);
      const notHere = conds.some((c) => c === null);
      const read = data.read === true || notHere || conds.length === 0;
      return {
        chapter,
        data,
        read,
        notHere,
        done: (t: Facts, n: Facts) => !read && conds.every((c) => c!(t, n)),
      };
    }),
  );

export const BINDINGS = shell.bindings as [string, string][];

export const MOD = "Alt";

const keyName: Record<string, string> = { Return: "Enter", grave: "`", Equal: "=", Minus: "-", Comma: "," };

function key(action: string): string | null {
  const found = BINDINGS.find(([, a]) => a === action);
  if (!found) return null;
  return found[0]
    .split("+")
    .map((p) => (p === "Mod" ? MOD : keyName[p] ?? p))
    .join("+");
}

export const WORDS = {
  ko: {
    next: "다음",
    skip: "건너뛰기",
    back: "이전",
    done: "완료",
    allDone: "웹에서 해 볼 수 있는 단계를 다 했어요. 이제 화면을 자유롭게 만져 보세요.",
    notHere: "이 단계는 아직 웹에서 해 볼 수 없어요. 읽고 넘어가세요.",
    unbound: "이 동작에 묶인 키나 제스처가 없어요",
    hide: "카드 숨기기",
    show: "안내",
    full: "전체 화면",
    edgeTop: "위 가장자리",
    edgeBottom: "아래 가장자리",
    edgeLeft: "왼쪽 가장자리",
    edgeRight: "오른쪽 가장자리",
    half: "반쯤",
    far: "끝까지",
    pullDown: (place: string, far: string) => `${place}에서 ${far}끌어내리기`,
    pullUp: (place: string, far: string) => `${place}에서 ${far}밀어 올리기`,
    pullIn: (place: string, far: string) => `${place}에서 ${far}안으로 밀기`,
    modNote: "키보드의 Super 키는 브라우저가 받을 수 없어 Alt로 대신해요.",
    empty: "빈 칸",
    noNotifications: "알림이 없어요",
    search: "앱 찾기",
  },
  en: {
    next: "Next",
    skip: "Skip",
    back: "Back",
    done: "Done",
    allDone: "That is every step the web can play. Now try the screen freely.",
    notHere: "This step cannot be played on the web yet. Read it and go on.",
    unbound: "Nothing is bound to this action",
    hide: "Hide the card",
    show: "Guide",
    full: "Full screen",
    edgeTop: "the top edge",
    edgeBottom: "the bottom edge",
    edgeLeft: "the left edge",
    edgeRight: "the right edge",
    half: "halfway",
    far: "all the way",
    pullDown: (place: string, far: string) => `Pull ${far}down from ${place}`,
    pullUp: (place: string, far: string) => `Swipe ${far}up from ${place}`,
    pullIn: (place: string, far: string) => `Swipe ${far}in from ${place}`,
    modNote: "The browser cannot take the Super key, so Alt stands in for it.",
    empty: "Empty cell",
    noNotifications: "No notifications",
    search: "Find an app",
  },
} as const;

const titles = shell.titles as Record<string, { ko: string; en: string }>;
const actions = shell.actions as Record<string, { ko: string; en: string }>;

export const actionLabel = (name: string, lang: Lang) => actions[name]?.[lang] ?? name;

const EDGES = ["top", "bottom", "left", "right"] as const;
const ZONES: Record<(typeof EDGES)[number], string[]> = {
  top: ["left", "center", "right"],
  bottom: ["left", "center", "right"],
  left: ["top", "center", "bottom"],
  right: ["top", "center", "bottom"],
};

function edges(action: string, lang: Lang): string[] {
  const w = WORDS[lang];
  const stages = flag("gesture.bottom_overview");
  const dock = flag("shell.dock");
  const reach = (bound: string): "plain" | "half" | "far" | null => {
    if (bound === "home" && action === "home" && (stages || dock)) return "far";
    if (bound === "home" && action === "overview" && stages) return "half";
    return bound === action ? "plain" : null;
  };
  const out: string[] = [];
  for (const edge of EDGES) {
    const keys = ZONES[edge].map((z) => `edges.${edge}.${z}`);
    const reaches = keys.map((k) => reach(String(DEFAULTS[k])));
    const whole = reaches[0] !== null && reaches.every((r) => r === reaches[0]);
    for (const [i, k] of keys.entries()) {
      const r = reaches[i];
      if (!r) continue;
      const place = whole
        ? { top: w.edgeTop, bottom: w.edgeBottom, left: w.edgeLeft, right: w.edgeRight }[edge]
        : titles[k]?.[lang] ?? k;
      const far = r === "plain" ? "" : `${r === "half" ? w.half : w.far} `;
      const pull = edge === "top" ? w.pullDown : edge === "bottom" ? w.pullUp : w.pullIn;
      out.push(pull(place, far));
      if (whole) break;
    }
  }
  return out;
}

function how(action: string, lang: Lang): string[] {
  const ways: string[] = [];
  const k = key(action);
  if (k) ways.push(k);
  if (flag("shell.edges")) ways.push(...edges(action, lang));
  if (action !== "focus-left" && action !== "focus-right") {
    for (const [name, bound] of Object.entries(DEFAULTS)) {
      if (name.startsWith("gestures.") && bound === action) ways.push(titles[name]?.[lang] ?? name);
    }
  }
  return ways;
}

/** The ways a step is done, the finger's first on a touch screen. */
export function ways(step: StepData, lang: Lang, touch: boolean): string[] {
  const out: string[] = [];
  const t = lang === "ko" ? step.touch_ko : step.touch_en;
  if (t && touch) out.push(t);
  if (!step.action) return out;
  if (!step.with?.length) return [...out, ...how(step.action, lang)];
  for (const a of [step.action, ...step.with]) {
    const k = key(a);
    if (k) out.push(`${actionLabel(a, lang)} ${k}`);
  }
  return out;
}

/** The action a key press names, with Alt standing in for Mod. */
export function actionOfKey(e: KeyboardEvent): string | null {
  const code = e.code;
  const name =
    code.startsWith("Key") ? code.slice(3)
    : code.startsWith("Digit") ? code.slice(5)
    : code.startsWith("Arrow") ? code.slice(5)
    : ({ Enter: "Return", Space: "Space", Tab: "Tab", Minus: "Minus", Equal: "Equal", Escape: "Escape", Backquote: "grave", Comma: "Comma" } as Record<string, string>)[code];
  if (!name) return null;
  for (const [combo, action] of BINDINGS) {
    const parts = combo.split("+");
    const k = parts.at(-1)!;
    const mods = new Set(parts.slice(0, -1));
    if (mods.has("Alt")) continue;
    if (k.toLowerCase() !== name.toLowerCase()) continue;
    if (mods.has("Mod") !== e.altKey || mods.has("Shift") !== e.shiftKey || mods.has("Ctrl") !== e.ctrlKey) continue;
    if (e.metaKey) continue;
    return action;
  }
  return null;
}
