// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import Link from "next/link";
import CurrentIntoView from "./CurrentIntoView";
import { getGroups, getNav, type Lang } from "@/lib/docs";

function NavList({ current, lang }: { current: string; lang: Lang }) {
  const docs = getNav(lang);
  return (
    <>
      {getGroups(lang).map((g) => (
        <div className="nav-group" key={g.id}>
          <h2 className="nav-group-title" lang={lang}>
            {g.label}
          </h2>
          <ul>
            {docs
              .filter((d) => d.group === g.id)
              .map((d) => (
                <li key={d.route}>
                  <Link
                    href={d.route}
                    aria-current={d.route === current ? "page" : undefined}
                    title={d.navTitle === d.title ? undefined : d.title}
                    lang={d.route === "/docs/" ? "en" : d.lang}
                  >
                    {d.route === "/docs/" ? "Overview" : d.navTitle}
                  </Link>
                </li>
              ))}
          </ul>
        </div>
      ))}
    </>
  );
}

export default function DocsSidebar({ current, lang }: { current: string; lang: Lang }) {
  return (
    <aside className="docs-sidebar">
      {/* wide screens: always open; narrow screens: a disclosure */}
      <nav aria-label="Documentation" className="docs-nav docs-nav-wide">
        <NavList current={current} lang={lang} />
      </nav>
      <details className="docs-nav-narrow">
        <summary>Documentation pages</summary>
        <nav aria-label="Documentation (menu)" className="docs-nav">
          <NavList current={current} lang={lang} />
        </nav>
      </details>
      <CurrentIntoView />
    </aside>
  );
}
