#!/bin/bash
# linux-release.sh [GLIBC]: the Linux game for players, for systems with glibc GLIBC (2.31) or newer: Debian 11, Ubuntu 20.04,
# Fedora 32, SteamOS 3. A plain `cargo build` needs the glibc of the system it ran on, which most players do not have.
# It links with zig, which brings every glibc's symbols; no container and no system packages. zig and cargo-zigbuild go
# into a Python environment of their own the first time (ZIG_VENV, about 400 MB).
# CARGO: the command to build with (tools that hold a build lock). The game is CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/game.
set -euo pipefail
cd "$(dirname "$0")/.."
glibc=${1:-2.31}
venv=${ZIG_VENV:-$HOME/.cache/gt-legacy/zig-venv}
target=x86_64-unknown-linux-gnu
if [ ! -x "$venv/bin/cargo-zigbuild" ]; then
    python3 -m venv "$venv"
    "$venv/bin/pip" install --quiet ziglang==0.15.2 cargo-zigbuild==0.25.1
fi
export PATH="$venv/bin:$PATH"
# (libudev, for the controllers, is the build system's own and asks for that system's glibc; the player's has its own)
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="${CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS:-} -C link-arg=-Wl,--allow-shlib-undefined"
${CARGO:-cargo} zigbuild --release --target "$target.$glibc" -p game-app
game=${CARGO_TARGET_DIR:-target}/$target/release/game
needs=$(objdump -T "$game" | grep -oE 'GLIBC_[0-9.]+' | sort -uV | tail -1)
echo "$game: needs $needs, and: $(objdump -p "$game" | awk '/NEEDED/ { printf "%s ", $2 }')"
[ "$(printf '%s\n' "GLIBC_$glibc" "$needs" | sort -V | tail -1)" = "GLIBC_$glibc" ] || { echo "newer than glibc $glibc"; exit 1; }
