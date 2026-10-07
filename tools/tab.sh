#!/usr/bin/env bash
# tab.sh -- build and run subline on the tablet (native aarch64, user baldur).
#
#   tab.sh sync                 copy the working tree to ~/subline-win (tracked + untracked, not ignored)
#   tab.sh build [cargo args]   sync, then cargo build
#   tab.sh test  [cargo args]   sync, then cargo test
#   tab.sh run   [args]         sync, build, run nested in the GNOME session (winit)
#   tab.sh sh 'command'         run a command in ~/subline-win
#
# SUBLINE_HOST overrides the target (default baldur@192.168.7.2; Wi-Fi baldur@192.168.1.131).
set -eo pipefail
H=${SUBLINE_HOST:-baldur@192.168.7.2}
D=subline-win
cd "$(dirname "$0")/.."

sync() {
	git ls-files -co --exclude-standard -z | tar --null -T - -cf - | ssh "$H" "mkdir -p $D && tar -xf - -C $D"
}
remote() {
	ssh "$H" "cd $D && . ~/.profile 2>/dev/null; $1"
}

cmd=$1
shift || true
case "$cmd" in
sync) sync ;;
build) sync; remote "cargo build $*" ;;
test) sync; remote "cargo test $*" ;;
run) sync; remote "cargo build && WAYLAND_DISPLAY=wayland-0 XDG_RUNTIME_DIR=/run/user/\$(id -u) RUST_LOG=\${RUST_LOG:-info} ./target/debug/subline $*" ;;
sh) remote "$1" ;;
*) sed -n '2,10p' "$0"; exit 2 ;;
esac
