// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import { REPO_URL, withBase } from "@/lib/config";

export default function SiteFooter() {
  return (
    <footer className="site-footer">
      <p>
        GPL-3.0-or-later · <a href={withBase("/docs/repo/notice/")}>License and notices</a> ·{" "}
        <a href={withBase("/third-party-licenses.txt")}>Third-party licenses</a> · <a href={REPO_URL}>GitHub</a>
      </p>
    </footer>
  );
}
