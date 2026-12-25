#!/bin/sh
# Prints the directory a cargo-built subline-ime is to find its engines in (SUBLINE_IME_DATA), or
# nothing where there are none: the variable's own, what nix/ime-data.nix builds (kept from nix's
# garbage collection by target/ime-data), or what install.sh put on Debian.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
if [ -n "${SUBLINE_IME_DATA:-}" ]; then
    echo "$SUBLINE_IME_DATA"
elif command -v nix > /dev/null; then
    mkdir -p "$ROOT/target"
    data=$(nix build --option warn-dirty false --out-link "$ROOT/target/ime-data" --print-out-paths "$ROOT#ime-data")
    echo "$data/share/subline/ime"
elif [ -d /usr/local/share/subline/ime ]; then
    echo /usr/local/share/subline/ime
fi
