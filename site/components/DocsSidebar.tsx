// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import Link from "next/link";
import CurrentIntoView from "./CurrentIntoView";
import { getDocs, getGroups } from "@/lib/docs";

function NavList({ current }: { current: string }) {
  const docs = getDocs();
  return (
    <>
      {getGroups().map((g) => (
        <div className="nav-group" key={g.id}>
          <h2 className="nav-group-title" lang="ko">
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

export default function DocsSidebar({ current }: { current: string }) {
  return (
    <aside className="docs-sidebar">
      {/* wide screens: always open; narrow screens: a disclosure */}
      <nav aria-label="Documentation" className="docs-nav docs-nav-wide">
        <NavList current={current} />
      </nav>
      <details className="docs-nav-narrow">
        <summary>Documentation pages</summary>
        <nav aria-label="Documentation (menu)" className="docs-nav">
          <NavList current={current} />
        </nav>
      </details>
      <CurrentIntoView />
    </aside>
  );
}
