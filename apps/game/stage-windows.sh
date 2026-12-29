#!/bin/bash
# Stage the Windows game: game.exe (release, x86_64-pc-windows-gnu, stripped), the game's own files (content/game),
# game.cfg, README.txt and licenses.txt (the notices of the libraries built in) into DEST. Nothing from a disc is
# staged: fonts and tile pictures are read from the installs that game.cfg's ovol_root lines name.
#
#   apps/game/stage-windows.sh DEST
#
#   DEST      the folder to fill (created)
#
# content/game is built from the repository's assets/ folder (apps/game/game-files.sh), pictures from assets/images.
# The menu bar's logo is not there: the layout's stand-in is drawn. To try one, run the game with --art DIR, a folder
# holding gt-logo.png.
#
# Build first: CARGO_TARGET_DIR=... cargo build --release --target x86_64-pc-windows-gnu -p game-app
# and cargo build --release -p ovol-tools (both are looked up under $CARGO_TARGET_DIR, default ./target).
set -euo pipefail
[ $# -eq 1 ] || { sed -n '2,15p' "$0"; exit 2; }
dest=$1
here=$(cd "$(dirname "$0")" && pwd)
target=${CARGO_TARGET_DIR:-$here/../../target}
exe=$target/x86_64-pc-windows-gnu/release/game.exe
[ -f "$exe" ] || { echo "no $exe: build it first" >&2; exit 1; }
mkdir -p "$dest"
x86_64-w64-mingw32-strip -o "$dest/game.exe" "$exe"
bash "$here/game-files.sh" "$dest" "$target/release/ovol-tools"
cp "$here/data/game.cfg" "$dest/game.cfg"
cp "$here/data/README.txt" "$dest/README.txt"
python3 -I "$here/../../tools/license-notices.py" "$dest/licenses.txt"
# only Windows' own DLLs may be imported (anything else would have to be staged too)
x86_64-w64-mingw32-objdump -p "$dest/game.exe" | sed -n 's/.*DLL Name: //p' | sort -fu
echo "staged $dest"
