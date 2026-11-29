// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import type { TocItem } from "@/lib/markdown";

function List({ items, lang }: { items: TocItem[]; lang?: string }) {
  return (
    <ul lang={lang}>
      {items.map((t) => (
        <li key={t.id} className={t.depth === 3 ? "toc-sub" : undefined}>
          <a href={`#${t.id}`}>{t.text}</a>
        </li>
      ))}
    </ul>
  );
}

export function TocAside({ items, lang }: { items: TocItem[]; lang?: string }) {
  if (items.length < 2) return null;
  return (
    <aside className="toc-aside">
      <nav aria-label="On this page" className="toc">
        <h2 className="toc-title">On this page</h2>
        <List items={items} lang={lang} />
      </nav>
    </aside>
  );
}

export function TocInline({ items, lang }: { items: TocItem[]; lang?: string }) {
  if (items.length < 2) return null;
  return (
    <details className="toc-inline">
      <summary>On this page</summary>
      <nav aria-label="On this page (inline)" className="toc">
        <List items={items.filter((t) => t.depth === 2)} lang={lang} />
      </nav>
    </details>
  );
}
