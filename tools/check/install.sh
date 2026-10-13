#!/bin/sh
# Lets `subline-check inject` make virtual input devices without sudo, and keeps its isolated
# devices off the live session's seat (72-subline-check.rules). Safe to run again.
#   tools/check/install.sh          install the rule and apply it to /dev/uinput
#   tools/check/install.sh remove   take it away
set -eu
here=$(cd "$(dirname "$0")" && pwd)
rule=/etc/udev/rules.d/72-subline-check.rules
case "${1:-install}" in
install)
    sudo install -m 644 "$here/72-subline-check.rules" "$rule"
    ;;
remove)
    sudo rm -f "$rule"
    ;;
*)
    echo "usage: $0 [install|remove]" >&2
    exit 2
    ;;
esac
sudo modprobe uinput 2>/dev/null || true
sudo udevadm control --reload
sudo udevadm trigger --action=change --sysname-match=uinput
sudo udevadm settle
ls -l /dev/uinput
