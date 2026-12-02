// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import { figureSvg } from "@/lib/figures";

/** A figure from docs/figures/ (tools/figures/gen.py), inlined so it follows the site's theme. */
export default function Figure({ name, lang = "en" }: { name: string; lang?: "en" | "ko" }) {
  return <span className="fig-inline" dangerouslySetInnerHTML={{ __html: figureSvg(name, lang) }} />;
}
