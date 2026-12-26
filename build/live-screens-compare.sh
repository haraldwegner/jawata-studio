#!/usr/bin/env bash
# Live comparison of the screen calls: a real engine and the studio's real door, on one scratch workspace.
#
# WHY IT EXISTS (sprint 28l, C4 studio piece 3, instruments 2a and 2c). The screen answers of the engine and of the studio
# are checked against recorded fixtures only by the engine's own tests; this runs both live. It starts the engine jar on a
# free port with a token (the pattern of build/end-to-end-test.sh), starts the studio binary with --background under a
# scratch HOME, calls each screen call (the 13 engine calls through the engine's /screens route, the 40 manager calls through
# the studio's /call/<name>; the SKIPPED calls of build/compare-screen-answers.mjs are not called), writes every answer into one answers file, and compares
# that file by SHAPE with the recorded fixtures (build/compare-screen-answers.mjs). Fixed values are not compared.
#
# Usage:  bash build/live-screens-compare.sh <engine dist folder> <studio binary> <fixtures folder>
# Exit:   0 every compared call equal; 1 a difference, a missing call or an error; 2 could not run.
# Output: the answers file /tmp/live-screens-answers.json, and the comparison on stdout.
# Stops only the processes it started, by the pids it recorded (kill <pid>, wait); never by name.
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CALL_TIMEOUT=60
ANSWERS=/tmp/live-screens-answers.json
# The recorded host-only paths (ScreenGroup1MemoryComparisonTest.HOST_ONLY, ScreenGroup2ComparisonTest.HOST_ONLY).
HOST_ONLY="knowledgeStatus:mode,fieldStatus:store.millis,fieldSetSilence:store.millis"
ENGINE_CALLS="knowledgeStatus experienceVerb fieldStatus fieldSetSilence seatsView seatChange brainsStatus brainProbe conversationBrains conversationModels brainConnect seatConfigSave seatConfigApply"
MANAGER_CALLS="updateSettings workflowView getDashboard addProject setProjectWorkspace renameWorkspace setWorkspaceMaxHeap setWorkspacePlansFolder setWorkspaceDebuggable deleteWorkspace renameProject deleteProject startAllRuntimes stopAllRuntimes reloadAllRuntimes deleteAllProjects discoverWorkspaceProjects scanFolderForProjects importWorkspaceProjects permissionsView savePermissions redetectMcpClientPaths downloadOrUpdateJawata startRuntime stopRuntime getRuntimeStatus getServicesInventory cleanLogs cleanWorkspaces cleanGeneratedData probeServices deployToAgents deploySeats workspaceReadability eclipseWorkspaces forgetEclipseWorkspace editorUpdatePrompts answerEditorUpdate resolutionStatus engineVersions"

usage() {
    echo "usage: bash build/live-screens-compare.sh <engine dist folder> <studio binary> <fixtures folder>"
}

if [ "${1:-}" = "--help" ] || [ "${1:-}" = "-h" ]; then
    usage
    echo "exit: 0 every compared call equal; 1 a difference, a missing call or an error; 2 could not run"
    exit 0
fi
[ "$#" -eq 3 ] || { usage >&2; exit 2; }
# binding 5: the studio runs under a scratch HOME, and this run never touches the real one.
case "${HOME:-}" in
    /tmp/*) ;;
    *) echo "HOME must point under /tmp (binding 5: the real HOME is never touched); it is: ${HOME:-}" >&2; exit 2 ;;
esac
DIST="$1"
STUDIO="$2"
FIXTURES="$3"
[ -f "$DIST/jawata.jar" ] || { echo "no engine at $DIST/jawata.jar" >&2; exit 2; }
[ -x "$STUDIO" ] || { echo "no studio binary at $STUDIO" >&2; exit 2; }
[ -d "$FIXTURES" ] || { echo "no fixtures folder at $FIXTURES" >&2; exit 2; }
command -v java >/dev/null 2>&1 || { echo "no java on the PATH" >&2; exit 2; }
command -v curl >/dev/null 2>&1 || { echo "no curl on the PATH" >&2; exit 2; }

SCRATCH="$(mktemp -d /tmp/c4s-live.XXXXXX)" || exit 2
WS="$SCRATCH/ws"
STORE="$SCRATCH/store"
HOME_DIR="$SCRATCH/home"
OUT="$SCRATCH/out"
STREAM="$SCRATCH/stream.txt"
# The engine's stores, under the scratch HOME. The engine is started with its user.home property set to the scratch home (inside
# the namespace user.home is /root, where seatConfigApply could not write), so the seat store is the engine's own default,
# <user.home>/.local/share/jawata/seats-brains, and no store path is passed to it (C4 fix round, arch-12).
SEATS_FILE="$HOME_DIR/.local/share/jawata/seats-brains"
mkdir -p "$WS" "$STORE" "$HOME_DIR/.config" "$HOME_DIR/.local/share" "$HOME_DIR/.cache" "$HOME_DIR/seats" "$OUT"
ENGINE_PID=""
STUDIO_PID=""
STREAM_PID=""

# Stops what this run started, by its recorded pids, then removes the scratch folder. EXIT alone is not enough: a shell
# killed by a signal can exit without running it, so the signals are trapped as well.
cleanup() {
    [ -n "$STREAM_PID" ] && kill "$STREAM_PID" 2>/dev/null
    [ -n "$STUDIO_PID" ] && kill "$STUDIO_PID" 2>/dev/null
    [ -n "$STUDIO_PID" ] && wait "$STUDIO_PID" 2>/dev/null
    [ -n "$ENGINE_PID" ] && kill "$ENGINE_PID" 2>/dev/null
    [ -n "$ENGINE_PID" ] && wait "$ENGINE_PID" 2>/dev/null
    # What the run left in its scratch folder, and how often the engine said it could not save, kept for the check after the run.
    find "$SCRATCH" -type f > /tmp/c4-live-scratch-files.txt 2>/dev/null
    grep -c 'could not be saved' "${ENGINE_LOG:-/dev/null}" > /tmp/c4-live-engine-unsaved.txt 2>/dev/null
    rm -rf "$SCRATCH"
}
trap cleanup EXIT INT TERM HUP

record() {   # record <source> <call> <state> <text>
    printf '%s %s %s\n' "$1" "$3" "$4" | tr -d '\n' > "$OUT/$2.status"
    printf '\n' >> "$OUT/$2.status"
}

seat_sha() {   # seat_sha -> the sha256 of the seat store file, or the word absent when there is none
    if [ -f "$SEATS_FILE" ]; then sha256sum "$SEATS_FILE" | cut -d' ' -f1; else echo absent; fi
}

seat_report() {   # seat_report <call> <seat store sha256 before the call>: prints one SEATSTORE line for seatChange and seatConfigApply only
    local after changed
    case "$1" in
        seatChange|seatConfigApply)
            after="$(seat_sha)"
            if [ "$2" = "$after" ]; then changed=no; else changed=yes; fi
            echo "SEATSTORE after $1: changed=$changed before=$2 after=$after"
            ;;
    esac
}

inputs_of() {   # inputs_of <call> -> the recorded inputs of the call, or {}
    "$ROOT/build/with-node.sh" node --input-type=module -e \
        "import { loadFixtures } from '$ROOT/build/compare-screen-answers.mjs'; const f = loadFixtures(process.argv[1]); process.stdout.write(JSON.stringify(f[process.argv[2]]?.inputs ?? {}));" \
        "$FIXTURES" "$1"
}

# Free port and token. The token is the listener's Bearer key: the /screens route is mounted behind it (HttpTransport.mount).
PORT="$("$ROOT/build/with-node.sh" node -e "const s = require('net').createServer(); s.listen(0, '127.0.0.1', () => { process.stdout.write(String(s.address().port)); s.close(); });")"
TOKEN="$("$ROOT/build/with-node.sh" node -e "process.stdout.write(require('crypto').randomBytes(16).toString('hex'))")"
[ -n "$PORT" ] && [ -n "$TOKEN" ] || { echo "could not choose a port and a token" >&2; exit 2; }

# The engine, as build/end-to-end-test.sh starts it.
unset JAWATA_DOOR_PROGRAM JAWATA_DOOR_ROUTES
ENGINE_LOG="$SCRATCH/engine.log"
java -Duser.home="$HOME_DIR" -jar "$DIST/jawata.jar" -data "$WS" -port "$PORT" -token "$TOKEN" > "$ENGINE_LOG" 2>&1 &
ENGINE_PID=$!
ready=""
for _ in $(seq 1 120); do
    grep -q "READY\|Server started\|listening" "$ENGINE_LOG" 2>/dev/null && { ready=1; break; }
    kill -0 "$ENGINE_PID" 2>/dev/null || { echo "the engine died on startup:" >&2; tail -20 "$ENGINE_LOG" >&2; exit 2; }
    sleep 1
done
[ -n "$ready" ] || { echo "the engine did not report ready within 120 seconds" >&2; tail -20 "$ENGINE_LOG" >&2; exit 2; }

# The preconditions of the screen calls that carry inputs (sprint 28l C4 fix F1l): one shared script makes /tmp/c4-live-inputs new and
# seeds the studio's project store in the scratch HOME, before the studio starts and reads it.
# LIVE_INPUTS_ROOT moves the inputs folder (default /tmp/c4-live-inputs; it must start with /tmp/c4-), so a test never touches the folder of a live run.
bash "$ROOT/build/live-seed-inputs.sh" "${LIVE_INPUTS_ROOT:-/tmp/c4-live-inputs}" "$HOME_DIR/.config/jawata-studio" || { echo "could not seed the live inputs" >&2; exit 2; }

# The studio's real door: the studio binary in background mode, under the scratch HOME and XDG folders.
STUDIO_LOG="$SCRATCH/studio.log"
env HOME="$HOME_DIR" XDG_CONFIG_HOME="$HOME_DIR/.config" XDG_DATA_HOME="$HOME_DIR/.local/share" XDG_CACHE_HOME="$HOME_DIR/.cache" \
    "$STUDIO" --background > "$STUDIO_LOG" 2>&1 &
STUDIO_PID=$!
DOOR=""
for _ in $(seq 1 120); do
    DOOR="$(find "$HOME_DIR" -name studio-door.json 2>/dev/null | head -1)"
    [ -n "$DOOR" ] && break
    kill -0 "$STUDIO_PID" 2>/dev/null || { echo "the studio died on startup:" >&2; tail -20 "$STUDIO_LOG" >&2; exit 2; }
    sleep 1
done
[ -n "$DOOR" ] || { echo "the studio wrote no studio-door.json within 120 seconds" >&2; tail -20 "$STUDIO_LOG" >&2; exit 2; }
read -r URL KEY < <("$ROOT/build/with-node.sh" node -e "const d = JSON.parse(require('fs').readFileSync(process.argv[1], 'utf8')); process.stdout.write(d.url + ' ' + d.key);" "$DOOR")
[ -n "$URL" ] && [ -n "$KEY" ] || { echo "studio-door.json holds no url and key" >&2; exit 2; }

# The events stream of the engine's /screens route: one connection, every answer arrives on it as a data line.
CONN="c4s-$$"
curl -sN --max-time 1800 -H "Authorization: Bearer $TOKEN" "http://127.0.0.1:$PORT/screens/events?conn=$CONN" > "$STREAM" 2>/dev/null &
STREAM_PID=$!

# The 13 engine calls, through /screens. Each POST answers 202; the answer comes on the stream with the same id.
n=0
for name in $ENGINE_CALLS; do
    n=$((n + 1))
    args="$(inputs_of "$name")"
    seat_before="$(seat_sha)"
    code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 -X POST -H "Authorization: Bearer $TOKEN" \
        -H 'Content-Type: application/json' \
        --data "{\"jsonrpc\":\"2.0\",\"id\":$n,\"method\":\"$name\",\"params\":$args}" \
        "http://127.0.0.1:$PORT/screens?conn=$CONN")"
    if [ "$code" != "202" ]; then
        record engine "$name" error "POST /screens answered HTTP $code"
        seat_report "$name" "$seat_before"
        continue
    fi
    arrived=""
    for _ in $(seq 1 "$CALL_TIMEOUT"); do
        grep -q "\"id\": \?$n[,}]" "$STREAM" 2>/dev/null && { arrived=1; break; }
        sleep 1
    done
    if [ -n "$arrived" ]; then record engine "$name" answered "$n"; else record engine "$name" timeout ""; fi
    seat_report "$name" "$seat_before"
done

# The skipped calls and their reasons, read once from the comparison module's table (its --print-skipped: name, TAB, reason).
SKIP_TABLE="$("$ROOT/build/with-node.sh" node "$ROOT/build/compare-screen-answers.mjs" --print-skipped)" || { echo "could not read the skipped table" >&2; exit 2; }
SKIPPED_CALLS="$(printf '%s\n' "$SKIP_TABLE" | cut -f1 | tr '\n' ' ')"

# The 40 manager calls, through the studio's door: POST <url>/call/<name>, the arguments as the JSON body.
for name in $MANAGER_CALLS; do
    case " $SKIPPED_CALLS " in
        *" $name "*)
            reason="$(printf '%s\n' "$SKIP_TABLE" | awk -F'\t' -v n="$name" '$1 == n { print $2; exit }')"
            record studio "$name" skipped "$reason"
            continue
            ;;
    esac
    args="$(inputs_of "$name")"
    code="$(curl -s -o "$OUT/$name.body" -w '%{http_code}' --max-time "$CALL_TIMEOUT" -X POST \
        -H "Authorization: Bearer $KEY" -H 'Content-Type: application/json' --data "$args" "$URL/call/$name")"
    rc=$?
    if [ "$rc" -eq 28 ]; then
        record studio "$name" timeout ""
    elif [ "$rc" -ne 0 ]; then
        record studio "$name" error "curl exit $rc"
    elif [ "$code" != "200" ]; then
        record studio "$name" error "HTTP $code $(head -c 160 "$OUT/$name.body" | tr -d '\n')"
    else
        record studio "$name" answered ""
    fi
done

# One answers file: every call with its source, and either its answer, its error, its skip reason, or a timeout.
CALL_ORDER="$ENGINE_CALLS $MANAGER_CALLS" OUT_DIR="$OUT" ANSWERS_FILE="$ANSWERS" STREAM_FILE="$STREAM" CALL_SECONDS="$CALL_TIMEOUT" "$ROOT/build/with-node.sh" node --input-type=module - <<'JS'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const out = process.env.OUT_DIR;
const seconds = process.env.CALL_SECONDS;
const messages = readFileSync(process.env.STREAM_FILE, 'utf8')
  .split('\n')
  .filter((line) => line.startsWith('data: '))
  .map((line) => { try { return JSON.parse(line.slice(6)); } catch { return null; } })
  .filter(Boolean);
const answers = {};
// The calls in the order the script ran them (engine calls, then manager calls), so a reader that sends them on sends them in that order;
// a status file of a call outside that order follows, by name.
const order = [...new Set((process.env.CALL_ORDER ?? '').split(' ').filter(Boolean))];
const present = readdirSync(out).filter((f) => f.endsWith('.status')).map((f) => f.slice(0, -'.status'.length));
const names = [...order.filter((n) => present.includes(n)), ...present.filter((n) => !order.includes(n)).sort()];
for (const name of names) {
  const file = `${name}.status`;
  const [source, state, ...rest] = readFileSync(join(out, file), 'utf8').trim().split(' ');
  const text = rest.join(' ');
  const entry = { source, ok: false };
  if (state === 'answered' && source === 'engine') {
    const message = messages.find((m) => m.id === Number(text));
    if (!message) entry.error = `no answer carried id ${text}`;
    else if (message.error) entry.error = message.error.message ?? 'the call failed';
    else { entry.ok = true; entry.answer = message.result; }
  } else if (state === 'answered') {
    try { entry.ok = true; entry.answer = JSON.parse(readFileSync(join(out, `${name}.body`), 'utf8')); }
    catch { entry.error = 'the answer is not JSON'; }
  } else if (state === 'skipped') {
    entry.skipped = rest.length ? text : 'skipped';
  } else if (state === 'timeout') {
    entry.error = `did not answer within ${seconds} seconds`;
  } else {
    entry.error = text || state;
  }
  answers[name] = entry;
}
writeFileSync(process.env.ANSWERS_FILE, `${JSON.stringify(answers, null, 2)}\n`);
console.log(`WROTE ${process.env.ANSWERS_FILE} ${Object.keys(answers).length} calls`);
JS
[ -f "$ANSWERS" ] || { echo "the answers file was not written" >&2; exit 2; }

# The comparison by shape with the recorded fixtures.
# The calls the manager owns and the engine does not answer (arch-10): their old recordings in the fixtures are not compared.
MANAGER_ONLY="$(for name in $MANAGER_CALLS; do case " $ENGINE_CALLS " in *" $name "*) ;; *) printf '%s,' "$name" ;; esac; done)"
"$ROOT/build/with-node.sh" node "$ROOT/build/compare-screen-answers.mjs" --fixtures "$FIXTURES" --answers "$ANSWERS" --host-only "$HOST_ONLY" --manager-only "$MANAGER_ONLY"
RC=$?
case "$RC" in
    0) exit 0 ;;
    1) exit 1 ;;
    *) exit 2 ;;
esac
