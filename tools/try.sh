#!/bin/sh
# A headless subline of its own to look at by hand: start it, type and copy into it, see it, stop it.
# It never reaches the live session: it runs with SUBLINE_SOCKET and WAYLAND_DISPLAY unset in a
# runtime, config and state directory of its own, and every command below names its socket.
# The machine's apps and icons are there as in the session (XDG_DATA_* are left as they are);
# an app run on it has the instance's config and state, not the owner's (subline-settings writes).
#   tools/try.sh start [WxH] [--release] [--config FILE] [-- subline args]   (1600x1000)
#   tools/try.sh key down down enter ctrl+v super+v    keys by name or what they type
#   tools/try.sh copy TEXT                             on the clipboard, as an app copies it
#   tools/try.sh msg state                             subline msg, to this one
#   tools/try.sh shot [FILE] [X,Y,W,H]                 a screenshot, cut to the rectangle if given
#   tools/try.sh run COMMAND...                        an app on it, on a D-Bus of its own
#   tools/try.sh env                                   eval "$(tools/try.sh env)" to point a shell at it
#   tools/try.sh log | stop
# Japanese and Chinese convert with target/PROFILE/subline-ime and the engines of tools/dev/ime-data.sh:
# run that once, or set SUBLINE_IME_DATA.
# What it keeps (pid, directory, log, screenshots) is in target/try.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
STATE=$ROOT/target/try
mkdir -p "$STATE"

alive() {
    [ -f "$STATE/pid" ] && kill -0 "$(cat "$STATE/pid")" 2>/dev/null
}

need() {
    alive || { echo "try: none running (tools/try.sh start)" >&2; exit 1; }
    DIR=$(cat "$STATE/dir")
    BIN=$(cat "$STATE/bin")
    SOCK=$DIR/subline.$(basename "$(ls "$DIR"/wayland-? 2>/dev/null | head -1)").$(cat "$STATE/pid").sock
    [ -S "$SOCK" ] || { echo "try: no socket $SOCK" >&2; exit 1; }
    WAYLAND=$(basename "$(ls "$DIR"/wayland-? | head -1)")
}

case "${1:-}" in
start)
    shift
    if alive; then
        echo "try: already running (pid $(cat "$STATE/pid"), $(cat "$STATE/dir"))"
        exit 0
    fi
    size=1600x1000 bin=$ROOT/target/debug/subline config=
    while [ $# -gt 0 ]; do
        case "$1" in
        --release) bin=$ROOT/target/release/subline ;;
        --config) config=$2; shift ;;
        --) shift; break ;;
        *x*) size=$1 ;;
        *) echo "try: what is $1?" >&2; exit 2 ;;
        esac
        shift
    done
    [ -x "$bin" ] || { echo "try: no $bin (cargo build first)" >&2; exit 1; }
    dir=$(mktemp -d /tmp/sl-try.XXXX)
    mkdir -p "$dir/config/subline" "$dir/state"
    engines=${SUBLINE_IME_DATA:-$ROOT/target/ime-data/share/subline/ime}
    [ -n "$config" ] && cp "$config" "$dir/config/subline/config.toml"
    env -u SUBLINE_SOCKET -u WAYLAND_DISPLAY -u DISPLAY \
        XDG_RUNTIME_DIR="$dir" XDG_CONFIG_HOME="$dir/config" XDG_STATE_HOME="$dir/state" \
        RUST_LOG="${RUST_LOG:-subline=info}" SUBLINE_IME_DATA="$engines" \
        setsid "$bin" --headless="$size" "$@" > "$STATE/log" 2>&1 < /dev/null &
    echo $! > "$STATE/pid"
    echo "$dir" > "$STATE/dir"
    echo "$bin" > "$STATE/bin"
    i=0
    until ls "$dir"/subline.*.sock > /dev/null 2>&1; do
        i=$((i + 1))
        if [ $i -gt 100 ] || ! alive; then
            echo "try: it did not come up; tail of $STATE/log:" >&2
            tail -20 "$STATE/log" >&2
            exit 1
        fi
        sleep 0.1
    done
    need
    echo "try: running (pid $(cat "$STATE/pid"), $size, $WAYLAND in $DIR)"
    ;;
msg)
    shift
    need
    SUBLINE_SOCKET=$SOCK "$BIN" msg "$@"
    ;;
key)
    shift
    need
    SUBLINE_SOCKET=$SOCK "$BIN" msg key "$@"
    ;;
copy)
    need
    printf '%s' "$2" | env -u SUBLINE_SOCKET XDG_RUNTIME_DIR="$DIR" WAYLAND_DISPLAY="$WAYLAND" wl-copy
    ;;
shot)
    need
    file=$(realpath -m "${2:-$STATE/shot.png}")
    SUBLINE_SOCKET=$SOCK "$BIN" msg screenshot "$file"
    if [ -n "${3:-}" ]; then
        if command -v magick > /dev/null; then
            IFS=, read -r x y w h <<EOF
$3
EOF
            magick "$file" -crop "${w}x${h}+${x}+${y}" +repage "$file"
        else
            echo "try: no ImageMagick; the whole screen is kept" >&2
        fi
    fi
    echo "$file"
    ;;
run)
    shift
    need
    # The dev shell's GTK schemas: without them a GTK app ends at its first file or colour dialog.
    if [ -n "${SUBLINE_SCHEMAS:-}" ]; then
        export XDG_DATA_DIRS="$SUBLINE_SCHEMAS:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
    fi
    env -u SUBLINE_SOCKET -u DISPLAY XDG_RUNTIME_DIR="$DIR" WAYLAND_DISPLAY="$WAYLAND" \
        XDG_CONFIG_HOME="$DIR/config" XDG_STATE_HOME="$DIR/state" \
        setsid dbus-run-session -- "$@" >> "$STATE/run.log" 2>&1 < /dev/null &
    echo "try: $1 started (log $STATE/run.log)"
    ;;
env)
    need
    echo "export XDG_RUNTIME_DIR='$DIR' WAYLAND_DISPLAY='$WAYLAND' SUBLINE_SOCKET='$SOCK'; unset DISPLAY"
    ;;
log)
    tail -n "${2:-40}" "$STATE/log"
    ;;
stop)
    if alive; then
        pid=$(cat "$STATE/pid")
        kill "$pid"
        i=0
        while kill -0 "$pid" 2>/dev/null && [ $i -lt 30 ]; do
            sleep 0.1
            i=$((i + 1))
        done
        kill -0 "$pid" 2>/dev/null && kill -9 "$pid"
    fi
    [ -f "$STATE/dir" ] && rm -rf "$(cat "$STATE/dir")"
    rm -f "$STATE/pid" "$STATE/dir" "$STATE/bin"
    echo "try: stopped"
    ;;
*)
    sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
