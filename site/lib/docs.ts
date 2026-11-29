// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
// The registry of Markdown files the site renders, and their routes.
//
//   README.md                          -> /docs/                 (English overview)
//   README.ko.md                       -> /docs/ko/
//   docs/<path>.md                     -> /docs/<path>/          (every file, picked up automatically)
//   AGENTS.md                          -> /docs/repo/agents/     (ROOT_PAGES below)
//   <dir>/README.md outside docs/      -> /docs/repo/<dir>/      (every one, picked up automatically)
//   <dir>/<NAME>.md outside docs/      -> /docs/repo/<dir>/<name>/
//
// Which files exist is asked of git (tracked files and new files that are not ignored), so a
// local checkout never publishes what the repository does not hold.
//
// The design documents (docs/design/*.md) are grouped and ordered by the map in docs/design.md
// (its "설계 문서" section: a bold line names a group, the links under it are its documents), so
// that map is the one list; the link text there is the navigation label.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { REPO_ROOT } from "./config";

export interface DocGroup {
  id: string;
  label: string;
}

export interface DocEntry {
  /** repository-relative POSIX path, e.g. "docs/design/grid.md" */
  file: string;
  /** route segments under /docs */
  slug: string[];
  /** site route without base path, always with a trailing slash */
  route: string;
  title: string;
  /** shorter label for the navigation, when the title is long */
  navTitle: string;
  /** id of a DocGroup from getGroups() */
  group: string;
  /** language of the document's text */
  lang: "en" | "ko";
}

const DESIGN_MAP = "docs/design.md";
const DESIGN_MAP_HEADING = "설계 문서";

/** Groups before the design map's groups, and after them. */
const HEAD_GROUPS: DocGroup[] = [
  { id: "overview", label: "개요" },
  { id: "design", label: "설계" },
];
const TAIL_GROUPS: DocGroup[] = [
  { id: "design-unmapped", label: "설계: 지도에 없는 문서" },
  { id: "dev", label: "개발" },
  { id: "more", label: "그 밖의 문서" },
  { id: "repo", label: "레포" },
];

/** Files that are not rendered and not in the navigation; links to them go to GitHub. */
const HIDDEN = new Set<string>(["site/README.md"]);

/** Root-level pages besides README.md, in navigation order. */
const ROOT_PAGES = ["README.ko.md", "AGENTS.md"];

/** Group of a file outside docs/design/, and its place in that group. */
const FIXED: [string, string][] = [
  ["README.md", "overview"],
  ["README.ko.md", "overview"],
  [DESIGN_MAP, "design"],
  ["docs/architecture.md", "dev"],
  ["docs/testing.md", "dev"],
  ["docs/install.md", "dev"],
  ["docs/smithay-fork.md", "dev"],
  ["AGENTS.md", "repo"],
  ["external/README.md", "repo"],
];

/** Navigation labels where the document's title says too little or too much. */
const NAV_TITLES: Record<string, string> = {
  "README.ko.md": "README (한국어)",
  "AGENTS.md": "AGENTS.md",
  "external/README.md": "external/",
};

/** Directories never searched for Markdown when git cannot be asked. */
const WALK_SKIP = new Set(["node_modules", "site", "target", "out", "local", "traces", "perf"]);

function listMarkdown(): string[] {
  try {
    const out = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.md"], {
      cwd: REPO_ROOT,
      encoding: "utf8",
      maxBuffer: 16 * 1024 * 1024,
      stdio: ["ignore", "pipe", "ignore"],
    });
    const files = out.split("\0").filter((f) => f && fs.existsSync(path.join(REPO_ROOT, f)));
    if (files.length) return files;
  } catch {
    /* not a git checkout: walk the tree */
  }
  const found: string[] = [];
  const walk = (dir: string, depth: number) => {
    if (depth > 8) return;
    for (const e of fs.readdirSync(path.join(REPO_ROOT, dir), { withFileTypes: true })) {
      if (e.name.startsWith(".") || WALK_SKIP.has(e.name) || e.name.startsWith("result")) continue;
      const rel = dir ? `${dir}/${e.name}` : e.name;
      // external/ holds other people's checkouts; only its README belongs to this repository
      if (rel === "external") {
        if (fs.existsSync(path.join(REPO_ROOT, "external/README.md"))) found.push("external/README.md");
        continue;
      }
      if (e.isDirectory()) walk(rel, depth + 1);
      else if (e.name.toLowerCase().endsWith(".md")) found.push(rel);
    }
  };
  walk("", 0);
  return found;
}

function readTitle(file: string, fallback: string): string {
  const text = fs.readFileSync(path.join(REPO_ROOT, file), "utf8");
  const m = /^#[ \t]+(.+?)[ \t#]*$/m.exec(text);
  return m ? m[1].replace(/[`*_]/g, "").trim() : fallback;
}

interface DesignMap {
  groups: DocGroup[];
  /** file -> group id, label (the link text), rank */
  files: Map<string, { group: string; label: string; rank: number }>;
}

/** Read the groups and the order of docs/design/*.md from the map in docs/design.md. */
function readDesignMap(): DesignMap {
  const text = fs.readFileSync(path.join(REPO_ROOT, DESIGN_MAP), "utf8");
  const lines = text.split("\n");
  const start = lines.findIndex((l) => l.trim() === `## ${DESIGN_MAP_HEADING}`);
  if (start < 0) {
    throw new Error(`site: ${DESIGN_MAP} has no "## ${DESIGN_MAP_HEADING}" section; site/lib/docs.ts reads the navigation from it`);
  }
  const groups: DocGroup[] = [];
  const files = new Map<string, { group: string; label: string; rank: number }>();
  for (let i = start + 1; i < lines.length && !/^##?\s/.test(lines[i]); i++) {
    const line = lines[i].trim();
    const bold = /^\*\*(.+?)\*\*$/.exec(line);
    if (bold) {
      groups.push({ id: `design-${groups.length + 1}`, label: bold[1].trim() });
      continue;
    }
    const item = /^[-*]\s+\[([^\]]+)\]\(([^)#\s]+\.md)(?:#[^)]*)?\)/.exec(line);
    if (!item) continue;
    if (groups.length === 0) {
      throw new Error(`site: ${DESIGN_MAP} lists ${item[2]} before the first bold group name of its map`);
    }
    const file = path.posix.normalize(path.posix.join(path.posix.dirname(DESIGN_MAP), item[2]));
    if (!files.has(file)) files.set(file, { group: groups[groups.length - 1].id, label: item[1].trim(), rank: files.size });
  }
  if (groups.length === 0 || files.size === 0) {
    throw new Error(`site: the "${DESIGN_MAP_HEADING}" section of ${DESIGN_MAP} lists no groups or no documents`);
  }
  return { groups, files };
}

/** A long "Subject — what the page says about it" title is shortened to its subject. */
function navTitle(file: string, title: string): string {
  if (NAV_TITLES[file]) return NAV_TITLES[file];
  if (title.length <= 40) return title;
  const head = /^(.{3,40}?)(?::\s| — | - )/.exec(title);
  return head ? head[1] : title;
}

function routeOf(slug: string[]): string {
  return slug.length ? `/docs/${slug.join("/")}/` : "/docs/";
}

function slugOf(file: string): string[] | null {
  if (HIDDEN.has(file) || file.startsWith("site/") || file.startsWith(".")) return null;
  const dir = path.posix.dirname(file);
  const base = path.posix.basename(file, path.posix.extname(file));
  const tail = base.toLowerCase() === "readme" ? [] : [base.toLowerCase()];
  if (dir === ".") {
    if (file === "README.md") return [];
    if (file === "README.ko.md") return ["ko"];
    return ROOT_PAGES.includes(file) ? ["repo", ...tail] : null;
  }
  if (file.startsWith("docs/")) {
    const sub = dir === "docs" ? [] : dir.slice("docs/".length).split("/");
    const slug = [...sub, ...tail];
    // docs/README.md would be "/docs/", which is the repository README; "repo" and "ko" are taken too
    if (slug.length === 0 || slug[0] === "repo" || (slug.length === 1 && slug[0] === "ko")) {
      throw new Error(`site: ${file} has no route of its own (/docs/, /docs/ko/ and /docs/repo/ are taken); rename it or hide it in site/lib/docs.ts`);
    }
    return slug;
  }
  return ["repo", ...dir.split("/"), ...tail];
}

let cache: { docs: DocEntry[]; groups: DocGroup[] } | null = null;

function load(): { docs: DocEntry[]; groups: DocGroup[] } {
  if (cache && process.env.NODE_ENV === "production") return cache;
  const map = readDesignMap();
  const fixed = new Map(FIXED);
  const groups = [...HEAD_GROUPS, ...map.groups, ...TAIL_GROUPS];
  const groupRank = new Map(groups.map((g, i) => [g.id, i]));

  const entries: (DocEntry & { rank: number })[] = [];
  for (const file of listMarkdown()) {
    const slug = slugOf(file);
    if (!slug) continue;
    const dir = path.posix.dirname(file);
    const fallback = path.posix.basename(file) === "README.md" ? dir : path.posix.basename(file, ".md");
    const title = readTitle(file, fallback);
    const mapped = map.files.get(file);
    let group: string;
    let rank: number;
    let label = navTitle(file, title);
    if (fixed.has(file)) {
      group = fixed.get(file)!;
      rank = FIXED.findIndex(([f]) => f === file);
    } else if (mapped) {
      group = mapped.group;
      rank = mapped.rank;
      label = mapped.label;
    } else if (file.startsWith("docs/design/")) {
      console.warn(`site: ${file} is not in the map of ${DESIGN_MAP}; listed under "설계: 지도에 없는 문서"`);
      group = "design-unmapped";
      rank = 0;
    } else {
      group = file.startsWith("docs/") ? "more" : "repo";
      rank = FIXED.length;
    }
    entries.push({
      file,
      slug,
      route: routeOf(slug),
      title,
      navTitle: label,
      group,
      lang: file === "README.md" ? "en" : "ko",
      rank,
    });
  }
  if (!entries.some((e) => e.file === "README.md")) {
    throw new Error(`site: no README.md in ${REPO_ROOT} (REPO_ROOT must be the repository checkout)`);
  }
  for (const file of map.files.keys()) {
    if (!entries.some((e) => e.file === file)) console.warn(`site: ${DESIGN_MAP} maps ${file}, which is not in the repository`);
  }

  const routes = new Map<string, string>();
  for (const e of entries) {
    const other = routes.get(e.route);
    if (other) throw new Error(`site: ${other} and ${e.file} both map to ${e.route}`);
    routes.set(e.route, e.file);
  }

  entries.sort(
    (a, b) => groupRank.get(a.group)! - groupRank.get(b.group)! || a.rank - b.rank || (a.file < b.file ? -1 : a.file > b.file ? 1 : 0),
  );
  const docs: DocEntry[] = entries.map(({ rank: _rank, ...e }) => e);
  cache = { docs, groups: groups.filter((g) => docs.some((d) => d.group === g.id)) };
  return cache;
}

/** All rendered docs, in navigation order. Re-read on every call in development. */
export function getDocs(): DocEntry[] {
  return load().docs;
}

/** The navigation groups that hold at least one doc, in order. */
export function getGroups(): DocGroup[] {
  return load().groups;
}

export function findDocBySlug(slug: string[]): DocEntry | undefined {
  const key = slug.join("/");
  return getDocs().find((d) => d.slug.join("/") === key);
}

export function findDocByFile(file: string): DocEntry | undefined {
  return getDocs().find((d) => d.file === file);
}

/** The route of a file the site's own pages link to; the build stops when the file is gone. */
export function requireRoute(file: string): string {
  const d = findDocByFile(file);
  if (!d) throw new Error(`site: ${file} is linked from the site's own pages but is not in the repository (moved or renamed?)`);
  return d.route;
}

export function readDocSource(entry: DocEntry): string {
  return fs.readFileSync(path.join(REPO_ROOT, entry.file), "utf8");
}

/** The docs before and after this one in navigation order. */
export function neighbours(entry: DocEntry): { prev?: DocEntry; next?: DocEntry } {
  const docs = getDocs();
  const i = docs.findIndex((d) => d.file === entry.file);
  return { prev: i > 0 ? docs[i - 1] : undefined, next: i >= 0 && i < docs.length - 1 ? docs[i + 1] : undefined };
}
