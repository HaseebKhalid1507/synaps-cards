#!/usr/bin/env bash
# Put `synaps-desk` on the user's PATH the one way setup may (docs/control.md, C1b): a two-line
# wrapper at ~/.local/bin/synaps-desk that runs this plugin's binary. Idempotent; never sudo,
# never a shell rc edit, and never over a file it didn't write (a wrapper of its own carries the
# marker line below). Usage: install-cli.sh <absolute path of the built synaps-desk>.
# CARDS_BIN_DIR overrides ~/.local/bin (the tests use it); CARDS_NO_CLI_WRAPPER=1 skips this.
set -euo pipefail
bin="${1:?the built synaps-desk}"
marker="# synaps-desk wrapper, written by the cards plugin's scripts/install-cli.sh"
if [ "${CARDS_NO_CLI_WRAPPER:-}" = 1 ]; then
  echo "cards: CARDS_NO_CLI_WRAPPER=1, so no wrapper; the CLI is $bin"
  exit 0
fi
case "$bin" in /*) ;; *) echo "cards: $bin isn't an absolute path" >&2; exit 1 ;; esac
test -x "$bin" || { echo "cards: $bin isn't built" >&2; exit 1; }
dir="${CARDS_BIN_DIR:-${HOME:?}/.local/bin}"
dest="$dir/synaps-desk"
if [ -L "$dest" ] || { [ -e "$dest" ] && ! grep -qxF "$marker" "$dest" 2>/dev/null; }; then
  echo "cards: $dest is there already and isn't cards' wrapper; left as it is. The CLI is $bin"
  exit 0
fi
mkdir -p "$dir"
tmp="$(mktemp "$dir/.synaps-desk.XXXXXX")"
# The binary's path, quoted for sh: every ' closed, escaped and reopened.
quoted="'$(printf '%s' "$bin" | sed "s/'/'\\\\''/g")'"
printf '#!/bin/sh\n%s\nexec %s "$@"\n' "$marker" "$quoted" >"$tmp"
chmod 755 "$tmp"
mv -f "$tmp" "$dest"
case ":${PATH:-}:" in
  *":$dir:"*) echo "cards: synaps-desk is $dest (runs $bin)" ;;
  *) echo "cards: wrote $dest (runs $bin); $dir isn't on this shell's PATH, so call it by that path or add $dir to PATH yourself" ;;
esac
