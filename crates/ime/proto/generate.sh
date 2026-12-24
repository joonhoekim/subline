#!/bin/sh
# Writes ../src/mozc/proto/ from mozc's .proto files beside this script. They are of mozc
# 3.35.6354; the server of an older release (2.29 tried) takes them as well.
#   crates/ime/proto/generate.sh
set -eu
cd "$(dirname "$0")"
out=../src/mozc/proto
rm -rf "$out"
mkdir -p "$out"
nix shell nixpkgs#protobuf nixpkgs#protoc-gen-prost -c \
    protoc -I . --prost_out="$out" --prost_opt=disable_comments=. protocol/*.proto ipc/*.proto
find "$out" -mindepth 2 -name '*.rs' -exec mv -t "$out" {} +
find "$out" -mindepth 1 -type d -empty -delete
