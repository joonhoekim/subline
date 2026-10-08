#!/bin/sh
# Regenerates crates/hangul/tests/libhangul-vectors.jsonl from libhangul (external/libhangul).
#   tools/hangul-vectors/gen.sh <libhangul build dir>
# Build libhangul with: cmake -S external/libhangul -B <dir> -DBUILD_SHARED_LIBS=OFF -DENABLE_UNIT_TEST=OFF
#   -DENABLE_TOOLS=OFF && make -C <dir> hangul
set -e
build=$1
here=$(cd "$(dirname "$0")" && pwd)
root=$here/../..
out=$(mktemp -d)
cc -O2 -I"$root/external/libhangul/hangul" "$here/vectors.c" "$build/hangul/libhangul.a" -o "$out/vectors"
python3 - <<'PY' > "$out/keys.txt"
import random
random.seed(20261008)
jamo = "qwertyuiopasdfghjklzxcvbnm"
shifted = "QWERTOP"
other = " .,1"
for i in range(3000):
    n = random.randint(1, 14)
    s = []
    for _ in range(n):
        r = random.random()
        s.append(random.choice(jamo) if r < 0.8 else random.choice(shifted) if r < 0.88 else random.choice(other) if r < 0.94 else "~")
    print("".join(s))
PY
"$out/vectors" < "$out/keys.txt" > "$root/crates/hangul/tests/libhangul-vectors.jsonl"
rm -r "$out"
wc -l "$root/crates/hangul/tests/libhangul-vectors.jsonl"
