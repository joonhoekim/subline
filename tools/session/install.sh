#!/bin/sh
# Installs, updates and removes the subline session on Debian (docs/install.md). Run as yourself;
# it asks sudo for what it needs.
#   tools/session/install.sh             build, install or update, restart a live session in place
#     --no-build                         install the last release build as it is
#     --no-restart                       the new binary runs at the next login
#   tools/session/install.sh rollback    back to the build the last update replaced
#   tools/session/install.sh uninstall   remove it all; greetd's own config and the old login manager back
#   tools/session/install.sh greeter subline|tuigreet   what greetd shows to log in
#   tools/session/install.sh enable|disable             boot into greetd / back to the login manager before
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
me=tools/session/install.sh
state=/var/lib/subline
greetd=/etc/greetd/config.toml
greeter_user=_greetd
greeter_units="pipewire.service pipewire.socket pipewire-pulse.service pipewire-pulse.socket
    wireplumber.service filter-chain.service"
bins="/usr/local/bin/subline /usr/local/bin/subline-settings"

# source destination mode
files="
target/release/subline /usr/local/bin/subline 755
target/release/subline-settings /usr/local/bin/subline-settings 755
tools/session/subline-session /usr/local/bin/subline-session 755
tools/session/io.github.joonhoekim.SublineSettings.desktop /usr/local/share/applications/io.github.joonhoekim.SublineSettings.desktop 644
tools/icons/io.github.joonhoekim.SublineSettings.svg /usr/local/share/icons/hicolor/scalable/apps/io.github.joonhoekim.SublineSettings.svg 644
tools/session/subline.desktop /usr/share/wayland-sessions/subline.desktop 644
tools/session/subline.portal /usr/share/xdg-desktop-portal/portals/subline.portal 644
tools/session/subline-session.target /usr/local/lib/systemd/user/subline-session.target 644
tools/session/subline-portals.conf /etc/xdg/xdg-desktop-portal/subline-portals.conf 644
tools/session/xdpw-subline.ini /etc/xdg/xdg-desktop-portal-wlr/subline 644
tools/session/pam.d/subline /etc/pam.d/subline 644
"

die() { echo "install.sh: $*" >&2; exit 1; }
usage() { sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'; }
greeter_home() { getent passwd "$greeter_user" | cut -d: -f6; }
current_dm() { basename "$(readlink /etc/systemd/system/display-manager.service 2>/dev/null)" .service; }

# The compositor of your seat session, and its IPC socket.
session_pid() {
    for pid in $(pgrep -u "$(id -u)" -x subline); do
        case $(tr '\0' ' ' <"/proc/$pid/cmdline") in *--drm*) echo "$pid"; return ;; esac
    done
}

restart() {
    run=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
    pid=$(session_pid)
    if [ -z "$pid" ]; then
        echo "no live subline session: the installed binary runs at the next login"
        return 0
    fi
    case $(readlink "/proc/$pid/exe") in
    *"(deleted)"*) ;;
    *) echo "the session (pid $pid) already runs the installed binary"; return 0 ;;
    esac
    for sock in "$run"/subline.*."$pid".sock; do break; done
    [ -S "$sock" ] || die "the session (pid $pid) has no IPC socket in $run: log in again for the installed binary"
    echo "restarting the session in place (pid $pid): apps close and come back"
    # The running image's own client speaks its protocol, also after a rollback.
    SUBLINE_SOCKET=$sock "/proc/$pid/exe" msg restart >/dev/null ||
        die "restart failed: see ~/.local/state/subline/session.log and journalctl --user -b; logging in again starts the installed binary"
    [ -e "/proc/$pid" ] || die "the session ended while restarting: log in again"
    case $(readlink "/proc/$pid/exe") in
    *"(deleted)"*) die "the session (pid $pid) still runs the old binary" ;;
    esac
    echo "the session (pid $pid) runs the installed binary"
}

preflight() {
    [ -f "$greetd" ] || die "greetd is not installed (sudo apt install greetd)"
    getent passwd "$greeter_user" >/dev/null || die "no user $greeter_user: greetd.toml names it as the greeter"
    missing=
    [ -e /etc/xdg/autostart/polkit-mate-authentication-agent-1.desktop ] || missing="$missing mate-polkit"
    [ -e /usr/share/xdg-desktop-portal/portals/gtk.portal ] || missing="$missing xdg-desktop-portal-gtk"
    [ -e /usr/local/share/xdg-desktop-portal/portals/wlr.portal ] || missing="$missing xdg-desktop-portal-wlr(tools/session/xdpw.sh)"
    command -v xwayland-satellite >/dev/null || missing="$missing xwayland-satellite"
    [ -z "$missing" ] || echo "not found, the session runs without them:$missing (docs/install.md)"
}

install_all() {
    build=true restart=true rev=
    for arg; do
        case $arg in
        --no-build) build=false ;;
        --no-restart) restart=false ;;
        --restart) die "--restart is the default now: $me" ;;
        *) usage; exit 2 ;;
        esac
    done
    preflight
    if $build; then
        command -v cargo >/dev/null || die "cargo not found: Rust 1.95 or newer (docs/install.md)"
        cargo build --release --manifest-path "$root/Cargo.toml" -p subline -p subline-settings
        rev=$(git -C "$root" describe --always --dirty 2>/dev/null || true)
    fi
    for bin in subline subline-settings; do
        [ -x "$root/target/release/$bin" ] || die "no target/release/$bin: build it or drop --no-build"
    done

    # The build this one replaces stays beside it for rollback.
    if ! cmp -s "$root/target/release/subline" /usr/local/bin/subline ||
        ! cmp -s "$root/target/release/subline-settings" /usr/local/bin/subline-settings; then
        for bin in $bins; do
            [ ! -e "$bin" ] || sudo cp -p "$bin" "$bin.prev"
        done
    fi
    while read -r src dest mode; do
        [ -z "$src" ] || cmp -s "$root/$src" "$dest" || sudo install -p -D -m "$mode" "$root/$src" "$dest"
    done <<FILES
$files
FILES
    # greetd's config is written once; after that it is the admin's (greeter writes it again).
    if [ ! -f "$greetd.dist" ]; then
        sudo cp "$greetd" "$greetd.dist"
        sudo install -m 644 "$here/greetd.toml" "$greetd"
    fi

    # A stale icon-theme.cache there hides a new icon from GTK.
    [ ! -e /usr/local/share/icons/hicolor/icon-theme.cache ] || sudo gtk-update-icon-cache -q -f -t /usr/local/share/icons/hicolor
    systemctl --user daemon-reload
    # Each session leaves its look here for the login screen (sticky: no one takes another's).
    sudo install -d -m 1777 "$state/looks"
    # The greeter needs no sound, and a second PipeWire holding the audio DSP next to the user's
    # risks stalling it (Y705 ADSP): mask the audio units for the greeter user only.
    home=$(greeter_home)
    sudo -u "$greeter_user" mkdir -p "$home/.config/systemd/user"
    for unit in $greeter_units; do
        sudo -u "$greeter_user" ln -sf /dev/null "$home/.config/systemd/user/$unit"
    done

    echo "installed ${rev:+$rev, }the build of $(date -r /usr/local/bin/subline '+%Y-%m-%d %H:%M')"
    [ "$(current_dm)" = greetd ] || echo "to log in to it, boot into greetd: $me enable"
    if $restart; then restart; fi
}

rollback() {
    for bin in $bins; do
        [ -e "$bin.prev" ] || die "nothing to roll back to: no $bin.prev ($me installs the newest build again)"
    done
    for bin in $bins; do
        sudo mv "$bin.prev" "$bin"
    done
    echo "back to the build of $(date -r /usr/local/bin/subline '+%Y-%m-%d %H:%M'); $me --no-build goes forward again"
    restart
}

enable_greetd() {
    systemctl cat greetd >/dev/null 2>&1 || die "greetd is not installed (sudo apt install greetd)"
    dm=$(current_dm)
    [ "$dm" != greetd ] || { echo "greetd is already the login manager"; return 0; }
    if [ -n "$dm" ]; then
        sudo install -d -m 755 "$state"
        echo "$dm" | sudo tee "$state/display-manager" >/dev/null
        sudo systemctl disable "$dm"
    fi
    sudo systemctl enable greetd
    echo "greetd at the next boot (now: sudo systemctl stop ${dm:-gdm}; sudo systemctl start greetd, which ends this desktop session)"
}

previous_dm() {
    if [ -f "$state/display-manager" ]; then
        cat "$state/display-manager"
    elif systemctl cat gdm >/dev/null 2>&1; then
        echo gdm
    fi
}

disable_greetd() {
    dm=$(previous_dm)
    [ -n "$dm" ] || die "no login manager from before greetd to go back to"
    sudo systemctl disable greetd
    sudo systemctl enable "$dm"
    echo "$dm at the next boot (now: sudo systemctl stop greetd; sudo systemctl start $dm, which ends this session)"
}

uninstall() {
    if [ "$(current_dm)" = greetd ]; then
        if [ -n "$(previous_dm)" ]; then
            disable_greetd
        else
            echo "greetd stays the login manager, with its own config"
        fi
    fi
    if [ -f "$greetd.dist" ]; then
        if ! cmp -s "$greetd" "$here/greetd.toml" && ! cmp -s "$greetd" "$here/greetd-tuigreet.toml"; then
            bak=$greetd.bak.$(date +%Y%m%d-%H%M%S)
            sudo cp "$greetd" "$bak"
            echo "your greetd config is in $bak"
        fi
        sudo mv "$greetd.dist" "$greetd"
    fi
    while read -r src dest mode; do
        [ -z "$src" ] || sudo rm -f "$dest" "$dest.prev"
    done <<FILES
$files
FILES
    home=$(greeter_home)
    for unit in $greeter_units; do
        link=$home/.config/systemd/user/$unit
        [ "$(sudo readlink "$link" 2>/dev/null)" != /dev/null ] || sudo rm -f "$link"
    done
    sudo rm -rf "$state"
    [ ! -e /usr/local/share/icons/hicolor/icon-theme.cache ] || sudo gtk-update-icon-cache -q -f -t /usr/local/share/icons/hicolor
    systemctl --user daemon-reload
    echo "uninstalled. A running session goes on until you log out; greetd itself stays installed."
    echo "Your settings and state stay in ~/.config/subline and ~/.local/state/subline."
}

greeter() {
    case ${1:-} in
    subline) template=$here/greetd.toml ;;
    tuigreet)
        command -v tuigreet >/dev/null || die "tuigreet is not installed (sudo apt install tuigreet)"
        template=$here/greetd-tuigreet.toml
        ;;
    *) usage; exit 2 ;;
    esac
    [ -f "$greetd.dist" ] || sudo cp "$greetd" "$greetd.dist"
    if ! cmp -s "$greetd" "$here/greetd.toml" && ! cmp -s "$greetd" "$here/greetd-tuigreet.toml" &&
        ! cmp -s "$greetd" "$greetd.dist"; then
        bak=$greetd.bak.$(date +%Y%m%d-%H%M%S)
        sudo cp "$greetd" "$bak"
        echo "your edits (such as [initial_session]) are not in the new config: they are in $bak"
    fi
    sudo install -m 644 "$template" "$greetd"
    echo "$1 at the next greeter start (end your session, then sudo systemctl restart greetd)"
}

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
*) usage; exit 2 ;;
esac
