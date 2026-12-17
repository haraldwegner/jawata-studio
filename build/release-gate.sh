#!/usr/bin/env bash
# The release gate of this repository, as the engine's publish tool starts it: `bash build/release-gate.sh` as a background job.
# The exit code is the verdict: 0 = green, any other code = red. It never runs the release check by itself; it runs
# build/run-gates.sh --release and passes that command's exit code through unchanged.
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT" || exit 2
# The engine starts this file with the Node the machine puts first, which can be an old one (v12.22.9 on 2026-12-18, where
# svelte-check stopped with a syntax error and the gate ended red before it checked anything). With build/with-node.sh at hand
# the check runs with the Node of .nvmrc; a folder without it (the wrapper's own self-test) runs the check as it stands.
if [ -x "$ROOT/build/with-node.sh" ]; then
    "$ROOT/build/with-node.sh" "$ROOT/build/run-gates.sh" --release
else
    "$ROOT/build/run-gates.sh" --release
fi
