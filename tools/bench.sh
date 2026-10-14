#!/bin/sh
# The shell's frame cost against this machine's baseline (perf/baseline/<host>.json).
#   tools/bench.sh                 every scenario once, a table, exit 1 on a regression
#   tools/bench.sh --runs 5        five times each, the median: for a baseline once things settle
#   tools/bench.sh --runs 3 --only overview,dock
#   tools/bench.sh --update        writes the baseline from this run (commit it)
#   tools/bench.sh --cpu           draws with pixman instead (baseline <host>-cpu.json)
#   tools/bench.sh --list          the scenarios
#   tools/bench.sh --dumps DIR     keeps each run's perf dump as DIR/<scenario>-<n>.jsonl
# Builds release (cargo bench) and runs headless on the GPU's render node, beside any session.
set -e
cd "$(dirname "$0")/.."
exec cargo bench -q -p subline --bench shell -- "$@"
