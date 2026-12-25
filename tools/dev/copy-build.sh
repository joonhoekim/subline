#!/bin/sh
# cargo's subline, subline-settings and subline-ime (target/PROFILE) copied to DIR, to run outside the
# dev shell: built in the dev shell, the compositor is given the rpath the package gives
# (nix/package.nix's postFixup), and the settings app its wrapper. tools/dev/swap.sh and tools/vm.sh
# use it.
#   tools/dev/copy-build.sh PROFILE DIR [ENGINES]
# ENGINES: where subline-ime finds its engines unless SUBLINE_IME_DATA says otherwise.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
built=$ROOT/target/$1
out=$2
engines=${3:-}
mkdir -p "$out"
# A file the session runs cannot be written over: a new one goes in its place.
for bin in subline subline-settings subline-ime; do
    cp "$built/$bin" "$out/$bin.new"
    chmod 755 "$out/$bin.new"
done
if [ -n "${SUBLINE_RPATH:-}" ]; then
    patchelf --add-rpath "$SUBLINE_RPATH" "$out/subline.new"
    # What the package's wrapper gives the settings app: without GTK's schemas a colour dialog aborts.
    mv -f "$out/subline-settings.new" "$out/.subline-settings-unwrapped"
    printf '#!/bin/sh\nexport XDG_DATA_DIRS="%s${XDG_DATA_DIRS:+:$XDG_DATA_DIRS}"\nexec "$(dirname "$(readlink -f "$0")")/.subline-settings-unwrapped" "$@"\n' "$SUBLINE_SCHEMAS" > "$out/subline-settings.new"
    chmod 755 "$out/subline-settings.new"
fi
if [ -n "$engines" ]; then
    mv -f "$out/subline-ime.new" "$out/.subline-ime-unwrapped"
    # No program but the shell: the compositor starts it without PATH.
    printf '#!/bin/sh\nexport SUBLINE_IME_DATA="${SUBLINE_IME_DATA:-%s}"\nexec "${0%%/*}/.subline-ime-unwrapped" "$@"\n' "$engines" > "$out/subline-ime.new"
    chmod 755 "$out/subline-ime.new"
fi
for bin in subline subline-settings subline-ime; do
    mv -f "$out/$bin.new" "$out/$bin"
done
