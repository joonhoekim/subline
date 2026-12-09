// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
"use client";

/**
 * The link to this page in the other language. `anchors` maps each heading id of this page to
 * the id of the heading at the same place in the other language's document: with one of them
 * in the address, the link goes to that heading.
 */
export default function LanguageSwitch({
  href,
  lang,
  label,
  title,
  anchors,
}: {
  href: string;
  lang: string;
  label: string;
  title: string;
  anchors?: Record<string, string>;
}) {
  return (
    <a
      className="lang-switch"
      href={href}
      lang={lang}
      hrefLang={lang}
      title={title}
      onClick={(e) => {
        let id = window.location.hash.slice(1);
        try {
          id = decodeURIComponent(id);
        } catch {
          /* not an encoded id: taken as it is */
        }
        const to = anchors && Object.hasOwn(anchors, id) ? anchors[id] : undefined;
        if (to) e.currentTarget.href = `${href}#${encodeURIComponent(to)}`;
      }}
    >
      {label}
    </a>
  );
}
