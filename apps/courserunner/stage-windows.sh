#!/bin/bash
# Stage the Windows CourseRunner: courserunner.exe (release, x86_64-pc-windows-gnu, stripped), courserunner.cfg and a
# README into DEST. Nothing from a disc is staged: courses are read from the installs that courserunner.cfg's
# ovol_root lines name.
#
#   apps/courserunner/stage-windows.sh DEST
#
# Build first: CARGO_TARGET_DIR=... cargo build --release --target x86_64-pc-windows-gnu -p courserunner
# (the exe is looked up under $CARGO_TARGET_DIR, default ./target).
set -euo pipefail
[ $# -eq 1 ] || { sed -n '2,9p' "$0"; exit 2; }
dest=$1
here=$(cd "$(dirname "$0")" && pwd)
target=${CARGO_TARGET_DIR:-$here/../../target}
exe=$target/x86_64-pc-windows-gnu/release/courserunner.exe
[ -f "$exe" ] || { echo "no $exe: build it first" >&2; exit 1; }
mkdir -p "$dest"
x86_64-w64-mingw32-strip -o "$dest/courserunner.exe" "$exe"
cp "$here/data/README.txt" "$dest/README.txt"
cp "$here/data/courserunner.cfg" "$dest/courserunner.cfg"
# only Windows' own DLLs may be imported (anything else would have to be staged too)
x86_64-w64-mingw32-objdump -p "$dest/courserunner.exe" | sed -n 's/.*DLL Name: //p' | sort -fu
echo "staged $dest"
