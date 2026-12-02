// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
// The documentation's figures (docs/figures/, written by tools/figures/gen.py). Pages inline them
// instead of using <img>, so the site's light/dark toggle reaches their colours (svg.fig in globals.css).
import fs from "node:fs";
import path from "node:path";
import { REPO_ROOT } from "./config";

export const FIGURES_DIR = "docs/figures/";

/** The SVG of a figure, the English one when there is one and `lang` is "en". Sized by CSS. */
export function figureSvg(name: string, lang: "en" | "ko"): string {
  const dir = path.join(REPO_ROOT, FIGURES_DIR);
  const en = path.join(dir, `${name}.en.svg`);
  const file = lang === "en" && fs.existsSync(en) ? en : path.join(dir, `${name}.svg`);
  return inlineSvg(fs.readFileSync(file, "utf8"));
}

/** A figure file read by its repository path ("docs/figures/grid.svg"), or null when it is not one. */
export function figureFile(repoPath: string): string | null {
  if (!repoPath.startsWith(FIGURES_DIR) || !repoPath.endsWith(".svg")) return null;
  const file = path.join(REPO_ROOT, repoPath);
  return fs.existsSync(file) ? inlineSvg(fs.readFileSync(file, "utf8"), true) : null;
}

// Rem per viewBox unit in a document: every figure is drawn with the same units, so sizing by the
// viewBox keeps text and strokes the same size from figure to figure (wide ones stop at the column).
const REM_PER_UNIT = 0.25;

function inlineSvg(svg: string, sized = false): string {
  return svg.replace(/<svg [^>]*>/, (tag) => {
    const width = Number(/viewBox="[\d.]+ [\d.]+ ([\d.]+)/.exec(tag)?.[1] ?? 0);
    const style = sized && width ? ` style="max-width:${width * REM_PER_UNIT}rem"` : "";
    return tag
      .replace(/\s(?:width|height)="[\d.]+"/g, "")
      .replace(' role="img"', ` aria-hidden="true" focusable="false"${style}`);
  });
}
