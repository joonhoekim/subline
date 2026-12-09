# Project website

The website for this repository: a [Next.js](https://nextjs.org/) (App Router, TypeScript) site exported as static files
for GitHub Pages. Like the rest of the repository, the site code and the page text are GPL-3.0-or-later (see
[`LICENSE`](../LICENSE)).

**The Markdown in the repository is the only source.** Pages are rendered at build time; nothing is copied into `site/`:

| Source | Route |
|---|---|
| `README.md` (English) | `/docs/` (overview) |
| `README.ko.md` | `/docs/ko/` |
| `docs/<path>.md`, every file, picked up automatically | `/docs/<path>/` |
| `docs/<path>.en.md`, the English of `docs/<path>.md` | `/docs/en/<path>/` |
| `AGENTS.md` | `/docs/repo/agents/` |
| `<dir>/README.md` and `<dir>/<NAME>.md` outside `docs/` | `/docs/repo/<dir>/`, `/docs/repo/<dir>/<name>/` |

The landing page `/` is written in [`app/page.tsx`](app/page.tsx) in English: a short pitch, the three ideas (the grid,
gestures, one program) with their figures from `docs/figures/` (see [`tools/figures/gen.py`](../tools/figures/gen.py)), and a short English
version of the principles in `docs/design.md`. When those change, change the page too.

Which files exist is asked of git (tracked files and new files that are not ignored). The documents under `docs/` are
written in Korean (`x.md`) with their English beside them (`x.en.md`); a page says which it is (`lang`), and the header's
language switch goes to the same page in the other language, at the heading the address names. A page puts its own
header first for that; one without a translation has no switch. The navigation of a page lists the documents in that page's language, and a document without a
translation (`AGENTS.md`) in the one it has. The site's own frame (header, footer, buttons) is English; the header's links go to
the documents in the language of the page.

[`lib/docs.ts`](lib/docs.ts) holds the navigation groups and order. The design documents (`docs/design/*.md`) are
grouped and ordered by the map in `docs/design.md` (its `## 설계 문서` section: a bold line names a group, the links
under it are its documents, the link text is the label in the navigation), so a new design document needs no change
here: put it in that map. The English navigation is read the same way from `docs/design.en.md` (`## Design documents`),
and the two maps hold the same groups in the same order. One missing from the map is still rendered, under a group of its own, with a warning in the
build. The build stops when the map's section is gone or holds no groups.

Relative links between rendered files become site routes (anchors kept, GitHub-style heading ids); links to any other
repository file go to its GitHub page. Images that Markdown references by relative path are copied to `public/_repo/`
by `scripts/copy-doc-assets.mjs` before each build. `scripts/third-party-licenses.mjs` writes
`public/third-party-licenses.txt` (the license files of the site's production dependencies, linked from the footer)
before each build.

## Develop

Node.js 20.9 or newer (the workflow uses the current LTS).

```sh
cd site
corepack enable    # once: provides the pnpm version pinned in package.json
pnpm install
pnpm run dev        # http://localhost:3000; edits to the Markdown show on reload
pnpm run typecheck
```

## Build and check

```sh
PAGES_BASE_PATH=/subline pnpm run build    # static site in site/out/
PAGES_BASE_PATH=/subline pnpm run check    # every document has a page and its English; links, anchors, images resolve
```

`check` also verifies that links to repository files on GitHub name paths that exist. Other build-time variables:
`REPO_URL` (default `https://github.com/joonhoekim/subline`) and `REPO_BRANCH` (default `main`) for links to files,
`REPO_ROOT` (default: the parent of `site/`).

## Deploy

[`.github/workflows/pages.yml`](../.github/workflows/pages.yml) builds and checks `site/` on every push to `main` and on
pull requests that touch the documentation or the site, and publishes `site/out` with the official Pages actions
(`configure-pages` supplies the base path) from `main` or by hand (Actions, "Website", Run workflow). It needs
Settings, Pages, Source: **GitHub Actions**; until Pages is enabled the workflow only builds and checks the site.
