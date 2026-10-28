# install.sh on NixOS (docs/install.md): switches to the system flake that imports subline's module
# and restarts a live session in place. It installs the subline that flake.lock pins; fetching a
# newer one is `nix flake update subline` there, and running this file from the pinned source keeps
# the script and the build of the same commit:
#   sh "$(nix eval --impure --raw --expr '(builtins.getFlake "DIR").inputs.subline.outPath')/tools/session/install.sh" --flake DIR
#   tools/session/install.sh             nixos-rebuild switch, restart a live session in place
#     --flake DIR[#HOST]                 the system flake (default /etc/nixos, this host)
#     --no-restart                       the new binary runs at the next login
#     -- ARGS                            to nixos-rebuild; this checkout instead of the pinned commit:
#                                        -- --override-input subline git+file://$PWD
#   tools/session/install.sh rollback    back to the previous system generation, all of it
#   the greeter, the login manager and removing it are options of the module (programs.subline)
flake=/etc/nixos
current=/run/current-system/sw/bin/subline

install_all() {
    restart=true
    while [ $# -gt 0 ]; do
        case $1 in
        --flake) [ $# -ge 2 ] || die "--flake needs a directory"; flake=$2; shift ;;
        --flake=*) flake=${1#*=} ;;
        --no-restart) restart=false ;;
        --no-build) die "--no-build is for Debian: here the build is the system's" ;;
        --restart) die "--restart is the default now: $me" ;;
        --) shift; break ;;
        *) echo "install.sh: unknown option '$1'" >&2; usage >&2; exit 2 ;;
        esac
        shift
    done
    dir=${flake%%#*}
    [ -f "$dir/flake.nix" ] || die "no flake.nix in $dir: name the system flake with --flake DIR"
    if ! grep -q '"subline"' "$dir/flake.lock" 2>/dev/null; then
        cat >&2 <<EOF
install.sh: $dir does not use subline yet. Add it there, nix flake lock, then run this again:
  inputs.subline = { url = "git+https://github.com/joonhoekim/subline"; inputs.nixpkgs.follows = "nixpkgs"; };
  # in the system's modules
  imports = [ inputs.subline.nixosModules.default ];
  programs.subline = { enable = true; greeter = true; };
EOF
        exit 1
    fi
    rev=$(nix eval --impure --raw --expr "(builtins.getFlake \"$dir\").inputs.subline.shortRev or \"dirty\"" 2>/dev/null || true)
    case "$root $*" in
    /nix/store/*) ;;
    *"override-input subline"*) rev= ;;
    *) echo "installing the subline $dir pins (${rev:-?}), not this checkout; for this checkout add: -- --override-input subline git+file://$root" ;;
    esac

    # Built as you, so a private input is fetched with your credentials; only activation is sudo's.
    # Status 4: the new system is active but some unit failed to start.
    status=0
    nixos-rebuild switch --sudo --flake "$flake" "$@" || status=$?
    case $status in
    0) ;;
    4) echo "install.sh: switched, but some units failed (systemctl --failed)" >&2 ;;
    *) die "nixos-rebuild failed (status $status)" ;;
    esac
    [ -x "$current" ] || die "the new system has no subline: $dir does not set programs.subline.enable"
    echo "installed ${rev:+$rev, }$(readlink -f "$current")"
    if $restart; then restart "$current"; fi
    [ "$status" = 0 ] || exit 3
}

rollback() {
    nixos-rebuild switch --sudo --rollback || die "nixos-rebuild --rollback failed"
    echo "back to the previous system generation. flake.lock still pins the newer subline:"
    echo "the next switch installs it again unless you revert that in the system flake"
    restart "$current"
}

module_option() {
    die "on NixOS, set $1 in your system config and switch (docs/install.md)"
}
uninstall() { module_option "programs.subline.enable = false"; }
greeter() { module_option "programs.subline.greeter = true (subline) or false (your own services.greetd)"; }
enable_greetd() { module_option "programs.subline.greeter = true"; }
disable_greetd() { module_option "programs.subline.greeter = false"; }
