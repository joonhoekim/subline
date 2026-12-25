# install.sh on Debian and its derivatives (docs/install.md): builds this checkout and installs it.
#   tools/session/install.sh             build, install or update, restart a live session in place
#     --no-build                         install the last release build as it is
#     --no-restart                       the new binary runs at the next login
#   tools/session/install.sh rollback    back to the build the last update replaced
#   tools/session/install.sh uninstall   remove it all; greetd's own config and the old login manager back
#   tools/session/install.sh greeter subline|tuigreet   what greetd shows to log in
#   tools/session/install.sh enable|disable             boot into greetd / back to the login manager before
state=/var/lib/subline
greetd=/etc/greetd/config.toml
greeter_user=_greetd
greeter_units="pipewire.service pipewire.socket pipewire-pulse.service pipewire-pulse.socket
    wireplumber.service filter-chain.service"
programs="subline subline-settings subline-ime"
touchpad_rule=/etc/udev/rules.d/71-subline-touchpad.rules

# source destination mode
files="
target/release/subline /usr/local/bin/subline 755
target/release/subline-settings /usr/local/bin/subline-settings 755
target/release/subline-ime /usr/local/bin/subline-ime 755
tools/session/subline-session /usr/local/bin/subline-session 755
tools/session/io.github.joonhoekim.SublineSettings.desktop /usr/local/share/applications/io.github.joonhoekim.SublineSettings.desktop 644
tools/icons/io.github.joonhoekim.SublineSettings.svg /usr/local/share/icons/hicolor/scalable/apps/io.github.joonhoekim.SublineSettings.svg 644
tools/session/subline.desktop /usr/share/wayland-sessions/subline.desktop 644
tools/session/subline.portal /usr/share/xdg-desktop-portal/portals/subline.portal 644
tools/session/subline-session.target /usr/local/lib/systemd/user/subline-session.target 644
tools/session/subline-portals.conf /etc/xdg/xdg-desktop-portal/subline-portals.conf 644
tools/session/xdpw-subline.ini /etc/xdg/xdg-desktop-portal-wlr/subline 644
tools/session/pam.d/subline /etc/pam.d/subline 644
tools/session/71-subline-touchpad.rules $touchpad_rule 644
"

# Where subline-ime looks for the engines of Japanese and Chinese: Debian's packages, which may
# come later. librime is the system's.
engines=/usr/local/share/subline/ime
# link target
engine_links="
mozc_server /usr/lib/mozc/mozc_server
rime/build /usr/share/rime-data/build
rime/opencc /usr/share/opencc
"

# udev reads its rules again and goes over the touchpads there are: the seat's user gets, or
# loses, the right to read them (touchpad.edge_continue) without the cover taken off and on.
touchpads_again() {
    sudo udevadm control --reload
    sudo udevadm trigger --action=change --subsystem-match=input --property-match=ID_INPUT_TOUCHPAD=1
    sudo udevadm settle
}

greeter_home() { getent passwd "$greeter_user" | cut -d: -f6; }
current_dm() { basename "$(readlink /etc/systemd/system/display-manager.service 2>/dev/null)" .service; }

preflight() {
    [ -f "$greetd" ] || die "greetd is not installed (sudo apt install greetd)"
    getent passwd "$greeter_user" >/dev/null || die "no user $greeter_user: greetd.toml names it as the greeter"
    missing=
    [ -e /etc/xdg/autostart/polkit-mate-authentication-agent-1.desktop ] || missing="$missing mate-polkit"
    [ -e /usr/share/xdg-desktop-portal/portals/gtk.portal ] || missing="$missing xdg-desktop-portal-gtk"
    [ -e /usr/local/share/xdg-desktop-portal/portals/wlr.portal ] || missing="$missing xdg-desktop-portal-wlr(tools/session/xdpw.sh)"
    command -v xwayland-satellite >/dev/null || missing="$missing xwayland-satellite"
    command -v wf-recorder >/dev/null || missing="$missing wf-recorder"
    [ -e /usr/lib/mozc/mozc_server ] || missing="$missing mozc-server"
    [ -n "$(find /usr/lib -maxdepth 2 -name librime.so.1 2>/dev/null)" ] || missing="$missing librime1t64"
    [ -e /usr/share/opencc/t2s.json ] || missing="$missing libopencc-data"
    for schema in luna_pinyin bopomofo cangjie5; do
        [ -e "/usr/share/rime-data/build/$schema.schema.yaml" ] ||
            missing="$missing rime-data-$(echo "$schema" | tr _ -)"
    done
    [ -z "$missing" ] || echo "not found, the session runs without them:$missing (docs/install.md)"
}

install_all() {
    build=true restart=true rev=
    for arg; do
        case $arg in
        --no-build) build=false ;;
        --no-restart) restart=false ;;
        --restart) die "--restart is the default now: $me" ;;
        *) echo "install.sh: unknown option '$arg'" >&2; usage >&2; exit 2 ;;
        esac
    done
    preflight
    if $build; then
        command -v cargo >/dev/null || die "cargo not found: Rust 1.95 or newer (docs/install.md)"
        cargo build --release --manifest-path "$root/Cargo.toml" -p subline -p subline-settings -p subline-ime
        rev=$(git -C "$root" describe --always --dirty 2>/dev/null || true)
    fi
    for bin in $programs; do
        [ -x "$root/target/release/$bin" ] || die "no target/release/$bin: build it or drop --no-build"
    done

    # The build this one replaces stays beside it for rollback.
    changed=false
    for bin in $programs; do
        cmp -s "$root/target/release/$bin" "/usr/local/bin/$bin" || changed=true
    done
    if $changed; then
        for bin in $programs; do
            [ ! -e "/usr/local/bin/$bin" ] || sudo cp -p "/usr/local/bin/$bin" "/usr/local/bin/$bin.prev"
        done
    fi
    touchpads=true
    ! cmp -s "$here/71-subline-touchpad.rules" "$touchpad_rule" || touchpads=false
    while read -r src dest mode; do
        [ -z "$src" ] || cmp -s "$root/$src" "$dest" || sudo install -p -D -m "$mode" "$root/$src" "$dest"
    done <<FILES
$files
FILES
    if [ ! -e /usr/local/bin/sl ] && [ ! -L /usr/local/bin/sl ]; then
        sudo install -m 755 "$here/sl" /usr/local/bin/sl
    elif ! cmp -s "$here/sl" /usr/local/bin/sl; then
        echo "keeping the existing /usr/local/bin/sl; use subline instead"
    fi
    while read -r link target; do
        [ -z "$link" ] || [ "$(readlink "$engines/$link")" = "$target" ] || {
            sudo install -d -m 755 "$(dirname "$engines/$link")"
            sudo ln -sfn "$target" "$engines/$link"
        }
    done <<LINKS
$engine_links
LINKS
    if $touchpads; then touchpads_again; fi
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
    if $restart; then restart /usr/local/bin/subline; fi
}

rollback() {
    [ -e /usr/local/bin/subline.prev ] ||
        die "nothing to roll back to: no /usr/local/bin/subline.prev ($me installs the newest build again)"
    # The build before may be from when there was one program fewer.
    for bin in $programs; do
        [ ! -e "/usr/local/bin/$bin.prev" ] || sudo mv "/usr/local/bin/$bin.prev" "/usr/local/bin/$bin"
    done
    echo "back to the build of $(date -r /usr/local/bin/subline '+%Y-%m-%d %H:%M'); $me --no-build goes forward again"
    restart /usr/local/bin/subline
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
    if [ ! -L /usr/local/bin/sl ] && cmp -s "$here/sl" /usr/local/bin/sl; then
        sudo rm -f /usr/local/bin/sl
    fi
    sudo rm -rf "$engines"
    sudo rmdir --ignore-fail-on-non-empty /usr/local/share/subline 2>/dev/null || true
    touchpads_again
    home=$(greeter_home)
    for unit in $greeter_units; do
        link=$home/.config/systemd/user/$unit
        [ "$(sudo readlink "$link" 2>/dev/null)" != /dev/null ] || sudo rm -f "$link"
    done
    sudo rm -rf "$state"
    [ ! -e /usr/local/share/icons/hicolor/icon-theme.cache ] || sudo gtk-update-icon-cache -q -f -t /usr/local/share/icons/hicolor
    systemctl --user daemon-reload
    echo "uninstalled. A running session goes on until you log out; greetd itself stays installed."
    echo "Your settings and state stay in ~/.config/subline and ~/.local/state/subline, and the words"
    echo "learned from your typing in ~/.local/share/subline/ime."
}

greeter() {
    case ${1:-} in
    subline) template=$here/greetd.toml ;;
    tuigreet)
        command -v tuigreet >/dev/null || die "tuigreet is not installed (sudo apt install tuigreet)"
        template=$here/greetd-tuigreet.toml
        ;;
    *) echo "install.sh: greeter subline or greeter tuigreet" >&2; exit 2 ;;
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
