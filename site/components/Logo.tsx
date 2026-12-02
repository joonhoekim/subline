// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import fs from "node:fs";
import path from "node:path";
import { REPO_ROOT } from "@/lib/config";

// The project's mark, drawn like subline's app icons (a dot grid, tools/icons/gen.py): a cell
// with its tiles, and under it a line, the sub line beside the main one. Read at build time from
// the file the generator writes; app/icon.svg is the same file.
const MARK = fs
  .readFileSync(path.join(REPO_ROOT, "tools/icons/subline.svg"), "utf8")
  .replace(/<svg [^>]*>/, (tag) =>
    tag.replace(/\s(?:width|height)="\d+"/g, "").replace("<svg ", '<svg aria-hidden="true" focusable="false" '),
  );

export default function Logo({ size = 24 }: { size?: number }) {
  return (
    <span className="logo" style={{ width: size, height: size }} dangerouslySetInnerHTML={{ __html: MARK }} />
  );
}
