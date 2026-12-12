#!/usr/bin/env bash
# The LOCAL gate run for jawata-studio — 2026-09-09, Harald's ruling:
# "There shouldn't be a gate in the ci but on this machine! Having the ci in the
# gate and firing on this as the last step is nonsense."
#
# WHY THIS FILE EXISTS. jawata-studio had no local suite runner at all: the local
# flow was `cargo test --workspace` and nothing else, while three committed gates
# lived in build/ and ran only in the release job — or, in one case, nowhere.
# Measured that day:
#
#     seam-gate       CI refs=1   local refs=0
#     unwired-gate    CI refs=1   local refs=0
#     guard-probe     CI refs=0   local refs=0     <- runs NEVER
#
# What that cost, on the day it was measured: the v4.2.0 release failed on the
# hollow-wiring gate because `parse_netstat_pid` is reached only by test code on a
# non-Windows build. That was true for a day, in commits whose issues were already
# closed on the tracker, and nothing on this machine could say so — the first thing
# to look was the release job, on the fifth platform, after four had already built
# and uploaded. jawata-mcp failed the identical gate in the same hour.
#
# A gate whose only run is the last step before publishing cannot do the job it
# exists for. Its subject is code BUILT AND NOT WIRED, which you want to hear about
# while you still remember writing it.
#
# Usage:  build/run-gates.sh             the local gates
#         build/run-gates.sh --release   the local gates, then the release-only gates (the one-server check, which
#                                        starts three engines and a real Claude session and so is not run per commit)
# Exit:   0 = everything green · 1 = a gate failed · 2 = a gate COULD NOT RUN
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
RELEASE=0
case "${1:-}" in
    --release) RELEASE=1 ;;
    "") ;;
    *) echo "usage: build/run-gates.sh [--release]"; exit 2 ;;
esac

# THE HOOK SIDECAR FIRST, as the release job does (REL44-1, caught in the act at the 4.4.1 gate).
# tauri.conf.json declares externalBin ["binaries/jawata-hook"], and Tauri's build script copies
# binaries/jawata-hook-<triple> into target/debug/ as `jawata-hook` — the very path the hook's
# integration tests run (CARGO_BIN_EXE_jawata-hook). On this machine that file was a build from
# 7 August: after any change that re-runs the build script (a version bump in tauri.conf.json),
# the tests ran the August hook — 4,969,944 bytes against a current ~60 MB — and the one rule it
# lacked failed. Building the sidecar from the current source first makes that copy current.
echo "=== sidecar: the hook, built from this tree ==="
if ! "$ROOT/build/build-hook-sidecar.sh"; then
    echo "COULD NOT RUN: the hook sidecar did not build, and the suite would test whatever"
    echo "stale copy src-tauri/binaries holds."
    exit 2
fi

echo "=== suite: the Rust workspace ==="
( cd "$ROOT/src-tauri" && cargo test --workspace )
SUITE=$?
if [ "$SUITE" -ne 0 ]; then
    echo "FAILED: the workspace suite. The gates below are NOT run — they would be"
    echo "reporting on a tree whose tests do not pass."
    exit 1
fi

echo
echo "=== gate: hollow wiring (items reached only by test code) ==="
# EXIT 2 IS NOT A PASS. The gate answers 2 when it could not run at all — no cargo,
# no baseline, a compile error, or a comparison that collapsed. Reading that as green
# is how a gate becomes decoration, so it is failed distinctly and says why.
"$ROOT/build/unwired-gate.sh"
UNWIRED=$?
if [ "$UNWIRED" -eq 2 ]; then
    echo "FAILED: the hollow-wiring gate could NOT RUN (exit 2) — nothing was checked."
    exit 2
elif [ "$UNWIRED" -ne 0 ]; then
    exit "$UNWIRED"
fi

echo
echo "=== gate: the frontend type pass ==="
# THE ONLY AUTOMATED READING A .svelte FILE GETS. No test renders a component, so
# every .svelte file is uncovered by the Rust suite above and by the unit tests
# below. `svelte-check` is therefore not a nicety here, and until Sprint 28f it
# was wired into no gate at all. Found at C1, while shipping a MemoryView change
# that nothing else in this tree could have read.
#
# EXIT 2 IS NOT A PASS, for the same reason the gate above says so: a missing
# node_modules or an npm that is not there must fail distinctly rather than look
# green. `npm run check` exits 1 on a type error and non-zero when it cannot run,
# so the two are separated by asking whether the tool is present first.
if [ ! -d "$ROOT/node_modules" ]; then
    echo "FAILED: the frontend type pass could NOT RUN — no node_modules in $ROOT."
    echo "Run 'npm install' first. Nothing about the frontend was checked."
    exit 2
fi
( cd "$ROOT" && npm run --silent check )
TYPES=$?
if [ "$TYPES" -ne 0 ]; then
    echo "FAILED: the frontend type pass. A .svelte or .ts error is invisible to every"
    echo "other gate here, because nothing else in this repository reads that code."
    exit 1
fi

echo
echo "=== gate: the frontend unit tests ==="
# 28h: src/lib/*.test.mjs existed and no gate ran it, so a red test there held nothing back.
( cd "$ROOT" && npm test --silent )
UNIT=$?
if [ "$UNIT" -ne 0 ]; then
    echo "FAILED: the frontend unit tests (npm test, exit $UNIT)."
    exit 1
fi

echo
echo "=== gate: the Help page names every tab ==="
# 2026-10-21, his walkthrough: Help never mentioned Reporting or Seats. Exit 2 is "nothing was checked".
"$ROOT/build/help-gate.sh"
HELP=$?
if [ "$HELP" -ne 0 ]; then
    echo "FAILED: the help gate (exit $HELP). A tab the app has must have a section in src/assets/help.md."
    exit "$HELP"
fi

echo
echo "=== gate: no symbolic link is tracked ==="
# S19-68. The 4.4.16 release commit carried a link named node_modules to a folder on the machine that built it, because
# the ignore pattern matched directories only. The repository holds no link; a tracked one is a path on one machine.
LINKS="$(git -C "$ROOT" ls-files -s | awk '$1 == "120000" { print $4 }')"
if [ -n "$LINKS" ]; then
    echo "FAILED: the repository tracks a symbolic link (a path on one machine):"
    echo "$LINKS"
    exit 1
fi
echo "ok: no symbolic link is tracked."

echo
echo "=== gate: no screen spells out the live-workspace rule ==="
# S19-10. Exit 2 is "nothing was checked".
"$ROOT/build/live-rule-gate.sh" --selftest && "$ROOT/build/live-rule-gate.sh"
LIVE=$?
if [ "$LIVE" -ne 0 ]; then
    echo "FAILED: the live-rule gate (exit $LIVE). Read workspace liveness from the status record's live field."
    exit "$LIVE"
fi

echo
echo "=== gate: every architect report carries its D4 section ==="
# Sprint 28g Stage 6. Exit 2 is "nothing was checked", which is not a pass.
"$ROOT/build/architect-d4-gate.sh"
D4=$?
if [ "$D4" -ne 0 ]; then
    echo "FAILED: the D4 gate (exit $D4). A checkpoint report must say what it asked the"
    echo "experience store and the pattern catalogue and what it selected, or that it selected none."
    exit "$D4"
fi

echo
echo "=== gate: the engine-surface check can fail ==="
# The studio's copy of the engine's tool surface (src-tauri/engine-surface.json) is compared with the
# published engine in the release job. This proves the comparison fails when it should: on a flipped
# flag, a dropped tool, a dropped retired name, an engine that does not publish the flag.
"$ROOT/build/engine-surface-selftest.sh"
SURFACE=$?
if [ "$SURFACE" -ne 0 ]; then
    echo "FAILED: the engine-surface self-test (exit $SURFACE). The release job's comparison would not be trusted."
    exit "$SURFACE"
fi

echo
echo "=== gate: the engine pin check can fail ==="
# 28i R1.1 D4: build/engine.pin names the engine the release CI compares against, and the CI workflow resolves that tag
# and never the engine's latest release. This proves the pin check fails when the pin or the workflow is wrong.
"$ROOT/build/engine-pin-selftest.sh"
PINSELF=$?
if [ "$PINSELF" -ne 0 ]; then
    echo "FAILED: the engine-pin self-test (exit $PINSELF). The pin file and the workflow's engine tag disagree, or the check cannot fail."
    exit "$PINSELF"
fi

echo
echo "=== gate: the release-gate wrapper passes its exit code ==="
# 28i R1.1 S1: build/release-gate.sh is the release gate the engine's publish tool starts, and its exit code is the verdict.
# This proves the wrapper passes the local release check's exit code through unchanged, both ways.
"$ROOT/build/release-gate-selftest.sh"
RGSELF=$?
if [ "$RGSELF" -ne 0 ]; then
    echo "FAILED: the release-gate self-test (exit $RGSELF). build/release-gate.sh does not pass the local release check's exit code through."
    exit "$RGSELF"
fi

echo
echo "=== gate: the commit-msg hook refuses every agent the pre-commit hook names ==="
# 28h Stage 27 (the C27 audit, finding 2): the two hooks and the engine's GitTool keep separate lists of agent names; this
# proves the commit-msg hook can fail and that every name in the pre-commit hook's own list is refused here too.
"$ROOT/build/commit-msg-hook-selftest.sh"
HOOKSELF=$?
if [ "$HOOKSELF" -ne 0 ]; then
    echo "FAILED: the commit-msg hook self-test (exit $HOOKSELF). The two hooks disagree about who an AI agent is."
    exit "$HOOKSELF"
fi

# NOT RUN HERE, AND EACH FOR ITS OWN STATED REASON rather than by omission:
#
#   build/seam-gate.sh   — drives the REAL hook binary against the REAL published
#     store over HTTP. It needs a live resident, so running it unconditionally here
#     would fail the local suite on a machine that simply has nothing deployed. A
#     gate that cries wolf gets ignored, which is worse than a gate that is absent.
#     It stays in the release job and is worth running by hand before a release.
#
#   build/engine-surface.sh check — asks the PUBLISHED engine what it lists and compares it with the
#     committed copy; it needs the engine's release and the network, so it runs in the release job and by
#     hand (build/engine-surface.sh check <jar> <record>) before a release.
#
#   build/guard-probe.sh — drives the INSTALLED binary at its deployed role name, so
#     it is a probe of a DEPLOYMENT rather than of this tree. It is referenced by
#     nothing at all today, CI included; that is worth a decision rather than a
#     silent wiring, and it is recorded here so the next reader meets it.
echo
echo "ALL LOCAL GATES GREEN."
if [ "$RELEASE" -eq 0 ]; then
    exit 0
fi

echo
echo "=== release gate: the studio's engine surface equals the pinned engine's ==="
# 28i R1.1 D5: the release job's comparison, run here before any tag. Downloads the engine named in build/engine.pin once into
# /tmp (reused after), then runs build/engine-surface.sh check against it. Exit 1 = a difference, 2 = could not run (no pass).
"$ROOT/build/engine-surface-pinned.sh"
PINNED=$?
if [ "$PINNED" -ne 0 ]; then
    echo "RELEASE GATE FAILED: the pinned-engine surface check (exit $PINNED). Refresh src-tauri/engine-surface.json from that engine or fix the pin."
    exit "$PINNED"
fi

echo
echo "=== release gate: the one server reaches every workspace ==="
# 28h-bugfixes D2, step 1.9: the same script the engine's and the chat's release gates call. Exit 2 is "nothing was checked".
"$ROOT/build/one-server-gate.sh"
ONE=$?
if [ "$ONE" -ne 0 ]; then
    echo "RELEASE GATE FAILED: the one-server check (exit $ONE)."
    exit "$ONE"
fi
echo
echo "ALL LOCAL AND RELEASE GATES GREEN."
exit 0
