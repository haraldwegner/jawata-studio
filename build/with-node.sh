#!/usr/bin/env bash
# Runs a command with the Node this repository is built with first on the PATH.
#
# WHY IT EXISTS (28h-bugfixes 2e W13). The shell a hired agent is given can find another Node first. Met on 2026-12-14: the
# system's /usr/bin/node v12 stood ahead of nvm's v22 on the PATH, and every npm command of this repository failed on its
# first option ("node: bad option: --test"). This looks the wanted version up once, puts it first, and says plainly when
# it is not on the machine, so a command does not fail for the wrong Node without saying so.
#
# Usage:  build/with-node.sh <command> [arguments...]      e.g.  build/with-node.sh npm test
# The wanted major version is the number in .nvmrc at the repository's root. It is looked for on the PATH first, then
# among nvm's versions ($NVM_DIR, else ~/.nvm).
# Exit:   the command's own; 2 when no Node of the wanted version is found.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WANT="$(tr -dc '0-9.' < "$ROOT/.nvmrc" 2>/dev/null | cut -d. -f1)"
[ -n "$WANT" ] || { echo "with-node: $ROOT/.nvmrc names no Node version"; exit 2; }
[ "$#" -gt 0 ] || { echo "usage: build/with-node.sh <command> [arguments...]"; exit 2; }
have() { command -v node >/dev/null 2>&1 && [ "$(node --version 2>/dev/null | sed 's/^v//' | cut -d. -f1)" = "$WANT" ]; }
if ! have; then
    for dir in "${NVM_DIR:-$HOME/.nvm}"/versions/node/v"$WANT".*/bin; do
        [ -x "$dir/node" ] && PATH="$dir:$PATH"
    done
    export PATH
fi
have || { echo "with-node: Node $WANT is wanted (.nvmrc) and was not found; the PATH's node is $(node --version 2>/dev/null || echo none)"; exit 2; }
exec "$@"
