// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import SiteHeader from "@/components/SiteHeader";
import type { Metadata } from "next";
import Try from "@/components/try/Try";

export const metadata: Metadata = {
  title: "Try",
  description: "subline on the screen in front of you: the grid, the overview and the edges, by finger, mouse or keys.",
};

export default function TryPage() {
  return (
    <>
      <SiteHeader />
      <main id="main" className="try-main">
        <Try />
      </main>
    </>
  );
}
