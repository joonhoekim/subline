#!/bin/sh
# cargo's subline and subline-settings (target/PROFILE) copied to DIR, to run outside the dev shell:
# built in the dev shell, the compositor is given the rpath the package gives (nix/package.nix's postFixup), and the
# settings app its wrapper. tools/dev/swap.sh and tools/vm.sh use it.
#   tools/dev/copy-build.sh PROFILE DIR
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
built=$ROOT/target/$1
out=$2
mkdir -p "$out"
# A file the session runs cannot be written over: a new one goes in its place.
for bin in subline subline-settings; do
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
for bin in subline subline-settings; do
    mv -f "$out/$bin.new" "$out/$bin"
done
