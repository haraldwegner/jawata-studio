#!/usr/bin/env bash
# Sprint 28l S7r step 6: builds the studio's page of its 16 screens for a webview host and writes it into a folder:
# screens-page.js, screens-page.css, screens-page.html (a bare page for a look outside any host), LICENSE,
# THIRD-PARTY-LICENSES.txt, MODULES.txt and STUDIO_COMMIT. No Svelte source is written.
# Usage: bash scripts/build-webview-page.sh <folder>
# jawata-chat's packaging runs it inside a studio checkout at the commit its studio.ref names.
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:-}"
die() { echo "build-webview-page: $*" >&2; exit 1; }

[ -n "$out" ] || die "usage: bash scripts/build-webview-page.sh <folder>"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
case "$out/" in "$here/src/"*|"$here/") die "the folder $out is inside the studio's sources" ;; esac
[ -d "$here/node_modules" ] || die "no node_modules in $here: run npm ci there first"

cd "$here"
JAWATA_PAGE_OUT="$out" npx vite build --config vite.webview.config.ts --logLevel warn
[ -f "$out/screens-page.js" ] || die "the build wrote no screens-page.js"
[ -f "$out/screens-page.css" ] || die "the build wrote no screens-page.css"
cp "$here/LICENSE" "$out/LICENSE"
git -C "$here" rev-parse HEAD > "$out/STUDIO_COMMIT"
cat > "$out/screens-page.html" <<'HTML'
<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><link rel="stylesheet" href="screens-page.css"><title>jawata screens</title></head>
<body><div id="root"></div><script src="screens-page.js"></script></body>
</html>
HTML
if find "$out" -name '*.svelte' | grep -q .; then die "a .svelte file reached $out"; fi
echo "build-webview-page: wrote the page of $(git -C "$here" rev-parse --short HEAD) into $out"
