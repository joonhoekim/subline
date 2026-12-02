// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
// Build-time configuration. Everything here is read while pages are rendered
// (server components / static export), never in the browser.
import path from "node:path";

/** The repository checkout the site is built from (site/ lives inside it). */
export const REPO_ROOT = process.env.REPO_ROOT
  ? path.resolve(process.env.REPO_ROOT)
  : path.resolve(process.cwd(), "..");

/** "/subline" on GitHub Pages, "" locally (see next.config.ts). */
export const BASE_PATH = (process.env.PAGES_BASE_PATH ?? "").replace(/\/+$/, "");

export const REPO_URL = (process.env.REPO_URL ?? "https://github.com/joonhoekim/subline").replace(
  /\/+$/,
  "",
);
export const REPO_BRANCH = process.env.REPO_BRANCH ?? "main";

export const SITE_NAME = "subline";
export const SITE_TAGLINE = "an opinionated, touch-first Wayland desktop, after mainline";
export const SITE_DESCRIPTION =
  "subline is an opinionated, touch-first desktop environment for Linux on Wayland, built on Smithay (Rust): " +
  "compositor, window manager and shell in one program; windows tile a grid of screen-sized cells, and shell " +
  "gestures follow the finger one to one.";

/** Prefix a site-absolute path ("/docs/") with the base path, for raw HTML and <img>. */
export function withBase(p: string): string {
  return BASE_PATH + p;
}

/** GitHub URL of a repository path (file → blob, directory → tree). */
export function githubUrl(repoPath: string, isDir = false): string {
  const clean = repoPath.replace(/^\/+/, "").replace(/\/+$/, "");
  if (!clean) return REPO_URL;
  return `${REPO_URL}/${isDir ? "tree" : "blob"}/${REPO_BRANCH}/${clean.split("/").map(encodeURIComponent).join("/")}`;
}
