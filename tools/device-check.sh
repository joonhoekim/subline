#!/bin/sh
# Checks the running subline session on this device (docs/testing.md): builds subline-check and
# runs `subline-check live` against the newest live socket in $XDG_RUNTIME_DIR.
#   tools/device-check.sh                  the quiet phase: reads only, safe while the owner works
#   tools/device-check.sh --intrusive      also drive it, at once (touches, keys, turns, blanks,
#                                          VTs, locks); a locked session is unlocked through
#                                          logind and locked again after
# The report and screenshots go to ~/subline-checks/<time>/ (report.md, report.json, *.png).
set -eu
repo=$(cd "$(dirname "$0")/.." && pwd)
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
cargo build --quiet --manifest-path "$repo/Cargo.toml" -p subline-check
case " $* " in
*" --intrusive "*)
    if [ ! -w /dev/uinput ] && ! sudo -n true 2>/dev/null; then
        echo "/dev/uinput is root's and sudo asks for a password: run tools/check/install.sh" >&2
        exit 2
    fi
    ;;
esac
exec "$repo/target/debug/subline-check" live "$@"
