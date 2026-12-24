#!/usr/bin/env bash
# Vendors @jawata/screens-port from a jawata-chat checkout into vendor/jawata-screens-port,
# at the commit that chat.ref names. Usage: bash scripts/pin-screens-port.sh <chat checkout>
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
chat="${1:-}"

die() { echo "pin-screens-port: $*" >&2; exit 1; }

[ -n "$chat" ] || die "usage: bash scripts/pin-screens-port.sh <jawata-chat checkout>"
[ -f "$here/chat.ref" ] || die "chat.ref is missing: it names the jawata-chat commit this page is built against"
ref="$(tr -d '[:space:]' < "$here/chat.ref")"
[ -d "$chat" ] || die "no folder at $chat"
head="$(git -C "$chat" rev-parse HEAD)" || die "$chat is not a git checkout"

if [ "$head" != "$ref" ]; then
    if [ "${JAWATA_CHAT_ALLOW_DRIFT:-}" = 1 ]; then
        echo "pin-screens-port: WARNING: $chat is at $head, chat.ref names $ref (JAWATA_CHAT_ALLOW_DRIFT=1)" >&2
    else
        die "$chat is at commit $head but chat.ref names $ref. Check out $ref there, or change chat.ref to the commit you mean, or set JAWATA_CHAT_ALLOW_DRIFT=1 to build anyway."
    fi
fi

src="$chat/packages/screens-port"
[ -f "$src/dist/index.js" ] || die "no $src/dist/index.js: build the package in the checkout first"

dest="$here/vendor/jawata-screens-port"
rm -rf "$dest"
mkdir -p "$dest"
cp "$src/LICENSE" "$dest/"
node -e 'const fs = require("fs"); const p = JSON.parse(fs.readFileSync(process.argv[1], "utf8")); delete p.devDependencies; delete p.scripts; fs.writeFileSync(process.argv[2], JSON.stringify(p, null, 2) + "\n");' "$src/package.json" "$dest/package.json"
cp -r "$src/dist" "$dest/dist"
printf '%s\n' "$head" > "$dest/PINNED_COMMIT"

echo "pin-screens-port: vendored $src at $head into vendor/jawata-screens-port"
