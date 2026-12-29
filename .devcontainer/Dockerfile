# The build environment for Grand Tour Legacy: the Rust toolchain from rust-toolchain.toml (with the Linux, Windows
# and Apple Silicon targets), mingw-w64 for the Windows game, the native libraries the Linux build links, Mesa's
# software Vulkan driver for the headless render tests, and zig for tools/linux-release.sh.
#
# The build context is the repository root (see devcontainer.json), so rust-toolchain.toml can be copied in.
# I used WSL for development. So I'm not really 100% sure if this devcontainer gives you what you need
# At any rate, it will definitely give you or an agent the base you need for deving with Gran Turismo Legacy

FROM rust:1.92.0-bookworm

ARG USERNAME=dev
ARG USER_UID=1000
ARG USER_GID=1000

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential \
        pkg-config \
        git \
        ca-certificates \
        curl \
        sudo \
        python3 \
        python3-venv \
        python3-pip \
        gcc-mingw-w64-x86-64 \
        g++-mingw-w64-x86-64 \
        binutils-mingw-w64-x86-64 \
        libudev-dev \
        libasound2-dev \
        libx11-dev \
        libxcursor-dev \
        libxrandr-dev \
        libxi-dev \
        libxkbcommon-dev \
        libxkbcommon-x11-0 \
        libwayland-dev \
        libvulkan1 \
        mesa-vulkan-drivers \
    && rm -rf /var/lib/apt/lists/*

# Rust's x86_64-pc-windows-gnu target links with the posix thread model of mingw-w64.
RUN update-alternatives --set x86_64-w64-mingw32-gcc /usr/bin/x86_64-w64-mingw32-gcc-posix \
    && update-alternatives --set x86_64-w64-mingw32-g++ /usr/bin/x86_64-w64-mingw32-g++-posix

# zig and cargo-zigbuild for tools/linux-release.sh (the Linux game for glibc 2.31 and newer), at the versions the
# script installs itself.
ENV ZIG_VENV=/opt/zig-venv
RUN python3 -m venv "$ZIG_VENV" \
    && "$ZIG_VENV/bin/pip" install --no-cache-dir ziglang==0.15.2 cargo-zigbuild==0.25.1

RUN groupadd --gid "$USER_GID" "$USERNAME" \
    && useradd --uid "$USER_UID" --gid "$USER_GID" -m -s /bin/bash "$USERNAME" \
    && echo "$USERNAME ALL=(root) NOPASSWD:ALL" > "/etc/sudoers.d/$USERNAME" \
    && chmod 0440 "/etc/sudoers.d/$USERNAME"

# The toolchain the repository names, installed once into the image so the first build does not download it.
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH
COPY rust-toolchain.toml /tmp/toolchain/rust-toolchain.toml
RUN cd /tmp/toolchain && rustup toolchain install \
    && rustup default "$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)" \
    && rm -rf /tmp/toolchain \
    && chown -R "$USER_UID:$USER_GID" "$RUSTUP_HOME" "$CARGO_HOME"

# Build output lives outside the source tree.
ENV CARGO_TARGET_DIR=/cargo-target \
    XTASK_WINDOWS_TARGET_DIR=/cargo-target-windows
RUN mkdir -p "$CARGO_TARGET_DIR" "$XTASK_WINDOWS_TARGET_DIR" \
    && chown "$USER_UID:$USER_GID" "$CARGO_TARGET_DIR" "$XTASK_WINDOWS_TARGET_DIR"

USER $USERNAME
WORKDIR /workspace
