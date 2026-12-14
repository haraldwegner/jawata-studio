#!/usr/bin/env bash
# A clean worktree of jawata-studio's main beside the checkout, ready for `cargo test`.
#
# WHY IT EXISTS (28h-bugfixes 2e W13). The primary checkout often holds changes that are not the step's at hand, and a test
# run over them proves nothing about the step. A plain `git worktree add` is not enough here: the build script of the
# application crate wants the built page (dist/) and the bundled programs (src-tauri/binaries/), which are built, not
# committed. This links both from the primary checkout, so the worktree builds at once.
#
# Usage:  build/clean-worktree.sh <folder>      the folder must not exist, or be a worktree this script made
#         then, in <folder>/src-tauri:          env CARGO_TARGET_DIR=<primary>/src-tauri/target cargo test --lib <filter>
#                                               (the shared target folder saves a full rebuild; leave it out for a build of its own)
# Remove: git worktree remove --force <folder>  (whoever made it removes it)
# Exit:   0 = the worktree is there; 2 = it could not be made.
set -uo pipefail
W="${1:?usage: build/clean-worktree.sh <folder>}"
HERE="$(cd "$(dirname "$0")/.." && pwd)"
# the primary checkout, also when this script is run from a worktree: the folder that holds the repository's .git
PRIMARY="$(dirname "$(git -C "$HERE" rev-parse --path-format=absolute --git-common-dir)")" || exit 2
cd "$PRIMARY" || exit 2
if [ -e "$W" ]; then
    echo "the folder exists: $W (used as it is)"
else
    git worktree add --detach "$W" main || exit 2
fi
[ -e "$W/dist" ] || ln -s "$PRIMARY/dist" "$W/dist" || exit 2
[ -e "$W/src-tauri/binaries" ] || ln -s "$PRIMARY/src-tauri/binaries" "$W/src-tauri/binaries" || exit 2
[ -e "$PRIMARY/dist" ] || echo "NOTE: $PRIMARY/dist is not built (npm run build), so the application crate will not build in the worktree"
git -C "$W" log -1 --format='worktree at %h %s' | cut -c1-110
