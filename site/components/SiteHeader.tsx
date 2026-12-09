// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import Link from "next/link";
import LanguageSwitch from "./LanguageSwitch";
import Logo from "./Logo";
import ThemeToggle from "./ThemeToggle";
import { REPO_URL, SITE_NAME, withBase } from "@/lib/config";
import { requireRoute, type Lang } from "@/lib/docs";

/** Where the language switch of a page goes: the same page in the other language. */
export interface OtherLanguage {
  lang: Lang;
  /** site route without base path */
  route: string;
  /** this page's heading ids -> the ids of the same headings there */
  anchors?: Record<string, string>;
}

const SWITCH: Record<Lang, { label: string; title: string }> = {
  en: { label: "English", title: "This page in English" },
  ko: { label: "한국어", title: "이 페이지를 한국어로" },
};

/** The documents the header links, in each language. */
const LINKS: Record<Lang, { docs: string; design: string; install: string }> = {
  en: { docs: "README.md", design: "docs/design.en.md", install: "docs/install.en.md" },
  ko: { docs: "README.ko.md", design: "docs/design.md", install: "docs/install.md" },
};

/**
 * The header. Its links go to the documents in the language of the page. A page that is in one
 * language only has no `other`, and no switch.
 */
export default function SiteHeader({ lang = "en", other }: { lang?: Lang; other?: OtherLanguage }) {
  const links = LINKS[lang];
  return (
    <header className="site-header">
      <div className="site-header-inner">
        <Link href="/" className="brand">
          <Logo />
          <span>{SITE_NAME}</span>
        </Link>
        <nav aria-label="Main" className="main-nav">
          <Link href={requireRoute(links.docs)}>Docs</Link>
          <Link href={requireRoute(links.design)}>Design</Link>
          <Link href={requireRoute(links.install)} className="nav-optional">
            Install
          </Link>
          <a href={REPO_URL}>GitHub</a>
        </nav>
        {other && (
          <LanguageSwitch
            href={withBase(other.route)}
            lang={other.lang}
            label={SWITCH[other.lang].label}
            title={SWITCH[other.lang].title}
            anchors={other.anchors}
          />
        )}
        <ThemeToggle />
      </div>
    </header>
  );
}
