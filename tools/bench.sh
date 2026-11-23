#!/bin/sh
# The shell's frame cost against this machine's baseline (perf/baseline/<host>.json).
#   tools/bench.sh                 every scenario once, a table, exit 1 on a regression
#   tools/bench.sh --runs 5        five times each, the median: for a baseline once things settle
#   tools/bench.sh --runs 3 --only overview,dock
#   tools/bench.sh --update        writes the baseline from this run (commit it)
#   tools/bench.sh --cpu           draws with pixman instead (baseline <host>-cpu.json)
#   tools/bench.sh --list          the scenarios
#   tools/bench.sh --dumps DIR     keeps each run's perf dump as DIR/<scenario>-<n>.jsonl
#   tools/bench.sh --against REV   REV's compositor and this tree's, taking turns (3 runs each),
#                                  judged against REV instead of the baseline
#   tools/bench.sh --profile       perf record of each scenario's compositor, a debuginfo build:
#                                  perf/profiles/<scenario>.data and its top functions
# Builds release (cargo bench) and runs headless on the GPU's render node, beside any session.
# REV is built in a worktree of its own under the target directory, kept for the next time.
set -e
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-$PWD/target}
against=
profile=
n=$#
i=0
while [ "$i" -lt "$n" ]; do
    arg=$1
    shift
    i=$((i + 1))
    case $arg in
    --against)
        [ "$i" -lt "$n" ] || { echo "bench: --against REV" >&2; exit 2; }
        against=$1
        shift
        i=$((i + 1))
        ;;
    --profile) profile=1 ;;
    *) set -- "$@" "$arg" ;;
    esac
done
if [ -n "$against" ] && [ -n "$profile" ]; then
    echo "bench: --against and --profile go one at a time" >&2
    exit 2
fi

if [ -n "$against" ]; then
    rev=$(git rev-parse --verify --quiet "$against^{commit}") || { echo "bench: no revision $against" >&2; exit 2; }
    src=$target/against/src
    git worktree prune
    if [ -e "$src/.git" ]; then
        git -C "$src" checkout -q --detach --force "$rev"
    else
        mkdir -p "$target/against"
        git worktree add -q --detach --force "$src" "$rev"
    fi
    # The first time, this tree's release build lends its dependencies.
    if [ ! -d "$target/against/target/release" ] && [ -d "$target/release" ]; then
        mkdir -p "$target/against/target"
        cp -a "$target/release" "$target/against/target/"
    fi
    echo "bench: building $against ($(git rev-parse --short "$rev")) in $src" >&2
    (cd "$src" && CARGO_TARGET_DIR=$target/against/target cargo build -q --release -p subline --bin subline)
    set -- "$@" --against "$target/against/target/release/subline" --against-rev "$against ($(git describe --always "$rev"))"
fi
if [ -n "$profile" ]; then
    echo "bench: building the profiling compositor" >&2
    cargo build -q --profile profiling -p subline --bin subline
    set -- "$@" --bin "$target/profiling/subline" --record "$PWD/perf/profiles"
fi
exec cargo bench -q -p subline --bench shell -- "$@"
