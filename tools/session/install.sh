#!/bin/sh
# Installs the subline session for greetd (docs/design/display.md). Run from the repo after `cargo build --release`.
#   tools/session/install.sh           install or update the files (the binary included)
#   tools/session/install.sh --restart also restart the running session in place on the new
#                                      binary (`subline msg restart`); a locked one comes back locked
#   tools/session/install.sh tuigreet  use tuigreet as the login screen instead of subline
#   tools/session/install.sh enable    boot into greetd instead of GDM
#   tools/session/install.sh disable   back to GDM (GDM is never removed)
set -eu
here=$(dirname "$0")

# Restarts the live session in place, at once.
restart() {
    export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
    if ! /usr/local/bin/subline msg state >/dev/null 2>&1; then
        echo "no live subline session: the new binary runs at the next login"
        return 0
    fi
    if ! /usr/local/bin/subline msg restart; then
        echo "restart failed: see ~/.local/state/subline/session.log and journalctl --user -b; logging in again starts the new binary" >&2
        return 1
    fi
}

case "${1:-}" in
""|--restart)
    sudo install -m 755 "$here/../../target/release/subline" /usr/local/bin/subline
    sudo install -m 755 "$here/../../target/release/subline-settings" /usr/local/bin/subline-settings
    sudo install -m 644 "$here/io.github.joonhoekim.SublineSettings.desktop" /usr/local/share/applications/io.github.joonhoekim.SublineSettings.desktop
    sudo install -D -m 644 "$here/../icons/io.github.joonhoekim.SublineSettings.svg" /usr/local/share/icons/hicolor/scalable/apps/io.github.joonhoekim.SublineSettings.svg
    # A stale icon-theme.cache there hides a new icon from GTK.
    [ -e /usr/local/share/icons/hicolor/icon-theme.cache ] && sudo gtk-update-icon-cache -q -f -t /usr/local/share/icons/hicolor
    sudo install -m 755 "$here/subline-session" /usr/local/bin/subline-session
    sudo install -m 644 "$here/subline.desktop" /usr/share/wayland-sessions/subline.desktop
    sudo install -D -m 644 "$here/subline-portals.conf" /etc/xdg/xdg-desktop-portal/subline-portals.conf
    sudo install -D -m 644 "$here/subline.portal" /usr/share/xdg-desktop-portal/portals/subline.portal
    # Screen sharing's picker (tools/session/xdpw.sh builds xdg-desktop-portal-wlr 0.8).
    sudo install -D -m 644 "$here/xdpw-subline.ini" /etc/xdg/xdg-desktop-portal-wlr/subline
    sudo install -D -m 644 "$here/subline-session.target" /usr/local/lib/systemd/user/subline-session.target
    # The lock screen checks the password through PAM service "subline" (else "login"); a file
    # already there is the system's.
    [ -e /etc/pam.d/subline ] || sudo install -m 644 "$here/pam.d/subline" /etc/pam.d/subline
    systemctl --user daemon-reload
    [ -f /etc/greetd/config.toml.dist ] || sudo cp /etc/greetd/config.toml /etc/greetd/config.toml.dist
    sudo install -m 644 "$here/greetd.toml" /etc/greetd/config.toml
    # Each session leaves its look here for the login screen (sticky: no one takes another's).
    sudo install -d -m 1777 /var/lib/subline/looks
    # The greeter needs no sound, and a second PipeWire holding the audio DSP next to the user's
    # risks stalling it (Y705 ADSP): mask the audio units for the greeter user only.
    home=$(getent passwd _greetd | cut -d: -f6)
    sudo -u _greetd mkdir -p "$home/.config/systemd/user"
    for unit in pipewire.service pipewire.socket pipewire-pulse.service pipewire-pulse.socket \
        wireplumber.service filter-chain.service; do
        sudo -u _greetd ln -sf /dev/null "$home/.config/systemd/user/$unit"
    done
    echo "installed; 'enable' switches the boot display manager to greetd"
    if [ "${1:-}" = --restart ]; then
        restart
    fi
    ;;
tuigreet)
    sudo install -m 644 "$here/greetd-tuigreet.toml" /etc/greetd/config.toml
    echo "tuigreet at the next greeter start (sudo systemctl restart greetd ends the running session)"
    ;;
enable)
    sudo systemctl disable gdm
    sudo systemctl enable greetd
    echo "greetd at next boot (or: sudo systemctl stop gdm; sudo systemctl start greetd)"
    ;;
disable)
    sudo systemctl disable greetd
    sudo systemctl enable gdm
    echo "GDM at next boot (or: sudo systemctl stop greetd; sudo systemctl start gdm)"
    ;;
*) sed -n '2,9p' "$0"; exit 2 ;;
esac
