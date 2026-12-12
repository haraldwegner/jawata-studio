#!/usr/bin/env bash
# Proves build/engine-surface.py can fail: it passes on a faithful copy and fails, with the exit code it
# promises, on each way the studio's copy of the engine's tool surface can be wrong. A check that has only
# ever been seen to pass has not been seen to check anything.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PY="$ROOT/build/engine-surface.py"
W="$(mktemp -d /tmp/jawata-surface-selftest.XXXXXX)"
trap 'rm -rf "$W"' EXIT
fail=0

cat > "$W/wire.json" <<'JSON'
{"jsonrpc":"2.0","id":1,"result":{"tools":[
 {"name":"rename_symbol","_meta":{"jawata/changesCode":true}},
 {"name":"compile_workspace","_meta":{"jawata/changesCode":false}},
 {"name":"hierarchy","_meta":{"jawata/changesCode":true}}]}}
JSON
printf '# record\nrename_symbol\tlive\tv1\tv2\ncompile_workspace\tlive\tv1\tv2\nhierarchy\tlive\tv3\tv3\nmove_method\tretired\tv1\tv2\nundo_refactoring\tretired\tv1\tv2\n' > "$W/record.txt"

python3 -I "$PY" generate --tools-list "$W/wire.json" --record "$W/record.txt" --version 9.9.9 > "$W/vendored.json" \
  || { echo "SELFTEST FAIL: generate did not run"; exit 2; }

expect() { # expect <exit> <label> <command...>
  want="$1"; label="$2"; shift 2
  "$@" > "$W/out.txt" 2>&1; got=$?
  if [ "$got" -ne "$want" ]; then echo "SELFTEST FAIL: $label — expected exit $want, got $got"; cat "$W/out.txt"; fail=1
  else echo "ok   $label (exit $got)"; fi
}

expect 0 "a faithful copy passes" python3 -I "$PY" check --tools-list "$W/wire.json" --record "$W/record.txt" --vendored "$W/vendored.json"

sed 's/"hierarchy", "changesCode": true/"hierarchy", "changesCode": false/' "$W/vendored.json" > "$W/t1.json"
expect 1 "a flipped changesCode flag fails" python3 -I "$PY" check --tools-list "$W/wire.json" --record "$W/record.txt" --vendored "$W/t1.json"

grep -v '"move_method"' "$W/vendored.json" | sed 's/"undo_refactoring",/"undo_refactoring"/' > "$W/t2.json"
expect 1 "a dropped retired name fails" python3 -I "$PY" check --tools-list "$W/wire.json" --record "$W/record.txt" --vendored "$W/t2.json"

grep -v '"compile_workspace"' "$W/vendored.json" > "$W/t3.json"
expect 1 "a dropped live tool fails" python3 -I "$PY" check --tools-list "$W/wire.json" --record "$W/record.txt" --vendored "$W/t3.json"

sed 's/9\.9\.9/1.0.0/' "$W/vendored.json" > "$W/t4.json"
expect 0 "a different engineVersion alone does not fail" python3 -I "$PY" check --tools-list "$W/wire.json" --record "$W/record.txt" --vendored "$W/t4.json"

sed 's/,"_meta":{"jawata\/changesCode":true}//' "$W/wire.json" > "$W/wire-old.json"
expect 2 "an engine that does not publish the flag is refused, not guessed at" python3 -I "$PY" check --tools-list "$W/wire-old.json" --record "$W/record.txt" --vendored "$W/vendored.json"

printf 'rename_symbol\tlive\tv1\tv2\nmove_method\tretired\tv1\tv2\n' > "$W/record-short.txt"
expect 1 "an engine that disagrees with its own record fails" python3 -I "$PY" check --tools-list "$W/wire.json" --record "$W/record-short.txt" --vendored "$W/vendored.json"

expect 2 "a missing vendored file is not a pass" python3 -I "$PY" check --tools-list "$W/wire.json" --record "$W/record.txt" --vendored "$W/absent.json"

# 28i R1.1 D5 (step 1.5): the pinned twin of the engine comparison, build/engine-surface-pinned.sh. Stand-ins only: a curl
# that refuses every call, and a comparison script that records its arguments. The real engine is never downloaded here.
PINNED="$ROOT/build/engine-surface-pinned.sh"
mkdir -p "$W/bin" "$W/base/jawata-engine-pin-9.9.9" "$W/empty-base"
cat > "$W/bin/curl" <<CURL
#!/usr/bin/env bash
echo "\$*" >> "$W/curl.log"
exit 22
CURL
cat > "$W/stub-check.sh" <<STUB
#!/usr/bin/env bash
echo "\$*" > "$W/stub.args"
exit \$(cat "$W/stub.exit" 2>/dev/null || echo 0)
STUB
chmod +x "$W/bin/curl" "$W/stub-check.sh"
: > "$W/base/jawata-engine-pin-9.9.9/jawata.jar"
: > "$W/base/jawata-engine-pin-9.9.9/published-tool-names.txt"
printf '9.9.9\n' > "$W/pin-9"
printf 'v4.6.38\n' > "$W/pin-v"

runpin() { env ENGINE_SURFACE_CHECK="$W/stub-check.sh" PATH="$W/bin:$PATH" "$PINNED" "$@"; }

reuse_ok() { # reuse_ok <pinned script>: the reuse case's assertions, run against the given script
  rm -f "$W/stub.args" "$W/curl.log" "$W/stub.exit"
  env ENGINE_SURFACE_CHECK="$W/stub-check.sh" PATH="$W/bin:$PATH" "$1" "$W/pin-9" "$W/base" > "$W/reuse.out" 2>&1 || return 1
  [ "$(cat "$W/stub.args" 2>/dev/null)" = "check $W/base/jawata-engine-pin-9.9.9/jawata.jar $W/base/jawata-engine-pin-9.9.9/published-tool-names.txt" ] || return 1
  [ ! -s "$W/curl.log" ]
}

fail_c() { # the pin is 9.9.9, the base is empty and the curl stand-in refuses: exit 2, the words, no stub call, no half download
  rm -f "$W/stub.args" "$W/curl.log" "$W/c.out"
  runpin "$W/pin-9" "$W/empty-base" > "$W/c.out" 2>&1
  [ $? -eq 2 ] || return 1
  grep -q 'cannot download' "$W/c.out" && grep -q '9.9.9' "$W/c.out" || return 1
  [ ! -e "$W/stub.args" ] || return 1
  ! ls -A "$W/empty-base" | grep -q '^jawata-engine-pin-'
}

fail_d() { # a pin with a leading v: exit 2, the output names the pin file, no download
  rm -f "$W/curl.log" "$W/d.out"
  runpin "$W/pin-v" "$W/empty-base" > "$W/d.out" 2>&1
  [ $? -eq 2 ] || return 1
  grep -qF "$W/pin-v" "$W/d.out" || return 1
  [ ! -s "$W/curl.log" ]
}

expect 0 "the pinned check reuses a downloaded engine and compares it" reuse_ok "$PINNED"

printf '1\n' > "$W/stub.exit"
expect 1 "a difference found by the comparison turns the pinned check red" runpin "$W/pin-9" "$W/base"
rm -f "$W/stub.exit"

expect 0 "an engine that cannot be downloaded fails, never passes" fail_c
expect 0 "a pin that is not a version fails before any download" fail_d

mkdir -p "$W/copy/build"
grep -vF '"$ENGINE_SURFACE_CHECK" check' "$PINNED" > "$W/copy/build/engine-surface-pinned.sh" 2>/dev/null
chmod +x "$W/copy/build/engine-surface-pinned.sh"
expect 1 "the pinned check without its comparison call is red" reuse_ok "$W/copy/build/engine-surface-pinned.sh"

wired_in() { # wired_in <file>: 0 when a non-comment line names the pinned check
  grep -v '^[[:space:]]*#' "$1" | grep -qF 'engine-surface-pinned.sh'
}
expect 0 "the local release check calls the pinned comparison" wired_in "$ROOT/build/run-gates.sh"
grep -vF 'engine-surface-pinned.sh' "$ROOT/build/run-gates.sh" > "$W/gates-copy.sh"
expect 1 "the local release check without that call is red" wired_in "$W/gates-copy.sh"

# 28i R1.1 Stage 2 T2: the check proves the studio's plans-folder key is the engine's key. A stand-in java, first on PATH,
# starts a stand-in HTTP engine that answers tools/list and the project status call; a copy of the script tree is checked against it.
STAND="$W/standin"
mkdir -p "$W/javabin" "$STAND"
export STAND_IN_DIR="$STAND"
cp "$W/wire.json" "$STAND/wire.json"
cat > "$W/javabin/java" <<'JAVA'
#!/usr/bin/env bash
exec python3 -I "$STAND_IN_DIR/engine.py" "$@"
JAVA
chmod +x "$W/javabin/java"
cat > "$STAND/engine.py" <<'PY'
import http.server, json, os, sys
d = os.environ["STAND_IN_DIR"]
args = sys.argv[1:]
def opt(name):
    return args[args.index(name) + 1]
port = int(opt("-port")); token = opt("-token")
props = [a for a in args if a.startswith("-D")]
with open(os.path.join(d, "props.txt"), "w") as fh:
    fh.write("\n".join(props) + "\n")
wire = open(os.path.join(d, "wire.json"), "rb").read()
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass
    def reply(self, code, body):
        data = body if isinstance(body, bytes) else body.encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
    def do_POST(self):
        if self.headers.get("Authorization") != "Bearer " + token:
            return self.reply(401, "{}")
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if body.get("method") == "tools/list":
            return self.reply(200, wire)
        if body.get("method") == "tools/call" and body["params"]["name"] == "project":
            mode = "answer"
            if os.path.exists(os.path.join(d, "mode")):
                mode = open(os.path.join(d, "mode")).read().strip()
            if mode == "silent":
                return self.reply(500, "{}")
            if mode == "garbage":
                return self.reply(200, json.dumps({"jsonrpc": "2.0", "id": 2, "result": {"content": [{"type": "text", "text": "not json"}]}}))
            state = "plans folder" if any(p.startswith("-Djawata.plans.folder=") for p in props) else "in memory: no file"
            inner = json.dumps({"success": True, "data": {"fileState": state}})
            return self.reply(200, json.dumps({"jsonrpc": "2.0", "id": 2, "result": {"content": [{"type": "text", "text": inner}]}}))
        return self.reply(404, "{}")
srv = http.server.HTTPServer(("127.0.0.1", port), H)
print("READY", flush=True)
srv.serve_forever()
PY

PORTN=0
mkcopy() { # mkcopy <dir> <key line, or - for no key file>: the script tree the check runs from
  rm -rf "$1"; mkdir -p "$1/build" "$1/src-tauri"
  cp "$ROOT/build/engine-surface.sh" "$ROOT/build/engine-surface.py" "$1/build/"
  cp "$W/vendored.json" "$1/src-tauri/engine-surface.json"
  if [ "$2" != "-" ]; then printf '%s\n' "$2" > "$1/src-tauri/plans-folder-key.txt"; fi
}
engine_check() { # engine_check <copy root> <output file>: the copy's check, against the stand-in engine on its own port
  PORTN=$((PORTN+1)); rm -f "$STAND/props.txt"
  SURFACE_PORT=$((9100+PORTN)) PATH="$W/javabin:$PATH" bash "$1/build/engine-surface.sh" check "$W/jar.jar" "$W/record.txt" > "$2" 2>&1
}
: > "$W/jar.jar"
T2C="$W/t2copy"

mkcopy "$T2C" "jawata.plans.folder"
engine_check "$T2C" "$W/t2a.out"; rc=$?
if [ "$rc" -eq 0 ] && grep -q '^-Djawata.plans.folder=/' "$STAND/props.txt" 2>/dev/null; then
  echo "ok   the real key passes and the engine was started with the key (exit $rc)"
else
  echo "SELFTEST FAIL: the real key — expected exit 0 with -Djawata.plans.folder=<folder>, got exit $rc"; cat "$W/t2a.out"; fail=1
fi

mkcopy "$T2C" "jawata.plans.dir"
engine_check "$T2C" "$W/t2b.out"; rc=$?
if [ "$rc" -eq 1 ] && grep -q 'jawata.plans.dir' "$W/t2b.out" && grep -q 'in memory: no file' "$W/t2b.out"; then
  echo "ok   a wrong key fails, the line names the key and the state read (exit $rc)"
else
  echo "SELFTEST FAIL: the wrong key — expected exit 1 naming jawata.plans.dir and the state, got exit $rc"; cat "$W/t2b.out"; fail=1
fi

mkcopy "$T2C" "-"
engine_check "$T2C" "$W/t2c.out"; rc=$?
if [ "$rc" -eq 2 ]; then echo "ok   a missing key file is exit 2 (exit $rc)"
else echo "SELFTEST FAIL: the absent key file — expected exit 2, got exit $rc"; cat "$W/t2c.out"; fail=1; fi

mkcopy "$T2C" "jawata.plans.folder"
printf 'silent' > "$STAND/mode"
engine_check "$T2C" "$W/t2d.out"; rc=$?
rm -f "$STAND/mode"
if [ "$rc" -eq 2 ]; then echo "ok   an engine that does not answer the status call is exit 2 (exit $rc)"
else echo "SELFTEST FAIL: no status answer — expected exit 2, got exit $rc"; cat "$W/t2d.out"; fail=1; fi

printf 'garbage' > "$STAND/mode"
engine_check "$T2C" "$W/t2e.out"; rc=$?
rm -f "$STAND/mode"
if [ "$rc" -eq 2 ]; then echo "ok   a status answer that cannot be read is exit 2 (exit $rc)"
else echo "SELFTEST FAIL: unreadable status answer — expected exit 2, got exit $rc"; cat "$W/t2e.out"; fail=1; fi

[ "$fail" -eq 0 ] && echo "engine-surface selftest: every case behaved as promised." || exit 1
