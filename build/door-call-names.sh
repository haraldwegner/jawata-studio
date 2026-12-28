#!/usr/bin/env bash
# Prints the port name (the first string) of every entry of DOOR_CALL_NAMES in the studio door's call table, one per line,
# in the table's order, and nothing else on stdout. The live comparison (build/live-screens-compare.sh) takes its manager
# calls from this list, so the list is held once, in the table.
#
# Usage:  bash build/door-call-names.sh [call_table.rs]
#         with no argument it reads src-tauri/src/manager_service/call_table.rs of this repository; with one, that file.
# Exit:   0 the names printed; 1 the constant is not found, its declared N is not given, or the entries read are not N
#         (one message on stderr, nothing on stdout).
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FILE="${1:-$ROOT/src-tauri/src/manager_service/call_table.rs}"

[ -f "$FILE" ] || { echo "door-call-names: no such file: $FILE" >&2; exit 1; }

decl_line="$(grep -m1 'DOOR_CALL_NAMES' "$FILE" || true)"
[ -n "$decl_line" ] || { echo "door-call-names: no DOOR_CALL_NAMES in $FILE" >&2; exit 1; }

declared="$(printf '%s\n' "$decl_line" | sed -n 's/.*\[(&str, *&str); *\([0-9][0-9]*\)\].*/\1/p')"
[ -n "$declared" ] || { echo "door-call-names: DOOR_CALL_NAMES in $FILE declares no N in [(&str, &str); N]" >&2; exit 1; }

# The port names: the first string of each pair between the constant's line and its closing "];".
names="$(awk '
    /DOOR_CALL_NAMES/ && !started { started = 1; inside = 1; next }
    inside && /^[ \t]*\];/ { inside = 0 }
    inside && match($0, /^[ \t]*\([ \t]*"[^"]+"/) {
        s = substr($0, RSTART, RLENGTH)
        sub(/^[ \t]*\([ \t]*"/, "", s)
        sub(/"$/, "", s)
        print s
    }
' "$FILE")"

count="$(printf '%s\n' "$names" | grep -c '[^[:space:]]' || true)"

if [ "$count" != "$declared" ]; then
    echo "door-call-names: DOOR_CALL_NAMES in $FILE declares N = $declared but holds $count entries" >&2
    exit 1
fi

printf '%s\n' "$names" | grep '[^[:space:]]'
