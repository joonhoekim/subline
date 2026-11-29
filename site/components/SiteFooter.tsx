// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import { REPO_URL, githubUrl, withBase } from "@/lib/config";

export default function SiteFooter() {
  return (
    <footer className="site-footer">
      <p>
        subline, its documentation and this site are licensed under GPL-3.0-or-later; see{" "}
        <a href={githubUrl("LICENSE")}>LICENSE</a>. Source on <a href={REPO_URL}>GitHub</a>. This site is built with
        open-source packages: <a href={withBase("/third-party-licenses.txt")}>third-party licenses</a>.
      </p>
    </footer>
  );
}
