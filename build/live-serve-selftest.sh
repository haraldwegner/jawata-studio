#!/usr/bin/env bash
# Proves the engine's start line in build/live-serve.sh carries MAVEN_OPTS with the scratch home, so the mvn the engine
# starts takes that home and not /root; the studio start does not carry it; and the check itself can fail (a copy with
# MAVEN_OPTS removed is refused). Reads the script as text and starts nothing.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SCRIPT="$ROOT/build/live-serve.sh"
W="$(mktemp -d /tmp/jawata-live-serve-selftest.XXXXXX)"
trap 'rm -rf "$W"' EXIT
fail=0

# check_engine_start <script>: exit 0 when the line holding the engine's -jar starts with the MAVEN_OPTS text.
check_engine_start() {
  line="$(grep -F -- '-jar "$DIST/jawata.jar"' "$1" | head -n 1)"
  case "$line" in
    'MAVEN_OPTS="-Duser.home=$HOME_DIR" java '*) return 0 ;;
    *) return 1 ;;
  esac
}

# check_studio_clean <script>: exit 0 when the studio start line and the line after it carry no MAVEN_OPTS.
check_studio_clean() {
  n="$(grep -n -F -- '"$STUDIO" --background' "$1" | head -n 1 | cut -d: -f1)"
  [ -n "$n" ] || return 1
  if sed -n "${n},$((n + 1))p" "$1" | grep -q 'MAVEN_OPTS'; then return 1; fi
  return 0
}

if check_engine_start "$SCRIPT"; then
  echo "ok   the engine start line begins with MAVEN_OPTS set to the scratch home"
else
  echo "SELFTEST FAIL: the engine start line does not begin with MAVEN_OPTS=\"-Duser.home=\$HOME_DIR\" java"
  fail=1
fi

if check_studio_clean "$SCRIPT"; then
  echo "ok   the studio start line and its continuation carry no MAVEN_OPTS"
else
  echo "SELFTEST FAIL: the studio start line or its continuation carries MAVEN_OPTS, or the studio start line is missing"
  fail=1
fi

sed 's/MAVEN_OPTS="-Duser.home=$HOME_DIR" //' "$SCRIPT" > "$W/no-maven-opts.sh"
if check_engine_start "$W/no-maven-opts.sh"; then
  echo "SELFTEST FAIL: the engine check passed a copy with MAVEN_OPTS removed, so it cannot fail"
  fail=1
else
  echo "ok   the engine check refuses a copy with MAVEN_OPTS removed"
fi

exit "$fail"
