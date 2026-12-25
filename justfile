# Short names for what tools/ and cargo already do; where just is missing, run the lines as they are.
# Outside the dev shell on NixOS, cargo runs in it.

nix := if path_exists("/etc/NIXOS") == "true" { if env("IN_NIX_SHELL", "") == "" { "nix develop -c" } else { "" } } else { "" }

default:
    @just --list

# Before a commit: every crate's tests in cargo nextest, and the doc tests; or one compositor test file.
test name="":
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -z "{{ name }}" ]]; then
        {{ nix }} cargo nextest run --workspace
        {{ nix }} cargo test --workspace --doc
    else
        {{ nix }} cargo build -p subline-ime
        {{ nix }} cargo nextest run -p subline --test {{ name }}
    fi

# The tests the changes since REV are tried by; tools/test-changed.py explain says why.
test-changed rev="HEAD" *args:
    {{ nix }} tools/test-changed.py run {{ rev }} {{ args }}

# While working: formatting, the changed crates' lints, and test-changed.
check rev="HEAD":
    {{ nix }} cargo fmt --all --check
    {{ nix }} tools/test-changed.py clippy {{ rev }}
    {{ nix }} tools/test-changed.py run {{ rev }}

build:
    {{ nix }} cargo build -p subline -p subline-settings -p subline-ime

# A headless subline to look at by hand: start, key, copy, msg, shot, run, env, log, stop.
try *args:
    tools/try.sh {{ args }}

# NixOS in a window with this tree's build as its session; msg, ssh, shot, key, stop, reset, drm-check.
vm *args:
    tools/vm.sh {{ args }}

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
