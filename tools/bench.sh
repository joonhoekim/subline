#!/bin/sh
# The shell's frame cost against this machine's baseline (perf/baseline/<host>.json).
#   tools/bench.sh                 every scenario once, a table, exit 1 on a regression
#   tools/bench.sh --runs 5        five times each, the median: for a baseline once things settle
#   tools/bench.sh --runs 3 --only overview,dock
#   tools/bench.sh --update        writes the baseline from this run (kept on this machine, not in git)
#   tools/bench.sh --cpu           draws with pixman instead (baseline <host>-cpu.json)
#   tools/bench.sh --list          the scenarios
#   tools/bench.sh --dumps DIR     keeps each run's perf dump as DIR/<scenario>-<n>.jsonl
#   tools/bench.sh --against REV   REV's compositor and this tree's, taking turns (3 runs each),
#                                  judged against REV instead of the baseline
#   tools/bench.sh --with display.late_latch=false
#                                  this compositor without and with those settings, taking turns
#   tools/bench.sh --profile       perf record of each scenario's compositor, a debuginfo build:
#                                  perf/profiles/<scenario>.data and its top functions
# Builds release (cargo bench) and runs headless on the GPU's render node, beside any session.
# REV is built in a worktree of its own under the target directory, kept for the next time
# (tools/against.sh).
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
    . tools/against.sh
    against_build "$against" release || exit
    set -- "$@" --against "$against_bin" --against-rev "$against_name"
fi
if [ -n "$profile" ]; then
    echo "bench: building the profiling compositor" >&2
    cargo build -q --profile profiling -p subline --bin subline
    set -- "$@" --bin "$target/profiling/subline" --record "$PWD/perf/profiles"
fi
exec cargo bench -q -p subline --bench shell -- "$@"
