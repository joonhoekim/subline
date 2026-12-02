#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Joonhoe Kim
# Render figures from docs/figures/ side by side in light and dark into one PNG.
# Usage: tools/figures/preview.sh OUT.png [NAME...]   (no NAME: every figure)
set -euo pipefail
out=$(realpath -m "$1"); shift
figs=$(cd "$(dirname "$0")/../../docs/figures" && pwd)
browser=$(command -v google-chrome || command -v chromium || command -v chromium-browser) || { echo "preview: needs Chrome or Chromium" >&2; exit 1; }
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
names=("$@"); [ ${#names[@]} -gt 0 ] || names=($(cd "$figs" && ls *.svg | sed 's/\.svg$//'))
rows=""
for n in "${names[@]}"; do
  [ -f "$figs/$n.svg" ] || { echo "preview: no $figs/$n.svg" >&2; exit 1; }
  rows+="<div class=r><code>$n</code><img src='file://$figs/$n.svg'></div>"
done
page="<!doctype html><meta charset=utf-8><style>body{margin:0;padding:16px;font:13px system-ui;background:#fff;color:#172120}@media (prefers-color-scheme:dark){body{background:#0e1413;color:#e3ebe9}}.r{display:inline-block;margin:8px;vertical-align:top}.r img{display:block;width:360px;margin-top:4px}</style>$rows"
echo "$page" > "$work/p.html"
h=$(( (${#names[@]} + 2) / 3 * 300 + 60 ))
"$browser" --headless=new --disable-gpu --no-sandbox --hide-scrollbars --allow-file-access-from-files --window-size=1180,$h --screenshot="$work/light.png" "file://$work/p.html" >/dev/null 2>&1
"$browser" --headless=new --disable-gpu --no-sandbox --hide-scrollbars --allow-file-access-from-files --blink-settings=preferredColorScheme=0 --force-dark-mode --window-size=1180,$h --screenshot="$work/dark.png" "file://$work/p.html" >/dev/null 2>&1
magick "$work/light.png" "$work/dark.png" -append "$out"
echo "$out"
