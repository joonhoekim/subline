#!/bin/sh
# Fixed scenes of the shell (crates/compositor/tests/scenes.rs) pictured by two builds on this
# machine and compared pixel by pixel: a refactor of drawing or of a shell screen changes none.
#   tools/scenes.sh                    this tree twice: a check that the scenes come out the same
#   tools/scenes.sh --against REV      REV's compositor, built apart (tools/against.sh), and this
#                                      tree's, uncommitted changes and all
#   tools/scenes.sh --only home,dock   these scenes; --list names them
#   tools/scenes.sh --no-gpu | --gpu   pixman only | the render node only (both by default, the
#                                      render node where there is one)
#   tools/scenes.sh --out DIR          instead of ~/subline-checks/<time>-scenes
# Both sides are debug builds (the tests' own, REV's in the dev profile), so verify_invariants
# runs as in the tests; the scenes are always this tree's, driving either compositor.
# Writes old/, new/, diff/ (the differing pixels marked), side/ (old, new and diff beside each
# other) and report.md; exit 1 when a scene differs, is missing on one side or failed.
set -e
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-$PWD/target}
jobs=${CARGO_BUILD_JOBS:-4}
against=
only=
out=
cpu=1
gpu=1
while [ $# -gt 0 ]; do
    case $1 in
    --against) against=${2:?--against REV}; shift ;;
    --only) only=${2:?--only a,b}; shift ;;
    --out) out=${2:?--out DIR}; shift ;;
    --no-gpu) gpu= ;;
    --gpu) cpu= ;;
    --list)
        cargo test -q -j "$jobs" -p subline --test scenes -- --list 2>/dev/null |
            sed -n 's/: test$//p' | grep -vx compare | tr _ -
        exit
        ;;
    *)
        echo "usage: tools/scenes.sh [--against REV] [--only a,b] [--no-gpu | --gpu] [--out DIR] [--list]" >&2
        exit 2
        ;;
    esac
    shift
done
if [ -n "$gpu" ] && ! ls /dev/dri/renderD* >/dev/null 2>&1; then
    echo "scenes: no render node: the GPU's pictures are skipped" >&2
    gpu=
fi
[ -n "$cpu$gpu" ] || exit 2

filters=--exact
for scene in $(echo "$only" | tr , ' '); do
    filters="$filters $(echo "$scene" | tr - _)"
done
[ -n "$only" ] || filters=

out=${out:-$HOME/subline-checks/$(date +%Y%m%d-%H%M%S)-scenes}
mkdir -p "$out"
start=$(date +%s)
old_bin=
if [ -n "$against" ]; then
    . tools/against.sh
    against_build "$against" dev -j "$jobs" || exit
    old_bin=$against_bin
    old_name=$against_name
    new_name="this tree ($(git describe --always --dirty))"
else
    old_name="this tree ($(git describe --always --dirty)), first run"
    new_name="the same, second run"
fi
echo "scenes: building this tree's" >&2
cargo test -q -j "$jobs" -p subline --test scenes --no-run 2>"$out/build.log" || {
    cat "$out/build.log" >&2
    exit 1
}

# Pictures of one side: its directory and its compositor (empty: this tree's).
shoot() {
    side=$1
    bin=$2
    for renderer in ${cpu:+cpu} ${gpu:+gpu}; do
        echo "scenes: $side ($renderer)" >&2
        log=$out/$side-$renderer.log
        set -- SUBLINE_CHECK_SHOTS="$out/$side"
        [ -z "$bin" ] || set -- "$@" SUBLINE_BIN="$bin"
        [ "$renderer" = cpu ] || set -- "$@" SUBLINE_TEST_GPU=1
        # shellcheck disable=SC2086
        env -u SUBLINE_BIN -u SUBLINE_TEST_GPU "$@" \
            cargo test -q -j "$jobs" -p subline --test scenes -- --include-ignored --test-threads=4 $filters >"$log" 2>&1 ||
            echo "scenes: some failed, see $log" >&2
    done
}
shoot old "$old_bin"
shoot new ""

status=0
SUBLINE_SCENES_COMPARE=$out SUBLINE_SCENES_TITLE="old: $old_name; new: $new_name" \
    cargo test -q -j "$jobs" -p subline --test scenes -- --include-ignored --exact compare >"$out/compare.log" 2>&1 || status=1
failed=$(cat "$out"/old-*.log "$out"/new-*.log 2>/dev/null | grep -c '^---- .* stdout ----' || true)
if [ "$failed" -gt 0 ]; then
    status=1
    {
        echo
        echo "## Scenes that failed"
        echo
        for log in "$out"/old-*.log "$out"/new-*.log; do
            grep -q '^---- .* stdout ----' "$log" || continue
            echo "$(basename "$log"):"
            echo
            echo '```'
            grep -A3 '^---- .* stdout ----' "$log" | grep -v '^$'
            echo '```'
            echo
        done
    } >>"$out/report.md"
fi
[ -f "$out/report.md" ] || { cat "$out/compare.log" >&2; exit 1; }
sed -n 3p "$out/report.md"
grep -E '^\| [^ ]+ \| .*(!|missing|size differs)' "$out/report.md" | cut -d'|' -f2,4 || true
echo "$out/report.md ($(($(date +%s) - start)) s)"
exit $status
