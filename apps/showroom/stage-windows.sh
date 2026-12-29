#!/bin/bash
# Stage the Windows Showroom: showroom.exe (release, x86_64-pc-windows-gnu, stripped), showroom.cfg and a README into
# DEST. Nothing from a disc is staged: the cars are read from the installs that showroom.cfg's ovol_root lines name.
#
#   apps/showroom/stage-windows.sh DEST
#
# Build first: CARGO_TARGET_DIR=... cargo build --release --target x86_64-pc-windows-gnu -p showroom
# (the exe is looked up under $CARGO_TARGET_DIR, default ./target).
set -euo pipefail
[ $# -eq 1 ] || { sed -n '2,8p' "$0"; exit 2; }
dest=$1
here=$(cd "$(dirname "$0")" && pwd)
target=${CARGO_TARGET_DIR:-$here/../../target}
exe=$target/x86_64-pc-windows-gnu/release/showroom.exe
[ -f "$exe" ] || { echo "no $exe: build it first" >&2; exit 1; }
mkdir -p "$dest"
x86_64-w64-mingw32-strip -o "$dest/showroom.exe" "$exe"
cp "$here/data/README.txt" "$dest/README.txt"
cp "$here/data/showroom.cfg" "$dest/showroom.cfg"
# only Windows' own DLLs may be imported (anything else would have to be staged too)
x86_64-w64-mingw32-objdump -p "$dest/showroom.exe" | sed -n 's/.*DLL Name: //p' | sort -fu
echo "staged $dest"
