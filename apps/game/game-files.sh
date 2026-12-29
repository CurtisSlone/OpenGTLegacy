#!/bin/bash
# The game's own files as one OVol volume, DEST/content/game: the repository's assets/ folder (assets/README.md: the
# menu layout and the game's pictures in assets/images), built by `ovol-tools assets` in a new folder (the same input
# gives the same bytes), then put in the old one's place. Used by the two stage scripts.
#
#   apps/game/game-files.sh DEST OVOL_TOOLS
set -euo pipefail
[ $# -eq 2 ] || { sed -n '2,6p' "$0"; exit 2; }
dest=$1 tool=$2
here=$(cd "$(dirname "$0")" && pwd)
[ -x "$tool" ] || { echo "no $tool: build ovol-tools first" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$tool" assets "$tmp/content" "$here/../../assets"
mkdir -p "$dest/content"
rm -rf "$dest/content/game.new"
cp -r "$tmp/content/game" "$dest/content/game.new"
rm -rf "$dest/content/game"
mv "$dest/content/game.new" "$dest/content/game"
