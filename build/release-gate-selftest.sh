#!/usr/bin/env bash
# Proves the release-gate wrapper (build/release-gate.sh) passes the local release check's exit code through unchanged, both ways,
# and that the local gates (build/run-gates.sh) call this selftest. The engine's publish tool starts build/release-gate.sh as the
# release gate of this repository; a wrapper that maps or swallows a code would turn a red release check green there.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
W="$(mktemp -d /tmp/jawata-release-gate-selftest.XXXXXX)"
trap 'rm -rf "$W"' EXIT
ok=0; bad=0; n=0; RC=0; OUT=""; ARGS_D=""

# stand_in <folder> <exit code>: a folder with the wrapper and a stand-in release check that records its arguments,
# prints a line of its own and exits with the code given.
stand_in() {
  mkdir -p "$1/build"
  cp "$ROOT/build/release-gate.sh" "$1/build/release-gate.sh" 2>/dev/null || true
  cat > "$1/build/run-gates.sh" <<'SH'
#!/usr/bin/env bash
D="$(cd "$(dirname "$0")/.." && pwd)"
{ echo "$#"; printf '%s\n' "$@"; } > "$D/args.txt"
echo "stand-in gate output: the gate's own words"
exit "$(cat "$D/exit.code")"
SH
  chmod +x "$1/build/run-gates.sh"
  printf '%s\n' "$2" > "$1/exit.code"
}

# run_wrapper <exit code>: runs `bash build/release-gate.sh` in a fresh scratch folder whose stand-in exits with that code.
run_wrapper() {
  n=$((n+1)); ARGS_D="$W/case$n"
  stand_in "$ARGS_D" "$1"
  OUT="$W/out$n.txt"
  (cd "$ARGS_D" && bash build/release-gate.sh) > "$OUT" 2>&1; RC=$?
}

# check <expected exit> <label> <got exit>
check() {
  if [ "$3" -eq "$1" ]; then ok=$((ok+1)); echo "ok   $2 (exit $3)"
  else bad=$((bad+1)); echo "SELFTEST FAIL: $2 — expected exit $1, got $3"; fi
}

# wired_in <file>: exit 0 when a non-comment line of the file calls this selftest
wired_in() { grep -v '^[[:space:]]*#' "$1" | grep -q 'release-gate-selftest.sh'; }

run_wrapper 0; check 0 "the wrapper with a stand-in that exits 0 exits 0" "$RC"
run_wrapper 1; check 1 "the wrapper with a stand-in that exits 1 exits 1" "$RC"
run_wrapper 2; check 2 "the wrapper with a stand-in that exits 2 exits 2" "$RC"

run_wrapper 0
[ "$(cat "$ARGS_D/args.txt")" = "$(printf '1\n--release')" ]; check 0 "the stand-in is called with exactly the one argument --release" "$?"
grep -q 'stand-in gate output' "$OUT"; check 0 "the wrapper's output holds the stand-in's own output" "$?"

wired_in "$ROOT/build/run-gates.sh"; check 0 "the local gates call this selftest" "$?"
grep -v 'release-gate-selftest.sh' "$ROOT/build/run-gates.sh" > "$W/run-gates-without-the-call.sh"
wired_in "$W/run-gates-without-the-call.sh"; check 1 "a copy of the local gates without the call is seen as unwired" "$?"

echo "release-gate selftest: $ok ok, $bad failing"
[ "$bad" -eq 0 ] && echo "release-gate selftest: every case behaved as promised." || exit 1
