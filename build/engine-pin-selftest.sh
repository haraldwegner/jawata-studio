#!/usr/bin/env bash
# Proves the engine pin check can fail. pin_ok passes only when build/engine.pin holds one X.Y.Z version that equals
# engineVersion in the studio's engine-surface.json, and when the release workflow resolves the engine by its pinned tag
# and never by the engine's latest release. A check that has only ever been seen to pass has not been seen to check anything.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PIN="$ROOT/build/engine.pin"
WF="$ROOT/.github/workflows/release.yml"
SURF="$ROOT/src-tauri/engine-surface.json"
W="$(mktemp -d /tmp/jawata-pin-selftest.XXXXXX)"
trap 'rm -rf "$W"' EXIT
fail=0

pin_ok() { # pin_ok <pin-file> <workflow-file> <surface-json>
  local pin="$1" wf="$2" surf="$3" ok=0 nonempty v e
  nonempty=$(grep -c '[^[:space:]]' "$pin" 2>/dev/null || true)
  v=$(grep -m1 '[^[:space:]]' "$pin" 2>/dev/null | tr -d '[:space:]' || true)
  if [ "$nonempty" != "1" ] || ! printf '%s\n' "$v" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
    echo "pin_ok: (i) failed: the pin file must hold exactly one non-empty line X.Y.Z, no leading v ($pin)"; ok=1
  fi
  e=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["engineVersion"])' "$surf" 2>/dev/null || true)
  if [ -z "$e" ] || [ "$v" != "$e" ]; then
    echo "pin_ok: (ii) failed: pin '$v' is not engineVersion '$e' in $surf"; ok=1
  fi
  if grep -q 'jawata-mcp/releases/latest' "$wf" 2>/dev/null; then
    echo "pin_ok: (iii) failed: $wf resolves the engine by jawata-mcp/releases/latest"; ok=1
  fi
  if ! grep -q 'jawata-mcp/releases/tags/v' "$wf" 2>/dev/null; then
    echo "pin_ok: (iv) failed: $wf has no jawata-mcp/releases/tags/v line"; ok=1
  fi
  return $ok
}

expect() { # expect <exit> <label> <command...>
  want="$1"; label="$2"; shift 2
  "$@" > "$W/out.txt" 2>&1; got=$?
  if [ "$got" -ne "$want" ]; then echo "SELFTEST FAIL: $label — expected exit $want, got $got"; cat "$W/out.txt"; fail=1
  else echo "ok   $label (exit $got)"; fi
}

expect 0 "the real pin, workflow and surface pass" pin_ok "$PIN" "$WF" "$SURF"

printf '4.6.37\n' > "$W/pin-b"
expect 1 "a pin naming another version fails" pin_ok "$W/pin-b" "$WF" "$SURF"

printf 'v4.6.38\n' > "$W/pin-c"
expect 1 "a pin with a leading v fails" pin_ok "$W/pin-c" "$WF" "$SURF"

cp "$WF" "$W/wf-d.yml"
echo '          curl -s https://api.github.com/repos/haraldwegner/jawata-mcp/releases/latest' >> "$W/wf-d.yml"
expect 1 "a workflow that resolves the latest engine fails" pin_ok "$PIN" "$W/wf-d.yml" "$SURF"

grep -v 'releases/tags/v' "$WF" > "$W/wf-e.yml" || true
expect 1 "a workflow with no pinned-tag line fails" pin_ok "$PIN" "$W/wf-e.yml" "$SURF"

sed 's/"engineVersion": "[^"]*"/"engineVersion": "9.9.9"/' "$SURF" > "$W/surf-f.json"
expect 1 "a surface engineVersion that differs from the pin fails" pin_ok "$PIN" "$WF" "$W/surf-f.json"

[ "$fail" -eq 0 ] && echo "engine-pin selftest: every case behaved as promised." || exit 1
