#!/bin/sh
# Installs, updates and removes the subline session (docs/install.md). Run as yourself; it asks
# sudo for what it needs. What it does depends on the distribution:
#   Debian and its derivatives   install-debian.sh: builds this checkout and installs it
#   NixOS                        install-nixos.sh: switches to the flake that imports subline
#   tools/session/install.sh --help   the commands on this machine
# Exit status 3: installed, but not all of it took (the live session still runs the old build, or
# on NixOS some units failed to start).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
me=tools/session/install.sh

die() { echo "install.sh: $*" >&2; exit 1; }
not_restarted() { echo "install.sh: $*" >&2; exit 3; }

distro() {
    [ -r /etc/os-release ] || return 0
    # shellcheck disable=SC1091
    . /etc/os-release
    for id in ${ID:-} ${ID_LIKE:-}; do
        case $id in debian | nixos) echo "$id"; return ;; esac
    done
}

# The compositor of your seat session.
session_pid() {
    for pid in $(pgrep -u "$(id -u)" -x subline); do
        case $(tr '\0' ' ' <"/proc/$pid/cmdline") in *--drm*) echo "$pid"; return ;; esac
    done
}

# Restarts the live session in place into $1, the installed binary, unless it already runs it.
restart() {
    new=$(readlink -f "$1")
    run=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
    pid=$(session_pid)
    if [ -z "$pid" ]; then
        echo "no live subline session: the installed binary runs at the next login"
        return 0
    fi
    if [ "$(readlink "/proc/$pid/exe")" = "$new" ]; then
        echo "the session (pid $pid) already runs the installed binary"
        return 0
    fi
    for sock in "$run"/subline.*."$pid".sock; do break; done
    [ -S "$sock" ] || not_restarted "the session (pid $pid) has no IPC socket in $run: log in again for the installed binary"
    echo "restarting the session in place (pid $pid): apps close and come back"
    # The running image's own client speaks its protocol, also after a rollback.
    SUBLINE_SOCKET=$sock "/proc/$pid/exe" msg restart "$new" >/dev/null ||
        not_restarted "restart failed: see ~/.local/state/subline/session.log and journalctl --user -b; logging in again starts the installed binary"
    [ -e "/proc/$pid" ] || not_restarted "the session ended while restarting: log in again"
    [ "$(readlink "/proc/$pid/exe")" = "$new" ] || not_restarted "the session (pid $pid) still runs another binary than $new"
    echo "the session (pid $pid) runs the installed binary"
}

d=${SUBLINE_INSTALL_DISTRO:-$(distro)}
[ -n "$d" ] && [ -f "$here/install-$d.sh" ] ||
    die "not Debian or NixOS (/etc/os-release): see docs/install.md for what the session needs"
# shellcheck source=/dev/null
. "$here/install-$d.sh"
usage() { sed -n '1,/^[^#]/p' "$here/install-$d.sh" | sed '$d; s/^# \{0,1\}//'; }

case ${1:-} in
-h|--help|help) usage; exit ;;
esac
[ "$(id -u)" != 0 ] || die "run as yourself, not root: it builds as you and asks sudo itself"
case ${1:-} in
""|--*) install_all "$@" ;;
rollback) rollback ;;
uninstall) uninstall ;;
greeter) greeter "${2:-}" ;;
enable) enable_greetd ;;
disable) disable_greetd ;;
*) echo "install.sh: unknown command '$1'" >&2; usage >&2; exit 2 ;;
esac
