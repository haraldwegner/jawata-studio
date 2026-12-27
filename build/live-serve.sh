# Live serve: a real engine and the studio's real door, kept up until they are stopped, for a window run of the other repository.
#
# WHY IT EXISTS (sprint 28l, C4 fix round, ledger row 28l-arch-12 follows the same start). build/live-screens-compare.sh starts
# both and tears them down at its own end, which is too short for a window run that needs the engine and the door while it
# runs. This script starts the same two (the engine jar on a free port with a token, the studio binary with --background under
# a scratch HOME), writes where they are into /tmp/c4-live/serve.json, and stays up until it is stopped.
#
# Usage:  bash build/live-serve.sh <engine dist folder> <studio binary>
# Exit:   0 when it is stopped; 2 when it could not start (usage, HOME not under /tmp, no engine jar, no executable studio
#         binary, no java or curl, or /tmp/c4-live/serve.json names an engine that answers: "already serving").
# Output: /tmp/c4-live/serve.json, one JSON object with engineUrl, engineToken, doorUrl, doorKey, enginePid, studioPid, scriptPid
#         and workspace; written only after the engine is ready and the studio's door file is read.
# Stop:   kill <scriptPid>. The trap kills the studio and the engine by their recorded pids only (kill, then wait; never by
#         name), removes /tmp/c4-live/serve.json and /tmp/c4-live/serve, and exits 0.
# Folders: everything this run writes is under /tmp/c4-live/serve/ (ws, store, home, out). The folder /tmp/c4-live and its
#         other contents are never removed or touched.
set -uo pipefail

# LIVE_SERVE_ROOT is for this script's own test: it moves every path of the run to another folder, so the test never touches /tmp/c4-live.
SERVE_ROOT="${LIVE_SERVE_ROOT:-/tmp/c4-live}"
SERVE="$SERVE_ROOT/serve"
SERVE_JSON="$SERVE_ROOT/serve.json"

usage() {
    echo "usage: bash build/live-serve.sh <engine dist folder> <studio binary>"
}

if [ "${1:-}" = "--help" ] || [ "${1:-}" = "-h" ]; then
    usage
    echo "starts a live engine and the studio's door and writes /tmp/c4-live/serve.json; stop it with: kill <scriptPid>"
    echo "exit: 0 when stopped; 2 could not start"
    exit 0
fi
[ "$#" -eq 2 ] || { usage >&2; exit 2; }
# The studio runs under a scratch HOME, and this run never touches the real one.
case "${HOME:-}" in
    /tmp/*) ;;
    *) echo "HOME must point under /tmp (the real HOME is never touched); it is: ${HOME:-}" >&2; exit 2 ;;
esac
DIST="$1"
STUDIO="$2"
[ -f "$DIST/jawata.jar" ] || { echo "no engine at $DIST/jawata.jar" >&2; exit 2; }
[ -x "$STUDIO" ] || { echo "no executable studio binary at $STUDIO" >&2; exit 2; }
command -v java >/dev/null 2>&1 || { echo "no java on the PATH" >&2; exit 2; }
command -v curl >/dev/null 2>&1 || { echo "no curl on the PATH" >&2; exit 2; }

# A serve.json whose engine answers is another run's: this run does not take it over. A serve.json whose engine does not
# answer is stale: it is removed and this run goes on to start. The engine's address is tested, never a pid of the old file.
if [ -f "$SERVE_JSON" ]; then
    OLD_URL="$(sed -n 's/.*"engineUrl": *"\([^"]*\)".*/\1/p' "$SERVE_JSON" | head -1)"
    if [ -n "$OLD_URL" ] && curl --noproxy '*' --max-time 10 -s -o /dev/null "${OLD_URL%/screens}/mcp"; then
        echo "already serving: $SERVE_JSON names engineUrl $OLD_URL, which answered" >&2
        exit 2
    fi
    rm -f "$SERVE_JSON"
    echo "stale serve.json removed: ${OLD_URL:-(no engineUrl)} did not answer"
fi

WS="$SERVE/ws"
STORE="$SERVE/store"
HOME_DIR="$SERVE/home"
OUT="$SERVE/out"
# A run that was killed (SIGKILL, exit 137) never ran its trap and left its folder: its old stores and its old studio-door.json must not be taken over.
rm -rf "$SERVE"
mkdir -p "$WS" "$STORE" "$HOME_DIR/.config" "$HOME_DIR/.local/share" "$HOME_DIR/.cache" "$OUT"
ENGINE_PID=""
STUDIO_PID=""
HOLD_PID=""
ENGINE_LOG="$OUT/engine.log"
STUDIO_LOG="$OUT/studio.log"

# Stops what this run started, by its recorded pids, then removes what this run wrote.
cleanup() {
    [ -n "$HOLD_PID" ] && kill "$HOLD_PID" 2>/dev/null
    [ -n "$STUDIO_PID" ] && kill "$STUDIO_PID" 2>/dev/null
    [ -n "$STUDIO_PID" ] && wait "$STUDIO_PID" 2>/dev/null
    [ -n "$ENGINE_PID" ] && kill "$ENGINE_PID" 2>/dev/null
    [ -n "$ENGINE_PID" ] && wait "$ENGINE_PID" 2>/dev/null
    rm -f "$SERVE_JSON"
    rm -rf "$SERVE"
}
# A signal makes the wait below return with a status of 128 or more; that is a stop, so the script exits 0.
on_stop() {
    local rc="$1"
    cleanup
    if [ "$rc" -ge 128 ]; then exit 0; fi
    exit "$rc"
}
trap 'on_stop $?' EXIT INT TERM HUP

# Free port and token. The token is the listener's Bearer key: the /screens route is mounted behind it (HttpTransport.mount).
PORT="$("$(dirname "$0")/with-node.sh" node -e "const s = require('net').createServer(); s.listen(0, '127.0.0.1', () => { process.stdout.write(String(s.address().port)); s.close(); });")"
TOKEN="$("$(dirname "$0")/with-node.sh" node -e "process.stdout.write(require('crypto').randomBytes(16).toString('hex'))")"
[ -n "$PORT" ] && [ -n "$TOKEN" ] || { echo "could not choose a port and a token" >&2; exit 2; }

# The engine, as build/live-screens-compare.sh starts it: the user.home property is the scratch home, and no store property.
unset JAWATA_DOOR_PROGRAM JAWATA_DOOR_ROUTES
MAVEN_OPTS="-Duser.home=$HOME_DIR" java -Duser.home="$HOME_DIR" -jar "$DIST/jawata.jar" -data "$WS" -port "$PORT" -token "$TOKEN" > "$ENGINE_LOG" 2>&1 &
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
bash "$(dirname "$0")/live-seed-inputs.sh" "${LIVE_INPUTS_ROOT:-/tmp/c4-live-inputs}" "$HOME_DIR/.config/jawata-studio" || { echo "could not seed the live inputs" >&2; exit 2; }

# The studio's real door: the studio binary in background mode, under the scratch HOME and XDG folders.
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
read -r DOOR_URL DOOR_KEY < <("$(dirname "$0")/with-node.sh" node -e "const d = JSON.parse(require('fs').readFileSync(process.argv[1], 'utf8')); process.stdout.write(d.url + ' ' + d.key);" "$DOOR")
[ -n "$DOOR_URL" ] && [ -n "$DOOR_KEY" ] || { echo "studio-door.json holds no url and key" >&2; exit 2; }

# Written only now: the engine is ready and the door is read.
cat > "$SERVE_JSON" <<EOF
{
  "engineUrl": "http://127.0.0.1:$PORT/screens",
  "engineToken": "$TOKEN",
  "doorUrl": "$DOOR_URL",
  "doorKey": "$DOOR_KEY",
  "enginePid": $ENGINE_PID,
  "studioPid": $STUDIO_PID,
  "scriptPid": $$,
  "workspace": "$WS"
}
EOF
echo "serving: $SERVE_JSON written; stop with: kill $$"

# Stays up until a signal: the wait returns at once when the trap runs.
while :; do
    sleep 3600 &
    HOLD_PID=$!
    wait "$HOLD_PID"
done
