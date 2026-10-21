# Short names for what tools/ and cargo already do; where just is missing, run the lines as they are.
# Outside the dev shell on NixOS, cargo runs in it.

nix := if path_exists("/etc/NIXOS") == "true" { if env("IN_NIX_SHELL", "") == "" { "nix develop -c" } else { "" } } else { "" }

default:
    @just --list

# Every crate's tests but voice's (tablet only); or one test file of the compositor.
test name="":
    {{ nix }} cargo test {{ if name == "" { "--workspace --exclude subline-voice" } else { "-p subline --test " + name } }}

build:
    {{ nix }} cargo build -p subline -p subline-settings

# A headless subline to look at by hand: start, key, copy, msg, shot, run, env, log, stop.
try *args:
    tools/try.sh {{ args }}

# A release build into the live session, restarted in place; logging in again runs the installed one.
swap *args:
    tools/dev/swap.sh {{ args }}

# The NixOS desktop: the system rebuilt with this working tree (then end the session and restart greetd).
install-nixos:
    cd ~/nixos-config && nix run .#build-switch -- --override-input subline path:{{ justfile_directory() }}

drm-check *args:
    tools/drm-check.sh {{ args }}

bench *args:
    tools/bench.sh {{ args }}
