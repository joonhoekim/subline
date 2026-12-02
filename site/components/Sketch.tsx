// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
// Line drawings for the landing page's three ideas. They use currentColor and the accent, so
// they follow the theme.

const W = 30;
const H = 19;
const GAP = 6;

function cell(col: number, row: number) {
  return { x: 8 + col * (W + GAP), y: 6 + row * (H + GAP) };
}

/** A 3x3 grid of screen-sized cells; the middle one, the one on screen, split into two tiles. */
export function GridSketch() {
  const filled: Record<string, number> = { "0,0": 1, "2,0": 2, "0,1": 1, "2,2": 1, "1,2": 2 };
  return (
    <svg viewBox="0 0 120 84" className="sketch" aria-hidden="true" focusable="false">
      {[0, 1, 2].flatMap((row) =>
        [0, 1, 2].map((col) => {
          const { x, y } = cell(col, row);
          if (col === 1 && row === 1) {
            return (
              <g key={`${col},${row}`}>
                <rect x={x - 1.5} y={y - 1.5} width={W + 3} height={H + 3} rx="3" className="sk-accent-line" />
                <rect x={x + 1.5} y={y + 1.5} width={W / 2 - 2.5} height={H - 3} rx="1.5" className="sk-accent-fill" />
                <rect x={x + W / 2 + 1} y={y + 1.5} width={W / 2 - 2.5} height={H - 3} rx="1.5" className="sk-accent-fill" />
              </g>
            );
          }
          const tiles = filled[`${col},${row}`] ?? 0;
          return (
            <g key={`${col},${row}`}>
              <rect x={x} y={y} width={W} height={H} rx="2" className="sk-line" />
              {tiles === 1 && <rect x={x + 2} y={y + 2} width={W - 4} height={H - 4} rx="1" className="sk-fill" />}
              {tiles === 2 && (
                <>
                  <rect x={x + 2} y={y + 2} width={W * 0.6 - 3} height={H - 4} rx="1" className="sk-fill" />
                  <rect x={x + W * 0.6 + 1} y={y + 2} width={W * 0.4 - 3} height={H - 4} rx="1" className="sk-fill" />
                </>
              )}
            </g>
          );
        }),
      )}
    </svg>
  );
}

/** Three fingers dragging the next cell in from the right; the current one moves away with them. */
export function GestureSketch() {
  return (
    <svg viewBox="0 0 120 84" className="sketch" aria-hidden="true" focusable="false">
      <rect x="10" y="10" width="100" height="64" rx="7" className="sk-line" />
      <rect x="15" y="15" width="56" height="54" rx="2" className="sk-fill" />
      <rect x="75" y="15" width="30" height="54" rx="2" className="sk-accent-fill" />
      <path d="M96 28 h-26 M96 42 h-30 M96 56 h-26" className="sk-trail" />
      <circle cx="68" cy="28" r="4.2" className="sk-finger" />
      <circle cx="64" cy="42" r="4.2" className="sk-finger" />
      <circle cx="68" cy="56" r="4.2" className="sk-finger" />
    </svg>
  );
}

/** One program: compositor, window manager and shell stacked; the settings app beside it. */
export function StackSketch() {
  const layers = ["shell", "window manager", "compositor"];
  return (
    <svg viewBox="0 0 120 84" className="sketch" aria-hidden="true" focusable="false">
      <rect x="8" y="8" width="74" height="68" rx="5" className="sk-accent-line" />
      {layers.map((name, i) => (
        <g key={name}>
          <rect x="13" y={13 + i * 21} width="64" height="16" rx="2" className={i === 0 ? "sk-accent-fill" : "sk-fill"} />
          <text x="45" y={24 + i * 21} className="sk-text" textAnchor="middle">
            {name}
          </text>
        </g>
      ))}
      <rect x="86" y="33" width="31" height="22" rx="3" className="sk-line" />
      <text x="101.5" y="46.5" className="sk-text" textAnchor="middle">
        settings
      </text>
    </svg>
  );
}
