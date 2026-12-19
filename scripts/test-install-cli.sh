#!/usr/bin/env bash
# scripts/install-cli.sh's cases, in a scratch dir: it writes its wrapper, rewrites its own,
# leaves anything else (a file, a symlink) as it is, and its wrapper runs the binary with the
# args as given. Usage: test-install-cli.sh <the built synaps-desk>. CI runs it after setup.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
bin="${1:?the built synaps-desk}"
t="$(mktemp -d)"
trap 'rm -rf "$t"' EXIT
fail() { echo "test-install-cli: $*" >&2; exit 1; }
CARDS_BIN_DIR="$t/a" bash "$here/install-cli.sh" "$bin" >/dev/null
id="$("$t/a/synaps-desk" request-id)"
case "$id" in r1-*) ;; *) fail "the wrapper's request-id printed $id" ;; esac
# Its own wrapper is rewritten, for a binary moved to a path with a quote and a space in it.
mkdir -p "$t/it's here"
cp "$bin" "$t/it's here/synaps-desk"
CARDS_BIN_DIR="$t/a" bash "$here/install-cli.sh" "$t/it's here/synaps-desk" >/dev/null
grep -qF "it'\\''s here" "$t/a/synaps-desk" || fail "not rewritten: $(cat "$t/a/synaps-desk")"
"$t/a/synaps-desk" request-id >/dev/null || fail "the rewritten wrapper doesn't run"
# Someone else's file, and a symlink: left alone.
mkdir -p "$t/b" "$t/c"
printf '#!/bin/sh\necho theirs\n' >"$t/b/synaps-desk"
ln -s /bin/true "$t/c/synaps-desk"
CARDS_BIN_DIR="$t/b" bash "$here/install-cli.sh" "$bin" | grep -q "left as it is" || fail "overwrote a file"
CARDS_BIN_DIR="$t/c" bash "$here/install-cli.sh" "$bin" | grep -q "left as it is" || fail "overwrote a symlink"
grep -qx 'echo theirs' "$t/b/synaps-desk" || fail "their file changed"
test "$(readlink "$t/c/synaps-desk")" = /bin/true || fail "their symlink changed"
# Opted out.
CARDS_NO_CLI_WRAPPER=1 CARDS_BIN_DIR="$t/d" bash "$here/install-cli.sh" "$bin" >/dev/null
test ! -e "$t/d/synaps-desk" || fail "wrote though opted out"
echo "test-install-cli: ok"
