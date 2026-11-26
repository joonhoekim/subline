#!/bin/sh
# The working tree's subline in the live session without installing it: a release build of the
# compositor and the settings app is copied to $XDG_STATE_HOME/subline/dev/<commit>[-dirty-<time>]/,
# the compositor given the rpath the package gives on NixOS (nix/package.nix's postFixup), and the
# session restarts into it in place (same PID, the login session stays, session restore opens the
# apps again). The session puts that directory first on PATH, so the settings app and `subline msg`
# it starts are the same build. Logging in again runs the installed one. The session must already
# know `restart <binary>`: once, install a build that has it.
#   tools/dev/swap.sh            build, copy, restart into it
#   tools/dev/swap.sh --no-build the last release build as it is
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"
nixos=false
[ -e /etc/NIXOS ] && nixos=true
if $nixos && { [ -z "${SUBLINE_RPATH:-}" ] || [ -z "${SUBLINE_SCHEMAS:-}" ]; }; then
    exec nix develop "$ROOT" -c "$0" "$@"
fi
[ "${1:-}" = --no-build ] || cargo build --release -p subline -p subline-settings

rev=$(git rev-parse --short HEAD)
git diff --quiet HEAD -- 2>/dev/null || rev=$rev-dirty-$(date +%H%M%S)
dev=${XDG_STATE_HOME:-$HOME/.local/state}/subline/dev
mkdir -p "$dev"
chmod go-w "$dev"
mkdir -p "$dev/$rev"
chmod 755 "$dev/$rev"
out=$dev/$rev/subline
# A file the session runs cannot be written over: a new one goes in its place.
for bin in subline subline-settings; do
    cp "target/release/$bin" "$dev/$rev/$bin.new"
    chmod 755 "$dev/$rev/$bin.new"
done
if $nixos; then
    patchelf --add-rpath "$SUBLINE_RPATH" "$out.new"
    # What the package's wrapper gives the settings app: without GTK's schemas a colour dialog aborts.
    mv -f "$dev/$rev/subline-settings.new" "$dev/$rev/.subline-settings-unwrapped"
    printf '#!/bin/sh\nexport XDG_DATA_DIRS="%s${XDG_DATA_DIRS:+:$XDG_DATA_DIRS}"\nexec "%s" "$@"\n' "$SUBLINE_SCHEMAS" "$dev/$rev/.subline-settings-unwrapped" > "$dev/$rev/subline-settings.new"
    chmod 755 "$dev/$rev/subline-settings.new"
fi
for bin in subline subline-settings; do
    mv -f "$dev/$rev/$bin.new" "$dev/$rev/$bin"
done

target/release/subline msg restart "$out"
sock=${SUBLINE_SOCKET:-}
pid=${sock%.sock}
pid=${pid##*.}
running=
if [ -n "$pid" ] && [ -e "/proc/$pid/exe" ]; then
    running=$(readlink "/proc/$pid/exe")
    echo "running: $running (pid $pid)"
fi
# The three newest stay, and whatever runs; single files are from before the directories.
ls -td "$dev"/*/ 2>/dev/null | tail -n +4 | while read -r old; do
    [ "${old%/}/subline" = "$running" ] || rm -rf "${old%/}"
done
for old in "$dev"/subline-*; do
    [ -f "$old" ] && [ "$old" != "$running" ] && rm -f "$old"
done
true
