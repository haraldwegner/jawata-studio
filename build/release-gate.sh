#!/usr/bin/env bash
# The release gate of this repository, as the engine's publish tool starts it: `bash build/release-gate.sh` as a background job.
# The exit code is the verdict: 0 = green, any other code = red. It never runs the release check by itself; it runs
# build/run-gates.sh --release and passes that command's exit code through unchanged.
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || exit 2
"$ROOT/build/run-gates.sh" --release
