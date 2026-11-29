#!/usr/bin/env bash
# jawata-gate: release
# THE ONE-SERVER CHECK AS A RELEASE GATE (Sprint 28h-bugfixes D2, step 1.9).
#
# Every client reaches jawata through ONE server: the forwarder, which reads the studio's routes file and sends
# each call to the engine of the workspace it names. scripts/one-server-check.py proves that with a real headless
# Claude session against three throwaway engines: the tool list is loaded once, each workspace is answered by its
# own engine, a call naming nothing is answered by the session's folder, and the session survives a studio
# restart. The release gates of jawata-mcp, jawata-studio and jawata-chat all call THIS script, so a release of
# any of the three that breaks the one server is refused.
#
# It needs the three repositories side by side (jawata-mcp, jawata-studio, jawata-chat in one folder), the engine
# distribution built (jawata-mcp: build/dist/target/dist/jawata.jar) and the claude program. It builds the
# forwarder from this tree first, so the check never runs a stale copy.
#
# Usage:  build/one-server-gate.sh [--plant-break drop-workspace] [--evidence <file>]
#         --plant-break drop-workspace leaves one workspace out of the routes the forwarder reads; the gate must
#         then go red. That is how each release gate proves it can fail; through a gate, set
#         JAWATA_PLANT_BREAK=drop-workspace instead.
# Exit:   0 = the one server works · 1 = a check failed · 2 = the check COULD NOT RUN (not a pass)
set -uo pipefail

STUDIO="$(cd "$(dirname "$0")/.." && pwd)"
MCP="${JAWATA_MCP:-$(cd "$STUDIO/.." && pwd)/jawata-mcp}"
DIST="$MCP/build/dist/target/dist"
SAMPLES="$MCP/org.jawata.core.tests/test-resources/sample-projects"
FORWARDER="$STUDIO/src-tauri/target/release/jawata-forwarder"

if [ ! -f "$DIST/jawata.jar" ]; then
    echo "COULD NOT RUN: no engine distribution at $DIST (build jawata-mcp first:"
    echo "  ./mvnw -q -f build/pom.xml clean package -DskipTests). Nothing was checked."
    exit 2
fi
if [ ! -d "$SAMPLES" ]; then
    echo "COULD NOT RUN: no sample projects at $SAMPLES. Nothing was checked."
    exit 2
fi
if ! ( cd "$STUDIO/src-tauri" && cargo build --release -q -p jawata-forwarder ); then
    echo "COULD NOT RUN: the forwarder did not build from $STUDIO. Nothing was checked."
    exit 2
fi

# JAWATA_PLANT_BREAK=drop-workspace plants the break through a caller's gate (the three release gates pass no arguments).
PLANT=()
if [ -n "${JAWATA_PLANT_BREAK:-}" ]; then
    PLANT=(--plant-break "$JAWATA_PLANT_BREAK")
fi
python3 "$STUDIO/scripts/one-server-check.py" --dist "$DIST" --forwarder "$FORWARDER" --samples "$SAMPLES" "${PLANT[@]}" "$@"
RC=$?
case "$RC" in
    0) echo "ok: the one server works (tool list once, each workspace its engine, the folder's default, a restart survived)." ;;
    1) echo "FAILED: the one-server check. A client would not reach every workspace through the one jawata server." ;;
    *) echo "FAILED: the one-server check could NOT RUN (exit $RC). Nothing was checked."; RC=2 ;;
esac
exit "$RC"
