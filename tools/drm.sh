#!/bin/sh
# subline alone on the device without logging in, for quick iterations (P5): the display manager
# (greetd or GDM) down, seatd up, subline on KMS. The real session comes from greetd (tools/session).
#   tools/drm.sh start [rotation] [command ...]       stop GDM, start seatd, run subline with commands
#   tools/drm.sh restart [rotation] [command ...]     run a new subline in the same session
#   tools/drm.sh stop                                 stop subline and seatd, start the display manager
# Logs go to $LOG_DIR (default /tmp/subline-drm). Run it over ssh: the screen goes dark while GNOME
# stops, and `stop` brings GNOME back if subline leaves the display unusable.
set -eu
LOG_DIR=${LOG_DIR:-/tmp/subline-drm}
BIN=${BIN:-$(dirname "$0")/../target/debug/subline}
mkdir -p "$LOG_DIR"

case "${1:-}" in
start)
    rotation=${2:-0}
    shift $(( $# < 2 ? $# : 2 ))
    sudo systemctl stop greetd gdm
    sleep 2
    sudo sh -c "/usr/sbin/seatd -g $(id -gn) > '$LOG_DIR/seatd.log' 2>&1 & echo \$! > '$LOG_DIR/seatd.pid'"
    sleep 1
    exec "$0" run "$rotation" "$@"
    ;;
restart)
    [ -f "$LOG_DIR/subline.pid" ] && kill "$(cat "$LOG_DIR/subline.pid")" 2>/dev/null || true
    sleep 1
    rotation=${2:-0}
    shift $(( $# < 2 ? $# : 2 ))
    exec "$0" run "$rotation" "$@"
    ;;
run)
    rotation=${2:-0}
    shift $(( $# < 2 ? $# : 2 ))
    LIBSEAT_BACKEND=seatd XDG_RUNTIME_DIR=/run/user/$(id -u) RUST_LOG=${RUST_LOG:-subline=debug} \
        setsid "$BIN" --drm --rotation="$rotation" "$@" > "$LOG_DIR/subline.log" 2>&1 &
    echo $! > "$LOG_DIR/subline.pid"
    sleep 2
    if kill -0 "$(cat "$LOG_DIR/subline.pid")" 2>/dev/null; then
        echo "subline running (pid $(cat "$LOG_DIR/subline.pid")), log $LOG_DIR/subline.log"
    else
        echo "subline exited:"; tail -20 "$LOG_DIR/subline.log"; exit 1
    fi
    ;;
stop)
    [ -f "$LOG_DIR/subline.pid" ] && kill "$(cat "$LOG_DIR/subline.pid")" 2>/dev/null || true
    sleep 1
    [ -f "$LOG_DIR/seatd.pid" ] && sudo kill "$(cat "$LOG_DIR/seatd.pid")" 2>/dev/null || true
    rm -f "$LOG_DIR/subline.pid" "$LOG_DIR/seatd.pid"
    dm=$(systemctl is-enabled greetd >/dev/null 2>&1 && echo greetd || echo gdm)
    sudo systemctl start "$dm"
    echo "$dm started"
    ;;
*)
    sed -n '2,6p' "$0"; exit 2
    ;;
esac
