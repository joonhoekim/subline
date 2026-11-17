#!/bin/sh
# Lets `subline-check inject` make virtual input devices without sudo, and keeps its isolated
# devices off the live session's seat (72-subline-check.rules). Safe to run again.
#   tools/check/install.sh          install the rule and apply it to /dev/uinput
#   tools/check/install.sh remove   take it away
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dir=/etc/udev/rules.d
# Where /etc is not written by hand (NixOS), the rule lasts until the next boot.
sudo test -w "$dir" || { dir=/run/udev/rules.d; sudo mkdir -p "$dir"; echo "$dir: until the next boot" >&2; }
rule=$dir/72-subline-check.rules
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
