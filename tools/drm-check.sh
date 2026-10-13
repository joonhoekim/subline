#!/bin/bash
# The DRM check: a second subline on a virtual card (vkms) and a seat of its own, driven by the
# suite in crates/compositor/tests/drm.rs through the real udev backend: KMS, page flips,
# hotplug, libinput. The live session (seat0, the panel's card) is never touched.
#   tools/drm-check.sh [--out DIR] [-- cargo test args]   set up, run the suite, tear down, report
#   tools/drm-check.sh setup | teardown                    only the card and the rules
# The card is made in vkms's configfs as /sys/kernel/config/vkms/subline-check: three CRTCs, each
# with a primary and a cursor plane, an encoder and a connector. Virtual-1 stands for the
# built-in panel (SUBLINE_BUILTIN_CONNECTOR), Virtual-2 and -3 for monitors, unplugged at start.
# The connectors' status files are handed to the user, so the suite plugs them without sudo.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
name=subline-check
vk=/sys/kernel/config/vkms/$name
state=${XDG_RUNTIME_DIR:-/tmp}/subline-drm-check.state
rules=(72-subline-check.rules 73-subline-drm-check.rules)
connectors=3

log() { echo "drm-check: $*" >&2; }

card_of() {
    local c
    for c in /sys/class/drm/card*; do
        [[ $(basename "$c") =~ ^card[0-9]+$ ]] || continue
        if [[ $(readlink -f "$c") == */faux/$name/* || $(readlink -f "$c") == */platform/$name/* ]]; then
            echo "/dev/dri/$(basename "$c")"
            return
        fi
    done
    return 1
}

setup() {
    : > "$state"
    lsmod | grep -q '^vkms ' && echo "vkms_loaded=1" >> "$state"
    for r in "${rules[@]}"; do
        if ! cmp -s "$here/check/$r" "/etc/udev/rules.d/$r"; then
            [[ -e /etc/udev/rules.d/$r ]] && echo "rule_kept_$r=1" >> "$state"
            sudo install -m 644 "$here/check/$r" "/etc/udev/rules.d/$r"
            echo "rule_installed_$r=1" >> "$state"
        fi
    done
    sudo udevadm control --reload
    sudo modprobe uinput
    sudo udevadm trigger --action=change --sysname-match=uinput
    # The module's own device would take the first free card name; only ours is wanted.
    lsmod | grep -q '^vkms ' || sudo modprobe vkms create_default_dev=0
    [[ -d /sys/kernel/config/vkms ]] || { log "vkms has no configfs"; exit 1; }
    [[ -d $vk ]] && teardown_card
    sudo mkdir "$vk"
    local i
    for i in $(seq 1 "$connectors"); do
        sudo mkdir "$vk/crtcs/c$i" "$vk/planes/p$i" "$vk/planes/cursor$i" "$vk/encoders/e$i" "$vk/connectors/n$i"
        echo 1 | sudo tee "$vk/planes/p$i/type" > /dev/null
        echo 2 | sudo tee "$vk/planes/cursor$i/type" > /dev/null
        sudo ln -s "$vk/crtcs/c$i" "$vk/planes/p$i/possible_crtcs/c$i"
        sudo ln -s "$vk/crtcs/c$i" "$vk/planes/cursor$i/possible_crtcs/c$i"
        sudo ln -s "$vk/crtcs/c$i" "$vk/encoders/e$i/possible_crtcs/c$i"
        sudo ln -s "$vk/encoders/e$i" "$vk/connectors/n$i/possible_encoders/e$i"
        [[ $i == 1 ]] || echo 2 | sudo tee "$vk/connectors/n$i/status" > /dev/null
        sudo chown "$(id -u)" "$vk/connectors/n$i/status"
    done
    echo 1 | sudo tee "$vk/enabled" > /dev/null
    sudo udevadm settle
    local card
    card=$(card_of) || { log "no card for $vk"; exit 1; }
    local seat
    seat=$(udevadm info -q property -n "$card" | sed -n 's/^ID_SEAT=//p')
    if [[ $seat != seat-subline-check ]]; then
        log "$card is on seat '${seat:-seat0}', not seat-subline-check: the live session could see it"
        teardown
        exit 1
    fi
    log "$card on seat-subline-check, connectors in $vk/connectors"
}

teardown_card() {
    [[ -d $vk ]] || return 0
    echo 0 | sudo tee "$vk/enabled" > /dev/null || true
    sudo find "$vk" -mindepth 4 -maxdepth 4 -type l -delete
    sudo find "$vk" -mindepth 2 -maxdepth 2 -type d -exec rmdir {} +
    sudo rmdir "$vk"
}

teardown() {
    teardown_card
    if [[ -e $state ]] && ! grep -q '^vkms_loaded=1' "$state"; then
        sudo modprobe -r vkms || log "vkms stays loaded"
    fi
    for r in "${rules[@]}"; do
        if [[ -e $state ]] && grep -q "^rule_installed_$r=1" "$state" && ! grep -q "^rule_kept_$r=1" "$state"; then
            sudo rm -f "/etc/udev/rules.d/$r"
        fi
    done
    sudo udevadm control --reload
    rm -f "$state"
}

case "${1:-}" in
setup) setup; exit ;;
teardown) teardown; exit ;;
esac

out=""
live=1
while (($#)); do
    case "$1" in
    --out) out=$2; shift 2 ;;
    --no-live) live=""; shift ;;
    --) shift; break ;;
    *) echo "usage: $0 [setup|teardown] [--out DIR] [--no-live] [-- cargo test args]" >&2; exit 2 ;;
    esac
done
out=${out:-$HOME/subline-checks/$(date +%Y%m%d-%H%M%S)-drm}
mkdir -p "$out"

trap teardown EXIT
setup
card=$(card_of)
cd "$repo"
cargo build -p subline -p subline-check 2>&1 | tail -n 3
set +e
SUBLINE_DRM_CHECK_CARD=$card SUBLINE_DRM_CHECK_CONFIGFS=$vk SUBLINE_DRM_CHECK_OUT=$out \
    SUBLINE_DRM_CHECK_LIVE=$live SUBLINE_CHECK_BIN=$repo/target/debug/subline-check \
    cargo test -p subline --test drm -- --test-threads=1 "$@" > "$out/cargo-test.txt" 2>&1
status=$?
set -e
{
    echo "# DRM check $(date -Iseconds)"
    echo
    echo "- kernel: $(uname -r)"
    echo "- card: $card ($vk), seat-subline-check"
    echo "- commit: $(git -C "$repo" rev-parse --short HEAD)$(git -C "$repo" diff --quiet || echo ' (dirty)')"
    echo "- cargo test: exit $status (cargo-test.txt); compositor logs of failed tests in logs/, screenshots in shots/"
    [[ -e $out/live/report.md ]] && echo "- live runner on the vkms instance: live/report.md"
    echo
    echo "| test | result |"
    echo "| --- | --- |"
    # Children's stderr can land on a test's line, so the failures come from cargo's own list.
    failed=$(sed -n '/^failures:$/,/^test result/p' "$out/cargo-test.txt" | sed -n 's/^    \([a-z_0-9]*\)$/\1/p')
    grep -oE '^test [a-z_0-9]+ \.\.\. ' "$out/cargo-test.txt" | awk '{print $2}' | while read -r t; do
        if grep -qx "$t" <<< "$failed"; then echo "| $t | FAILED |"; else echo "| $t | ok |"; fi
    done
    [[ $status == 0 || -n $failed ]] || echo "| (cargo test) | exit $status, see cargo-test.txt |"
    echo
    if [[ -e $out/notes.md ]]; then
        echo "## Notes"
        echo
        cat "$out/notes.md"
    fi
} > "$out/report.md"
grep -E '^test result|panicked' "$out/cargo-test.txt" >&2 || true
log "report: $out/report.md"
exit "$status"
