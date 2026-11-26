# shellcheck shell=sh disable=SC2034,SC2154
# Sourced by tools/bench.sh and tools/scenes.sh: another revision's compositor, built apart.
#   against_build REV PROFILE [cargo args]   sets against_bin to REV's subline built with PROFILE
#                                            (release or dev) and against_name to "REV (describe)"
# REV is checked out in a worktree of its own under the target directory (against/src) and built
# into against/target, both kept for the next time. The first time for a profile, this tree's
# build lends what does not change between revisions: the dependencies' libraries are linked
# (hard links, no space), their fingerprints and build scripts copied.
# Not incremental: a revision is built once and run, and the incremental cache of a dev build
# is larger than all of it. Its variables are against_*; it expects $target (CARGO_TARGET_DIR
# or ./target) and the repository as the working directory.

against_build() {
    against_name=$1
    against_rev=$(git rev-parse --verify --quiet "$against_name^{commit}") || { echo "no revision $against_name" >&2; return 2; }
    against_profile=$2
    shift 2
    case $against_profile in
    dev) against_out=debug ;;
    *) against_out=$against_profile ;;
    esac
    against_src=$target/against/src
    git worktree prune
    if [ -e "$against_src/.git" ]; then
        git -C "$against_src" checkout -q --detach --force "$against_rev" || return
    else
        mkdir -p "$target/against"
        git worktree add -q --detach --force "$against_src" "$against_rev" || return
    fi
    against_lent=$target/against/target/$against_out
    if [ ! -d "$against_lent" ] && [ -d "$target/$against_out/deps" ]; then
        mkdir -p "$against_lent/deps"
        cp -a "$target/$against_out/.fingerprint" "$target/$against_out/build" "$against_lent/" || return
        find "$target/$against_out/deps" -maxdepth 1 -name 'lib*' ! -name 'libsubline*' \
            -exec ln -f -t "$against_lent/deps" {} + || return
    fi
    against_name="$against_name ($(git describe --always "$against_rev"))"
    echo "building $against_name ($against_profile) in $against_src" >&2
    (cd "$against_src" && CARGO_TARGET_DIR=$target/against/target CARGO_INCREMENTAL=0 cargo build -q --profile "$against_profile" "$@" -p subline --bin subline) || return
    against_bin=$against_lent/subline
}
