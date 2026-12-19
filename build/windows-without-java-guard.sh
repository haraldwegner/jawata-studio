#!/bin/bash
# build/windows-without-java-guard.sh: the standing guard of the empty-tool-list defect.
# Starts a throwaway engine on an empty workspace (the window without Java), puts it
# behind the forwarder in agent mode, and checks that tools/list holds health_check,
# files and hire. Stops only the engine it started, by its recorded pid, and removes
# its work folder in every exit path. The engine's home and shared experience store
# live inside the work folder, never in the real home.
# usage: windows-without-java-guard.sh <engine distribution folder holding jawata.jar>
set -u

usage() { echo "usage: $0 <engine distribution folder holding jawata.jar>" >&2; exit 2; }

[ "$#" -eq 1 ] || usage
DIST="$1"
[ -f "$DIST/jawata.jar" ] || { echo "no jawata.jar in $DIST" >&2; usage; }

HERE="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${JAWATA_FORWARDER:-}"
[ -n "$BIN" ] || BIN="$HERE/src-tauri/target/debug/jawata-forwarder"
[ -x "$BIN" ] || { echo "forwarder binary missing: $BIN" >&2; exit 2; }

WORK="$(mktemp -d /tmp/wwj-guard.XXXXXX)" || exit 2
PIDFILE="$WORK/engine.pid"
PORT=""
PID=""

cleanup() {
  rc=$?
  if [ -s "$PIDFILE" ]; then
    PID="$(cat "$PIDFILE")"
    if [[ "$PID" =~ ^[0-9]+$ ]] && [ "$PID" -gt 1 ]; then
      kill "$PID" 2>/dev/null
      for _ in $(seq 1 20); do kill -0 "$PID" 2>/dev/null || break; sleep 0.5; done
      if kill -0 "$PID" 2>/dev/null; then
        echo "engine pid $PID STILL RUNNING"
      else
        echo "engine pid $PID stopped"
      fi
    fi
  fi
  if [ -n "$PORT" ]; then
    if (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null; then
      echo "port $PORT STILL LISTENING"
    else
      echo "port $PORT free"
    fi
  fi
  rm -rf "$WORK"
  exit $rc
}
trap cleanup EXIT

PORT="$(python3 -I -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1]);s.close()')"
TOKEN="$(python3 -I -c 'import secrets;print(secrets.token_hex(32))')"
mkdir -p "$WORK/data" "$WORK/cwd" "$WORK/windows-list" "$WORK/xdg" "$WORK/home"
printf '%s' '{"name":"windows-without-java","projects":[]}' > "$WORK/data/workspace.json"
(umask 077; printf '%s' "$TOKEN" > "$WORK/token")

XDG_DATA_HOME="$WORK/xdg" HOME="$WORK/home" \
  java -Djawata.data.home="$WORK/xdg/jawata" -jar "$DIST/jawata.jar" -data "$WORK/data" -port "$PORT" -token-file "$WORK/token" > "$WORK/engine.out" 2>&1 &
echo $! > "$PIDFILE"
echo "engine pid $(cat "$PIDFILE")"

ready=""
for _ in $(seq 1 120); do
  if grep -q '^READY ' "$WORK/engine.out" 2>/dev/null; then ready=1; break; fi
  if ! kill -0 "$(cat "$PIDFILE")" 2>/dev/null; then
    echo "engine exited before READY" >&2; tail -5 "$WORK/engine.out" >&2; exit 1
  fi
  sleep 1
done
[ -n "$ready" ] || { echo "no READY line within 120 s" >&2; exit 1; }

STORE="$(grep -o 'Experience store opened (file: [^)]*)' "$WORK/engine.out" | head -1 | sed 's/^Experience store opened (file: //; s/)$//')"
case "$STORE" in
  "$WORK"/*) echo "Experience store opened (file: $STORE) under $WORK" ;;
  *) echo "experience store not under $WORK: '${STORE:-no store line}'" >&2; exit 1 ;;
esac

(umask 077; python3 -I -c 'import json,sys
json.dump({"workspaces":[{"name":"windows-without-java","url":"http://127.0.0.1:%s/mcp" % sys.argv[1],"token":sys.argv[2],"projects":[],"own":True,"windows":sys.argv[3]}]}, open(sys.argv[4],"w"))' "$PORT" "$TOKEN" "$WORK/windows-list" "$WORK/routes.json")

export JAWATA_DOOR_SESSION="principal-$(python3 -I -c 'import uuid;print(uuid.uuid4())')"
export JAWATA_DOOR_HOST=windows-without-java
export JAWATA_DOOR_CHAT_SESSION="$(python3 -I -c 'import uuid;print(uuid.uuid4())')"
export JAWATA_DOOR_WINDOW="$(python3 -I -c 'import uuid;print(uuid.uuid4())')"
export JAWATA_DOOR_CWD="$WORK/cwd"
export JAWATA_DOOR_JAVA_WORKSPACE=
( printf '%s\n' \
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"guard","version":"0"}}}' \
    '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
    '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}'; sleep 15 ) \
  | "$BIN" --routes "$WORK/routes.json" --agent > "$WORK/out.json" 2> "$WORK/err.txt"

python3 -I -c 'import json,sys
names=None
try:
    for line in open(sys.argv[1]):
        line=line.strip()
        if not line: continue
        d=json.loads(line)
        if d.get("id")==2:
            names=[t.get("name") for t in d.get("result",{}).get("tools",[])]
except Exception:
    names=None
if names is None:
    print("NO ANSWER: no tools/list answer; see " + sys.argv[2])
    names=[]
missing=[n for n in ("health_check","files","hire") if n not in names]
for n in missing:
    print("MISSING TOOL: " + n)
if missing:
    sys.exit(1)
print("OK: %d tools, health_check files hire present" % len(names))
' "$WORK/out.json" "$WORK/err.txt"
exit $?
