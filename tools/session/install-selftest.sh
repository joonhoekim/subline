#!/bin/sh
# Runs install.sh (its Debian side) on a fresh machine and through update, greeter, enable, rollback and uninstall
# without changing this one: /usr, /etc and /var are overlays in a mount and PID namespace of their
# own (so no session is found to restart), and systemctl and udevadm there only log. Needs sudo and
# a release build.
#   tools/session/install-selftest.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
if [ "${1:-}" != --inside ]; then
    work=$(mktemp -d)
    trap 'sudo rm -rf "$work"' EXIT
    sudo unshare -m -p -f --mount-proc sh -c '
        set -e
        mount --make-rprivate /
        for d in usr etc var; do
            mkdir -p "$1/$d/u" "$1/$d/w"
            mount -t overlay overlay -o "lowerdir=/$d,upperdir=$1/$d/u,workdir=$1/$d/w" "/$d"
        done
        for tool in systemctl udevadm; do
            printf "#!/bin/sh\necho \"%s \$*\" >>%s/calls.log\n" "$tool" "$1" >"$1/$tool"
            chmod 755 "$1/$tool"
            mount --bind "$1/$tool" "$(command -v "$tool")"
        done
        exec su "$2" -c "\"$3\" --inside \"$1\""
    ' sh "$work" "$(id -un)" "$0"
    exit
fi

work=$2
install=$here/install.sh
greetd=/etc/greetd/config.toml
dm=/etc/systemd/system/display-manager.service
export XDG_RUNTIME_DIR="$work/run"
# The Debian side, whatever this machine is.
export SUBLINE_INSTALL_DISTRO=debian
mkdir -p "$XDG_RUNTIME_DIR"
failed=0
check() { # what command...
    what=$1; shift
    if "$@"; then echo "pass  $what"; else echo "FAIL  $what"; failed=1; fi
}
quiet() { "$@" >"$work/out" 2>&1 || { cat "$work/out"; return 1; }; }
fails() { ! "$@" >"$work/out" 2>&1; }
said() { grep -q "$1" "$work/out"; }
logged() { grep -q "$1" "$work/calls.log"; }
count() { grep -c "$1" "$work/calls.log"; }

# A fresh machine: greetd's own config, GDM boots, nothing of subline.
[ ! -f "$greetd.dist" ] || sudo mv "$greetd.dist" "$greetd"
sudo rm -rf /var/lib/subline /usr/local/bin/subline /usr/local/bin/subline-settings /usr/local/bin/subline-ime /usr/local/bin/subline*.prev /usr/local/share/subline
sudo rm -f /usr/local/bin/sl
sudo ln -sf /usr/lib/systemd/system/gdm.service "$dm"
distro=$(sha256sum <"$greetd")
command -v tuigreet >/dev/null || { printf '#!/bin/sh\n' | sudo tee /usr/bin/tuigreet >/dev/null; sudo chmod 755 /usr/bin/tuigreet; }

check "install on a fresh machine" quiet "$install" --no-build
check "  greetd shows subline" grep -q 'subline --greeter' "$greetd"
check "  greetd's own is kept" test "$(sha256sum <"$greetd.dist")" = "$distro"
check "  the binary is in place" cmp -s /usr/local/bin/subline "$here/../../target/release/subline"
check "  so is subline-ime, beside it" cmp -s /usr/local/bin/subline-ime "$here/../../target/release/subline-ime"
check "  its engines are Debian's" test "$(readlink /usr/local/share/subline/ime/mozc_server)" = /usr/lib/mozc/mozc_server
check "  the greeter's audio is masked" sudo test -L /var/lib/greetd/.config/systemd/user/pipewire.service
check "  the touchpad rule is in place" cmp -s /etc/udev/rules.d/71-subline-touchpad.rules "$here/71-subline-touchpad.rules"
check "  udev goes over the touchpads" logged 'udevadm trigger .*ID_INPUT_TOUCHPAD=1'
check "  it says how to boot into greetd" said 'install.sh enable'
check "  no session to restart" said 'no live subline session'
check "  sl runs the installed subline" quiet /usr/local/bin/sl msg help
check "--restart says it is the default" sh -c "'$install' --restart 2>&1 | grep -q 'default now'"
check "enable" quiet "$install" enable
check "  GDM is remembered" grep -qx gdm /var/lib/subline/display-manager
check "  GDM off" logged 'disable gdm'
check "  greetd on" logged 'enable greetd'
sudo ln -sf /usr/lib/systemd/system/greetd.service "$dm"

printf '\n[initial_session]\ncommand = "subline-session"\nuser = "baldur"\n' | sudo tee -a "$greetd" >/dev/null
check "update" quiet "$install" --no-build
check "  greetd keeps [initial_session]" grep -q initial_session "$greetd"
check "  udev is left alone over the same rule" test "$(count 'udevadm trigger')" = 1
check "  the same build is not kept for rollback" test ! -e /usr/local/bin/subline.prev

check "greeter tuigreet" quiet "$install" greeter tuigreet
check "  the edits are saved" sh -c "grep -q initial_session $greetd.bak.*"
check "  it says so" said "$greetd.bak."
check "  update keeps tuigreet" quiet "$install" --no-build
check "  greetd shows tuigreet" grep -q '^command = "tuigreet' "$greetd"
check "greeter subline" quiet "$install" greeter subline
check "  greetd shows subline" grep -q 'subline --greeter' "$greetd"

echo old | sudo tee /usr/local/bin/subline >/dev/null
check "update over another build" quiet "$install" --no-build
check "  the old one is kept" grep -qx old /usr/local/bin/subline.prev
check "rollback" quiet "$install" rollback
check "  the old one is back" grep -qx old /usr/local/bin/subline
check "  rollback again has nothing" fails "$install" rollback
check "  it says how to go forward" said 'installs the newest build again'
check "install goes forward" quiet "$install" --no-build
check "  the new one is back" cmp -s /usr/local/bin/subline "$here/../../target/release/subline"

check "uninstall" quiet "$install" uninstall
check "  the files are gone" test ! -e /usr/local/bin/subline -a ! -e /usr/local/bin/subline.prev -a ! -e /etc/pam.d/subline
check "  sl is gone" test ! -e /usr/local/bin/sl
check "  subline-ime and its engines' links are gone" test ! -e /usr/local/bin/subline-ime -a ! -e /usr/local/share/subline/ime
check "  the touchpad rule is gone and udev told" test ! -e /etc/udev/rules.d/71-subline-touchpad.rules -a "$(count 'udevadm trigger')" = 2
check "  greetd has its own config" test "$(sha256sum <"$greetd")" = "$distro"
check "  the greeter's audio is unmasked" sudo test ! -e /var/lib/greetd/.config/systemd/user/pipewire.service
check "  /var/lib/subline is gone" test ! -e /var/lib/subline
check "  GDM at boot" logged 'enable gdm'
[ "$failed" = 0 ] || { echo "failed"; exit 1; }
echo "all passed"
