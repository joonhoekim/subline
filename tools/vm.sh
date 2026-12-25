#!/usr/bin/env bash
# The working tree's subline as the login session of a NixOS machine in a window (QEMU, nix/vm.nix):
# real KMS, libinput, logind, PAM and login screen, with nothing of the live session touched. Needs
# nix and /dev/kvm.
#   tools/vm.sh [--release] [--no-build] [--size WxH] [--headless]
#                              build, and start the machine; one that runs restarts into the build
#   tools/vm.sh msg state      subline msg, to the session in it
#   tools/vm.sh ssh [COMMAND]  a shell in it (dev, password dev, sudo without one)
#   tools/vm.sh shot [FILE]    a screenshot
#   tools/vm.sh key lang2      keys pressed on its keyboard, by QEMU's names: ctrl-alt-f2 together
#   tools/vm.sh stop | reset   shut down; and forget its disk (its home, with subline's settings)
#   tools/vm.sh drm-check [args of tools/drm-check.sh]
#                              the DRM check in a machine of its own, without a window
# While the pointer is over the window the machine has the keyboard, Super included. What it keeps
# (disk, key, logs) is in $XDG_STATE_HOME/subline/vm; the DRM check starts from nothing, in target.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
STATE=${XDG_STATE_HOME:-$HOME/.local/state}/subline/vm
KEY=$STATE/key

alive() { [[ -f $STATE/pid ]] && kill -0 "$(cat "$STATE/pid")" 2>/dev/null; }

need() { alive || { echo "vm: none running (tools/vm.sh)" >&2; exit 1; }; }

in_vm() {
    ssh -F /dev/null -i "$KEY" -p "$(cat "$STATE/port")" -o IdentitiesOnly=yes -o BatchMode=yes \
        -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR \
        -o ConnectTimeout=10 dev@127.0.0.1 "$@"
}

# The session's own socket, for `subline msg` from outside it.
msg() {
    # shellcheck disable=SC2016
    in_vm 'SUBLINE_SOCKET=$(ls -t "$XDG_RUNTIME_DIR"/subline.wayland-*.sock 2>/dev/null | head -1) exec subline msg '"${*@Q}"
}

# Keys pressed one after another on the machine's keyboard, through QEMU (QMP).
press() {
    python3 - "$STATE/qmp" "$@" <<'PY'
import json, socket, sys, time
qmp = socket.socket(socket.AF_UNIX)
qmp.connect(sys.argv[1])
replies = qmp.makefile()
def ask(command, **arguments):
    qmp.sendall(json.dumps({"execute": command, "arguments": arguments}).encode() + b"\n")
    while True:
        reply = json.loads(replies.readline())
        if "error" in reply:
            sys.exit("vm: " + reply["error"]["desc"])
        if "return" in reply:
            return
replies.readline()
ask("qmp_capabilities")
for keys in sys.argv[2:]:
    keys = [{"type": "qcode", "data": key} for key in keys.split("-")]
    ask("send-key", keys=keys, **{"hold-time": 30})
    time.sleep(0.06)
PY
}

free_port() {
    local port
    for port in $(seq 2230 2299); do
        (exec 3<> "/dev/tcp/127.0.0.1/$port") 2>/dev/null || { echo "$port"; return; }
    done
    return 1
}

# boot KERNEL_PARAMS QEMU_OPTIONS...
boot() {
    local params=$1 machine host
    shift
    machine=$(nix build --option warn-dirty false --no-link --print-out-paths "$ROOT#vm")
    [[ -f $KEY ]] || ssh-keygen -q -t ed25519 -N '' -C subline-vm -f "$KEY"
    mkdir -p "$STATE/share/host"
    cp "$KEY.pub" "$STATE/share/key.pub"
    rm -f "$STATE"/share/host/* "$STATE/qmp"
    for host in /run/current-system/sw "/etc/profiles/per-user/$(id -un)"; do
        [[ $(readlink -f "$host") != /nix/store/* ]] || ln -s "$(readlink -f "$host")" "$STATE/share/host/$(basename "$host")"
    done
    free_port > "$STATE/port"
    SUBLINE_VM_SHARE=$STATE/share SUBLINE_VM_TREE=$ROOT NIX_DISK_IMAGE=$STATE/disk.qcow2 \
        QEMU_NET_OPTS="hostfwd=tcp:127.0.0.1:$(cat "$STATE/port")-:22" QEMU_KERNEL_PARAMS=$params \
        setsid "$machine/bin/run-subline-vm-vm" -qmp "unix:$STATE/qmp,server=on,wait=off" "$@" \
        > "$STATE/log" 2>&1 < /dev/null &
    echo $! > "$STATE/pid"
    local _
    for _ in $(seq 120); do
        in_vm true 2>/dev/null && return
        alive || { echo "vm: it ended at once:" >&2; tail -n 20 "$STATE/log" >&2; exit 1; }
        sleep 0.5
    done
    echo "vm: no answer from it, see $STATE/log" >&2
    exit 1
}

stop() {
    alive || return 0
    in_vm sudo systemctl poweroff 2>/dev/null || true
    local _
    for _ in $(seq 40); do alive || return 0; sleep 0.5; done
    kill "$(cat "$STATE/pid")"
}

case "${1:-}" in
msg) need; shift; msg "$@"; exit ;;
ssh) need; shift; in_vm "$@"; exit ;;
key) need; shift; press "$@"; exit ;;
shot)
    need
    out=${2:-$STATE/shot.png}
    msg screenshot /tmp/shot.png > /dev/null
    in_vm cat /tmp/shot.png > "$out"
    echo "$out"
    exit ;;
stop) stop; exit ;;
reset) stop; rm -f "$STATE/disk.qcow2"; exit ;;
esac

# The machine is NixOS whatever this computer is: what runs in it is built in the dev shell.
if [[ -z ${SUBLINE_RPATH:-} || -z ${SUBLINE_SCHEMAS:-} ]]; then
    exec nix develop --option warn-dirty false "$ROOT" -c "$0" "$@"
fi
mkdir -p "$STATE"

if [[ ${1:-} == drm-check ]]; then
    shift
    STATE=$ROOT/target/vm-check
    mkdir -p "$STATE/share/out"
    cargo build -p subline -p subline-check
    suite=$(cargo test -p subline --test drm --no-run --message-format=json | jq -r 'select(.executable and .target.name == "drm") | .executable')
    alive && { echo "vm: a DRM check is running already" >&2; exit 1; }
    rm -f "$STATE/disk.qcow2"
    trap stop EXIT
    # Text mode: no session of its own beside the one checked. And no card, whose connector would take
    # the name Virtual-1.
    boot systemd.unit=multi-user.target -vga none -display none
    in_vm "sudo mkdir -p $(printf %q "$(dirname "$ROOT")") && sudo ln -sfn /srv/tree $(printf %q "$ROOT")"
    out=$(date +%Y%m%d-%H%M%S)
    status=0
    in_vm "cd $(printf %q "$ROOT") && LD_LIBRARY_PATH=$(printf %q "$LD_LIBRARY_PATH") SUBLINE_DRM_CHECK_SUITE=$(printf %q "$suite") tools/drm-check.sh --out /srv/subline/out/$out ${*@Q}" || status=$?
    echo "vm: report in $STATE/share/out/$out/report.md"
    exit "$status"
fi

profile=debug build=1 size=1600x1000 display=gtk,gl=on,grab-on-hover=on,show-menubar=off
while (($#)); do
    case "$1" in
    --release) profile=release ;;
    --no-build) build= ;;
    --headless) display=egl-headless ;;
    --size) size=$2; shift ;;
    *) echo "vm: what is $1?" >&2; exit 2 ;;
    esac
    shift
done
if [[ -n $build ]]; then
    flags=()
    [[ $profile == debug ]] || flags=(--release)
    cargo build "${flags[@]}" -p subline -p subline-settings -p subline-ime
fi
tools/dev/copy-build.sh "$profile" "$STATE/share/bin"
if alive; then
    msg restart /srv/subline/bin/subline
else
    boot "" -vga none -device "virtio-vga-gl,xres=${size%x*},yres=${size#*x}" -display "$display" \
        -device virtio-multitouch-pci
    echo "vm: running; tools/vm.sh again puts a new build in it, tools/vm.sh stop shuts it down"
fi
