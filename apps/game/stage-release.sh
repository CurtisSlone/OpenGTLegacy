#!/bin/bash
# Fill a release folder: both builds of the game (the only programs in it: the installer is inside them), the player
# files and the folders a player uses (ROMS, content, saves). Files of the game's own are written over; what a player
# put into
# ROMS, content and saves is never touched. No game.cfg is shipped: the game makes one at the first change in Options.
#
#   apps/game/stage-release.sh DEST WINDOWS_DIR LINUX_DIR
#
#   DEST         the folder to fill (created)
#   WINDOWS_DIR  holds game.exe, LINUX_DIR game and ovol-tools (release builds; the game is stripped here, ovol-tools
#                only run: it makes content/game from the repository's assets/ folder, pictures from assets/images)
#
# An earlier release had installer/ovol-install(.exe) and install-discs.bat/.sh: they are removed by name. It also had
# gt-menu-v2.json, gt2-arcade.json, gt-menu-bg.png and title-logo.png beside the game: each is removed from DEST when it is
# byte for byte a shipped one (the file in assets/, or any version in git when there is a git history). A game.cfg
# that is there stays.
set -euo pipefail
[ $# -eq 3 ] || { sed -n '2,15p' "$0"; exit 2; }
dest=$1 win=$2 linux=$3
here=$(cd "$(dirname "$0")" && pwd)
data=$here/data/release
for f in "$win/game.exe" "$linux/game" "$linux/ovol-tools"; do
    [ -f "$f" ] || { echo "no $f" >&2; exit 1; }
done
mkdir -p "$dest"/{ROMS,content,saves}
x86_64-w64-mingw32-strip -o "$dest/game.exe" "$win/game.exe"
strip -o "$dest/game" "$linux/game"
bash "$here/game-files.sh" "$dest" "$linux/ovol-tools"
# the old loose files: only the game's own go
ours() { # FILE PATH: FILE is the repository's PATH, or one of its versions in git (no git history: the file only)
    local b
    cmp -s "$1" "$here/../../$2" && return 0
    b=$(git -C "$here" hash-object --no-filters "$1" 2>/dev/null) || return 1
    git -C "$here" log --format=%H --all -- ":/$2" 2>/dev/null | while read -r c; do
        git -C "$here" rev-parse -q --verify "$c:$2" 2>/dev/null || true
    done | grep -qx "$b"
}
gone() { rm "$1"; echo "removed $1 (in content/game now, or not needed)"; }
for f in gt-menu-v2.json gt2-arcade.json; do
    if [ -f "$dest/$f" ] && { ours "$dest/$f" "systems/menu/data/$f" || ours "$dest/$f" "assets/menu/$f"; }; then
        gone "$dest/$f"
    fi
done
for f in gt-menu-bg.png title-logo.png; do
    if [ -f "$dest/$f" ] && ours "$dest/$f" "assets/images/$f"; then gone "$dest/$f"; fi
done
# the old installer programs, now part of the game
for f in installer/ovol-install installer/ovol-install.exe install-discs.bat install-discs.sh; do
    if [ -f "$dest/$f" ]; then rm "$dest/$f"; echo "removed $dest/$f (part of the game now)"; fi
done
if [ -d "$dest/installer" ]; then rmdir "$dest/installer" || echo "kept $dest/installer: something else is in it"; fi
cp "$data/README.txt" "$dest/"
# (texts the owner of the folder edits: one that is there stays)
new() { [ -f "$2" ] || cp "$1" "$2"; }
new "$data/gitignore" "$dest/.gitignore"
new "$data/ROMS.txt" "$dest/ROMS/PUT-DISCS-HERE.txt"
new "$data/content.txt" "$dest/content/ABOUT.txt"
new "$data/saves.txt" "$dest/saves/ABOUT.txt"
chmod +x "$dest/game"
python3 -I "$here/../../tools/license-notices.py" "$dest/licenses.txt"
# game and game.exe are the only programs (by name or by how the file starts; not looked at: what the discs gave, the
# owner's discs, saves and music, git)
others=0
while IFS= read -r -d '' f; do
    case "${f#"$dest"/}" in game | game.exe) continue ;; esac
    case "${f,,}" in *.exe | *.dll | *.so | *.bat | *.cmd | *.com | *.ps1 | *.vbs | *.msi | *.sh) bad=1 ;; *) bad=0 ;; esac
    case "$(head -c 4 "$f" | od -An -tx1 | tr -d ' \n')" in 7f454c46 | 4d5a* | 2321*) bad=1 ;; esac
    if [ $bad = 1 ]; then echo "a program that is not the game: $f" >&2; others=1; fi
done < <(find "$dest" \( -path "$dest/.git" -o -path "$dest/ROMS/*" -o -path "$dest/saves/*" -o -path "$dest/music/*" -o -path "$dest/content/gt[1-4]" \) -prune -o -type f -print0)
[ $others = 0 ] || exit 1
echo "staged $dest"
