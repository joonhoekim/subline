#!/usr/bin/env bash
# Checks `subline-check inject` against a libinput reader of its own, with no session involved:
# the devices are made --isolated, which the udev rule (tools/check/install.sh) puts on a seat no
# compositor runs on. Stops before injecting anything if a running subline opened them anyway.
#   tools/check/inject-selftest.sh [path/to/subline-check]
set -u
repo=$(cd "$(dirname "$0")/../.." && pwd)
bin=${1:-$repo/target/debug/subline-check}
dir=$(mktemp -d /tmp/sl-inject.XXXX)
trap 'rm -rf "$dir"' EXIT
fail() { echo "FAIL: $*"; exit 1; }

mkfifo "$dir/in"
"$bin" inject --isolated serve <"$dir/in" >"$dir/out" 2>"$dir/err" &
injector=$!
exec 7>"$dir/in"
for _ in $(seq 50); do [ -s "$dir/out" ] && break; sleep 0.1; done
ready=$(head -1 "$dir/out")
touch=$(echo "$ready" | python3 -c 'import json,sys; print(json.load(sys.stdin)["touch_node"])') || fail "injector did not start: $(cat "$dir/err")"
keyboard=$(echo "$ready" | python3 -c 'import json,sys; print(json.load(sys.stdin)["keyboard_node"])')
echo "devices: $ready"
udevadm settle -t 5
udevadm info "$touch" | grep -q "ID_SEAT=seat-subline-check" || fail "$touch is not on the isolated seat; run tools/check/install.sh"
udevadm info "$touch" | grep -q "ID_INPUT_TOUCHSCREEN=1" || fail "udev does not take $touch for a touchscreen"
for pid in $(pgrep -x subline); do
    if sudo -n ls -l "/proc/$pid/fd" 2>/dev/null | grep -qE "$(basename "$touch")\$|$(basename "$keyboard")\$"; then
        exec 7>&-
        fail "subline $pid opened the isolated devices; nothing injected"
    fi
done

stdbuf -oL libinput debug-events --show-keycodes --device "$touch" --device "$keyboard" >"$dir/li" 2>&1 7>&- &
reader=$!
for _ in $(seq 50); do grep -q DEVICE_ADDED "$dir/li" 2>/dev/null && break; sleep 0.1; done
sleep 0.3

trace="$repo/traces/edge-bottom-home-1.jsonl"
cat >"$dir/tap.jsonl" <<'EOF'
{"subline_trace":1,"device":"selftest","size_mm":null}
{"t_us":0,"type":"down","slot":0,"x":0.25,"y":0.5}
{"t_us":0,"type":"frame"}
{"t_us":60000,"type":"up","slot":0}
{"t_us":60000,"type":"frame"}
EOF
send() { echo "$1" >&7; }
send "{\"play\":\"$dir/tap.jsonl\"}"
send "{\"play\":\"$trace\"}"
send '{"keys":["alt+F11"]}'
send '{"text":"Hi 1+2"}'
exec 7>&-
wait $injector
sleep 0.3
kill $reader 2>/dev/null
wait $reader 2>/dev/null

replies=$(tail -n +2 "$dir/out" | tr '\n' ' ')
[ "$replies" = "ok ok ok ok " ] || fail "replies: $replies $(cat "$dir/err")"
downs=$(grep -c TOUCH_DOWN "$dir/li")
ups=$(grep -c TOUCH_UP "$dir/li")
[ "$downs" = 2 ] && [ "$ups" = 2 ] || fail "$downs downs and $ups ups, want 2 each"
grep TOUCH_DOWN "$dir/li" | head -1 | grep -q "25.00/50.00" || fail "the tap is not at 25%/50%: $(grep TOUCH_DOWN "$dir/li" | head -1)"
# The trace's own length against the time libinput saw between its first touch and its lift.
want=$(python3 -c "import json,sys; e=[json.loads(l) for l in open(sys.argv[1])][1:]; print((e[-1]['t_us']-e[0]['t_us'])/1e6)" "$trace")
got=$(grep -E "TOUCH_(DOWN|UP)" "$dir/li" | sed -n '3p;4p' | sed -E 's/.*\+([0-9.]+)s.*/\1/' | paste -sd' ' | awk '{print $2-$1}')
python3 -c "import sys; w,g=float(sys.argv[1]),float(sys.argv[2]); sys.exit(0 if abs(g-w) <= 0.05*w+0.01 else 1)" "$want" "$got" || fail "the trace took $got s, recorded $want s"
keys=$(grep KEYBOARD_KEY "$dir/li" | grep pressed | sed -E 's/.*(KEY_[A-Z0-9]+).*/\1/' | paste -sd' ')
[ "$keys" = "KEY_LEFTALT KEY_F11 KEY_LEFTSHIFT KEY_H KEY_I KEY_SPACE KEY_1 KEY_LEFTSHIFT KEY_EQUAL KEY_2" ] || fail "keys: $keys (a remapper such as kanata or keyd that grabs every keyboard takes them: exclude \"subline-check isolated keyboard\" in its config)"
echo "ok: tap at 25%/50%, a recorded trace in ${got}s (recorded ${want}s), keys $keys"
