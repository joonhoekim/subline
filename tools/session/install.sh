#!/bin/sh
# Installs the subline session for greetd (docs/design/display.md). Run from the repo after `cargo build --release`.
#   tools/session/install.sh           install or update the files (the binary included)
#   tools/session/install.sh tuigreet  use tuigreet as the login screen instead of subline
#   tools/session/install.sh enable    boot into greetd instead of GDM
#   tools/session/install.sh disable   back to GDM (GDM is never removed)
set -eu
here=$(dirname "$0")
case "${1:-}" in
"")
    sudo install -m 755 "$here/../../target/release/subline" /usr/local/bin/subline
    sudo install -m 755 "$here/../../target/release/subline-settings" /usr/local/bin/subline-settings
    sudo install -m 644 "$here/io.github.joonhoekim.SublineSettings.desktop" /usr/local/share/applications/io.github.joonhoekim.SublineSettings.desktop
    sudo install -m 755 "$here/subline-session" /usr/local/bin/subline-session
    sudo install -m 644 "$here/subline.desktop" /usr/share/wayland-sessions/subline.desktop
    sudo install -D -m 644 "$here/subline-portals.conf" /etc/xdg/xdg-desktop-portal/subline-portals.conf
    [ -f /etc/greetd/config.toml.dist ] || sudo cp /etc/greetd/config.toml /etc/greetd/config.toml.dist
    sudo install -m 644 "$here/greetd.toml" /etc/greetd/config.toml
    # The greeter needs no sound, and a second PipeWire holding the audio DSP next to the user's
    # risks stalling it (Y705 ADSP): mask the audio units for the greeter user only.
    home=$(getent passwd _greetd | cut -d: -f6)
    sudo -u _greetd mkdir -p "$home/.config/systemd/user"
    for unit in pipewire.service pipewire.socket pipewire-pulse.service pipewire-pulse.socket \
        wireplumber.service filter-chain.service; do
        sudo -u _greetd ln -sf /dev/null "$home/.config/systemd/user/$unit"
    done
    echo "installed; 'enable' switches the boot display manager to greetd"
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
*) sed -n '2,7p' "$0"; exit 2 ;;
esac
