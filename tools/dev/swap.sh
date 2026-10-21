#!/bin/sh
# The working tree's subline in the live session without installing it: a release build is copied
# to $XDG_STATE_HOME/subline/dev/subline-<commit>[-dirty], given the rpath the package gives on
# NixOS (nix/package.nix's postFixup), and the session restarts into it in place (same PID, the
# login session stays, session restore opens the apps again). Logging in again runs the installed
# one. The session must already know `restart <binary>`: once, install a build that has it.
#   tools/dev/swap.sh            build, copy, restart into it
#   tools/dev/swap.sh --no-build the last release build as it is
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"
nixos=false
[ -e /etc/NIXOS ] && nixos=true
if $nixos && [ -z "${SUBLINE_RPATH:-}" ]; then
    exec nix develop "$ROOT" -c "$0" "$@"
fi
[ "${1:-}" = --no-build ] || cargo build --release -p subline

rev=$(git rev-parse --short HEAD)
git diff --quiet HEAD -- 2>/dev/null || rev=$rev-dirty-$(date +%H%M%S)
dev=${XDG_STATE_HOME:-$HOME/.local/state}/subline/dev
mkdir -p "$dev"
chmod go-w "$dev"
out=$dev/subline-$rev
# A file the session runs cannot be written over: a new one goes in its place.
cp target/release/subline "$out.new"
if $nixos; then
    patchelf --add-rpath "$SUBLINE_RPATH" "$out.new"
fi
chmod 755 "$out.new"
mv -f "$out.new" "$out"

target/release/subline msg restart "$out"
sock=${SUBLINE_SOCKET:-}
pid=${sock%.sock}
pid=${pid##*.}
running=
if [ -n "$pid" ] && [ -e "/proc/$pid/exe" ]; then
    running=$(readlink "/proc/$pid/exe")
    echo "running: $running (pid $pid)"
fi
# The three newest stay, and whatever runs.
ls -t "$dev"/subline-* 2>/dev/null | tail -n +4 | while read -r old; do
    [ "$old" = "$running" ] || rm -f "$old"
done
