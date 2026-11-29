# Short names for what tools/ and cargo already do; where just is missing, run the lines as they are.
# Outside the dev shell on NixOS, cargo runs in it.

nix := if path_exists("/etc/NIXOS") == "true" { if env("IN_NIX_SHELL", "") == "" { "nix develop -c" } else { "" } } else { "" }

default:
    @just --list

# Every crate's tests; or one test file of the compositor.
test name="":
    {{ nix }} cargo test {{ if name == "" { "--workspace" } else { "-p subline --test " + name } }}

build:
    {{ nix }} cargo build -p subline -p subline-settings

# A headless subline to look at by hand: start, key, copy, msg, shot, run, env, log, stop.
try *args:
    tools/try.sh {{ args }}

# A release build into the live session, restarted in place; logging in again runs the installed one.
swap *args:
    tools/dev/swap.sh {{ args }}

# A NixOS system flake that takes subline as an input, switched to this working tree; the live session restarted in place.
install-nixos flake="~/nixos-config":
    tools/session/install.sh --flake {{ flake }} -- --override-input subline git+file://{{ justfile_directory() }}

drm-check *args:
    tools/drm-check.sh {{ args }}

bench *args:
    tools/bench.sh {{ args }}

# Fixed scenes pictured by REV's compositor and this tree's, compared pixel by pixel (--against REV).
scenes *args:
    tools/scenes.sh {{ args }}
