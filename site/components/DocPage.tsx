// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import Link from "next/link";
import DocsSidebar from "./DocsSidebar";
import { TocAside, TocInline } from "./Toc";
import PanelToggles from "./PanelToggles";
import FootnotePopover from "./FootnotePopover";
import { githubUrl } from "@/lib/config";
import { neighbours, otherLanguage, readDocSource, type DocEntry } from "@/lib/docs";
import { headings, renderMarkdown } from "@/lib/markdown";
import SiteHeader, { type OtherLanguage } from "./SiteHeader";

export async function renderDoc(entry: DocEntry) {
  return renderMarkdown(readDocSource(entry), entry.file, entry.title, entry.lang);
}

/**
 * Where the header's switch goes from a document: the same document in the other language, and
 * its headings by place (the two documents' headings correspond one to one, in the same order).
 */
function switchTarget(entry: DocEntry): OtherLanguage | undefined {
  const other = otherLanguage(entry);
  if (!other) return undefined;
  const ours = headings(entry.file);
  const theirs = headings(other.file);
  const anchors = ours.length === theirs.length ? Object.fromEntries(ours.map((h, i) => [h.id, theirs[i].id])) : undefined;
  return { lang: other.lang, route: other.route, anchors };
}

export default async function DocPage({ entry }: { entry: DocEntry }) {
  const doc = await renderDoc(entry);
  const { prev, next } = neighbours(entry);
  return (
    <>
      <SiteHeader lang={entry.lang} other={switchTarget(entry)} />
      <div className="docs-layout">
        <DocsSidebar current={entry.route} lang={entry.lang} />
        <main id="main" className="doc-main">
          <article className="doc">
            <PanelToggles hasToc={doc.toc.length >= 2} />
            <p className="doc-path">
              <a href={githubUrl(entry.file)}>{entry.file}</a>
            </p>
            <h1 lang={entry.lang}>{doc.title}</h1>
            <TocInline items={doc.toc} lang={entry.lang} />
            <div className="prose" lang={entry.lang} dangerouslySetInnerHTML={{ __html: doc.html }} />
            <FootnotePopover key={entry.route} route={entry.route} />
            <nav className="pager" aria-label="Previous and next page">
              {prev ? (
                <Link href={prev.route} className="pager-prev" rel="prev">
                  <span className="pager-dir">Previous</span>
                  <span className="pager-title" lang={prev.route === "/docs/" ? "en" : prev.lang}>
                    {prev.route === "/docs/" ? "Overview" : prev.navTitle}
                  </span>
                </Link>
              ) : (
                <span />
              )}
              {next && (
                <Link href={next.route} className="pager-next" rel="next">
                  <span className="pager-dir">Next</span>
                  <span className="pager-title" lang={next.lang}>
                    {next.navTitle}
                  </span>
                </Link>
              )}
            </nav>
            <p className="doc-source">
              <a href={githubUrl(entry.file)}>View this page&apos;s Markdown on GitHub</a>
            </p>
          </article>
        </main>
        <TocAside items={doc.toc} lang={entry.lang} />
      </div>
    </>
  );
}
