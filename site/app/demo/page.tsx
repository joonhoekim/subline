// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import SiteHeader from "@/components/SiteHeader";
import type { Metadata } from "next";
import Show from "@/components/show/Show";

export const metadata: Metadata = {
  title: "See it move",
  description: "subline drawn plain: tap a label and the shell shows what it does.",
};

export default function DemoPage() {
  return (
    <>
      <SiteHeader />
      <main id="main" className="show-main">
        <Show full />
      </main>
    </>
  );
}
