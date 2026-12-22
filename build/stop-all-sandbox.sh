#!/usr/bin/env bash
# Runs the one ignored test stop_all_sandbox_ends_the_three_earlier_runs_and_no_other inside a sandbox
# (unshare --user --map-root-user --pid --fork --mount-proc). Takes no argument.
#
# Proof hook (for the planted-break check only): when JAWATA_STOP_ALL_SANDBOX_MARKER is set, its value is passed
# as JAWATA_SANDBOX instead of 1, so the test's first assertion (sandbox_ok) fails. Unset it for the real run.
#
# Its exit code is the test binary's exit code. Nothing here starts or signals a process by name or pattern;
# the only test run is the one named above, and --include-ignored is never used.
set -u

if [ "$#" -ne 0 ]; then
    echo "stop-all-sandbox: takes no argument (got $#)" >&2
    exit 2
fi

TEST_NAME=stop_all_sandbox_ends_the_three_earlier_runs_and_no_other
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC="$ROOT/src-tauri"
if [ ! -d "$SRC" ]; then
    echo "stop-all-sandbox: no folder $SRC" >&2
    exit 1
fi

WORK="$(mktemp -d /tmp/stop-all-sandbox.XXXXXX)" || { echo "stop-all-sandbox: mktemp failed" >&2; exit 1; }
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/home/xdg"

BUILD_LOG="/tmp/stop-all-sandbox-build.$$.log"
BUILD_ERR="/tmp/stop-all-sandbox-build.$$.err.log"
RUN_LOG="/tmp/stop-all-sandbox-run.$$.log"
echo "build log: $BUILD_LOG"
echo "run log:   $RUN_LOG"

# (c) Build the lib test binary outside the sandbox; nothing is run here.
( cd "$SRC" && cargo test --lib --no-run --message-format=json ) >"$BUILD_LOG" 2>"$BUILD_ERR"
BUILD_RC=$?
if [ "$BUILD_RC" -ne 0 ]; then
    echo "stop-all-sandbox: the build failed (exit $BUILD_RC); see $BUILD_ERR" >&2
    exit "$BUILD_RC"
fi

EXE="$(python3 -I - "$BUILD_LOG" <<'PY'
import json, sys
exe = None
for line in open(sys.argv[1]):
    line = line.strip()
    if not line.startswith('{'):
        continue
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if (m.get('reason') == 'compiler-artifact' and m.get('profile', {}).get('test')
            and m.get('executable') and m.get('target', {}).get('name') == 'jawata_studio_lib'):
        exe = m['executable']
if exe:
    print(exe)
sys.exit(0 if exe else 1)
PY
)"
if [ -z "$EXE" ] || [ ! -x "$EXE" ]; then
    echo "stop-all-sandbox: no lib test executable found in $BUILD_LOG" >&2
    exit 1
fi

# The test's full path as the binary's own --list shows it (--list starts no test).
MATCHES="$(cd "$SRC" && "$EXE" --list --ignored 2>/dev/null | grep -E "::${TEST_NAME}: test$" | sed 's/: test$//')"
COUNT="$(printf '%s\n' "$MATCHES" | grep -c .)"
if [ "$COUNT" -ne 1 ]; then
    echo "stop-all-sandbox: expected one ignored test named $TEST_NAME, found $COUNT" >&2
    exit 1
fi
TEST_PATH="$MATCHES"

MARKER="${JAWATA_STOP_ALL_SANDBOX_MARKER:-1}"

# (d) Run the one test inside the sandbox.
( cd "$SRC" && unshare --user --map-root-user --pid --fork --mount-proc \
    env HOME="$WORK/home" XDG_DATA_HOME="$WORK/home/xdg" JAWATA_SANDBOX="$MARKER" \
    "$EXE" --ignored --exact "$TEST_PATH" ) >"$RUN_LOG" 2>&1
RUN_RC=$?

RESULT_LINE="$(grep '^test result:' "$RUN_LOG" | tail -n 1)"
if [ -z "$RESULT_LINE" ]; then
    echo "stop-all-sandbox: no test result line; unshare or the test binary failed before a result (exit $RUN_RC); see $RUN_LOG" >&2
    if [ "$RUN_RC" -eq 0 ]; then exit 1; fi
    exit "$RUN_RC"
fi
echo "$RESULT_LINE"
if [ "$RUN_RC" -ne 0 ]; then
    grep -E 'FAILED|panicked' "$RUN_LOG" | head -n 5
fi
exit "$RUN_RC"
