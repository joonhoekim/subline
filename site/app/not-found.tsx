// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import SiteHeader from "@/components/SiteHeader";
import Link from "next/link";

export default function NotFound() {
  return (
    <>
      <SiteHeader />
      <main id="main" className="narrow-page">
        <h1>Page not found</h1>
        <p>
          That page does not exist (or moved). Try the <Link href="/docs/">documentation</Link> or the{" "}
          <Link href="/">home page</Link>.
        </p>
      </main>
    </>
  );
}
