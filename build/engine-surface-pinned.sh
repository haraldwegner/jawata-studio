#!/usr/bin/env bash
# engine-surface-pinned.sh: the local twin of the release job's engine comparison (28i R1.1 D5).
# The release job compares src-tauri/engine-surface.json with the jar of the tag named in build/engine.pin;
# this script does the same here, before any tag. It downloads that engine once into
# <download-base>/jawata-engine-pin-<pin> (reused after), then runs build/engine-surface.sh check against it.
# Exit 0 = the committed surface equals the pinned engine's, 1 = it differs, 2 = could not run (never a pass).
#
#   build/engine-surface-pinned.sh [pin-file] [download-base]
#     pin-file        default: build/engine.pin
#     download-base   default: /tmp
#   environment: ENGINE_SURFACE_CHECK, the comparison script (default build/engine-surface.sh)
set -uo pipefail

REPO="$(cd "$(dirname "$0")/.." && pwd)"
PIN_FILE="${1:-$REPO/build/engine.pin}"
BASE="${2:-/tmp}"
ENGINE_SURFACE_CHECK="${ENGINE_SURFACE_CHECK:-$REPO/build/engine-surface.sh}"
PART=""

cannot() { # cannot <step>: the one failure line; a half download is removed first
    [ -n "$PART" ] && rm -rf "$PART"
    echo "engine-surface-pinned: cannot download the pinned engine v${PIN:-?}: $1"
    exit 2
}

NONEMPTY="$(grep -c '[^[:space:]]' "$PIN_FILE" 2>/dev/null || true)"
PIN="$(grep -m1 '[^[:space:]]' "$PIN_FILE" 2>/dev/null | tr -d '[:space:]' || true)"
if [ "$NONEMPTY" != "1" ] || ! printf '%s\n' "$PIN" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
    echo "engine-surface-pinned: $PIN_FILE must hold one line X.Y.Z (the engine version, no leading v); it holds '$PIN'"
    exit 2
fi

ENGINE="$BASE/jawata-engine-pin-$PIN"
if [ -f "$ENGINE/jawata.jar" ] && [ -f "$ENGINE/published-tool-names.txt" ]; then
    echo "engine-surface-pinned: reusing the downloaded engine v$PIN in $ENGINE"
else
    PART="$(mktemp -d "$BASE/jawata-engine-pin-$PIN.part.XXXXXX" 2>/dev/null)" || cannot "no new folder could be made under $BASE"
    URL="$(curl -s "https://api.github.com/repos/haraldwegner/jawata-mcp/releases/tags/v$PIN" \
        | grep -o 'https://[^"]*linux-x64\.tar\.gz' | head -1)"
    [ -n "$URL" ] || cannot "the release v$PIN names no linux-x64 asset, or the release cannot be read"
    ARCHIVE="$PART/engine.tar.gz"
    curl -sL -o "$ARCHIVE" "$URL" || cannot "the asset could not be downloaded"
    tar -xzf "$ARCHIVE" -C "$PART" 2>/dev/null || cannot "the asset did not extract"
    DIR="$(find "$PART" -mindepth 1 -maxdepth 1 -type d -name 'jawata-v*' | head -1)"
    [ -n "$DIR" ] && [ -f "$DIR/jawata.jar" ] || cannot "the asset holds no jawata-v*/jawata.jar"
    curl -sfL -o "$DIR/published-tool-names.txt" \
        "https://raw.githubusercontent.com/haraldwegner/jawata-mcp/v$PIN/build/published-tool-names.txt" \
        || cannot "the published tool-name record of v$PIN could not be fetched"
    [ ! -e "$ENGINE" ] || cannot "$ENGINE already exists without the engine files"
    mv "$DIR" "$ENGINE" || cannot "the engine folder could not be moved into place"
    rm -rf "$PART"
    echo "engine-surface-pinned: downloaded the engine v$PIN into $ENGINE"
fi

echo "engine-surface-pinned: comparing src-tauri/engine-surface.json with the engine v$PIN"
"$ENGINE_SURFACE_CHECK" check "$ENGINE/jawata.jar" "$ENGINE/published-tool-names.txt"
exit $?
