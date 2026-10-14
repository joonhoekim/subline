#!/bin/sh
# Builds xdg-desktop-portal-wlr from source and installs it under /usr/local: screen sharing
# and screenshots for subline (docs/design/portal.md). Debian 13 has 0.7.1, without window
# sharing; 0.8 or later is needed. NixOS takes nixpkgs' (nix/module.nix).
#   tools/session/xdpw.sh [tag]   default v0.8.4; the source goes to ~/build/xdg-desktop-portal-wlr
set -eu
tag=${1:-v0.8.4}
src=${XDPW_SRC:-$HOME/build/xdg-desktop-portal-wlr}

# libpipewire-0.3-dev must match the installed PipeWire: take it from where PipeWire came from.
pw=$(dpkg-query -W -f '${Version}' libpipewire-0.3-0t64 2>/dev/null || true)
case "$pw" in
*bpo*) sudo apt-get install -y -t "$(. /etc/os-release; echo "$VERSION_CODENAME")-backports" libpipewire-0.3-dev libspa-0.2-dev ;;
*) sudo apt-get install -y libpipewire-0.3-dev libspa-0.2-dev ;;
esac
sudo apt-get install -y meson ninja-build pkg-config wayland-protocols libwayland-dev libgbm-dev \
    libdrm-dev libinih-dev libsystemd-dev scdoc git

[ -d "$src/.git" ] || git clone https://github.com/emersion/xdg-desktop-portal-wlr.git "$src"
git -C "$src" fetch --tags
git -C "$src" checkout -q "$tag"
# sysconfdir /etc: its config is read from /etc/xdg/xdg-desktop-portal-wlr, where install.sh puts subline's.
if [ -d "$src/build" ]; then
    meson configure "$src/build" --prefix=/usr/local -Dsysconfdir=/etc
else
    meson setup "$src/build" --prefix=/usr/local -Dsysconfdir=/etc
fi
ninja -C "$src/build" -j4
sudo ninja -C "$src/build" install
# xdg-desktop-portal reads the backends' .portal files only from its own datadir.
sudo ln -sf /usr/local/share/xdg-desktop-portal/portals/wlr.portal /usr/share/xdg-desktop-portal/portals/wlr.portal
systemctl --user daemon-reload
echo "installed xdg-desktop-portal-wlr $tag; it starts when an app first asks (systemctl --user restart xdg-desktop-portal picks it up now)"
