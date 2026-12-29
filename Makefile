# GT Legacy build space. Every cargo call runs niced, with a 9 GB address-space limit and two jobs
# (this machine: WSL, 15 GB RAM, shared with other work).
#
#   make            same as `make check`
#   make build      debug build of the workspace
#   make release    release build
#   make test       all tests
#   make check      fmt-check + clippy + test
#   make fmt        format the code
#   make windows    release build for Windows (x86_64-pc-windows-gnu, mingw-w64)
#   tools/linux-release.sh   the Linux game for players (glibc 2.31 or newer; `make release` needs this system's)
#   make render-check  the render gate (`render-check run`): texture reach census + reference shots against the
#                   saved baselines in ~/.cache/gt-legacy/ref-check; nonzero on new failures.
#                   RENDERCHECK_ARGS=--accept saves this run as the new baseline (after a fix you checked).
#   make clean

SHELL := /bin/bash
.SHELLFLAGS := -eu -o pipefail -c
.DEFAULT_GOAL := check

CARGO   ?= cargo
JOBS    ?= 2
MEMKB   ?= 9000000
# macOS has no address-space limit (`ulimit -v` is an error there): niced only.
ifeq ($(shell uname -s),Darwin)
RUN      = nice -n 19
else
RUN      = ulimit -v $(MEMKB); nice -n 19
endif
WINDOWS := x86_64-pc-windows-gnu

# Nothing to build until the first crate is listed in Cargo.toml's members.
EMPTY := $(shell $(CARGO) metadata --format-version 1 --no-deps 2>/dev/null | grep -q '"workspace_members":\[\]' && echo 1)

.PHONY: build release test check fmt fmt-check clippy windows render-check clean

define guard
	@if [ -n "$(EMPTY)" ]; then echo "workspace has no crates yet (Cargo.toml members = [])"; exit 0; fi
endef

build:
	$(guard)
	@[ -n "$(EMPTY)" ] || { $(RUN) $(CARGO) build -j$(JOBS) --workspace; }

release:
	$(guard)
	@[ -n "$(EMPTY)" ] || { $(RUN) $(CARGO) build -j$(JOBS) --workspace --release; }

test:
	$(guard)
	@[ -n "$(EMPTY)" ] || { $(RUN) $(CARGO) test -j$(JOBS) --workspace; }

fmt:
	$(guard)
	@[ -n "$(EMPTY)" ] || $(CARGO) fmt --all

fmt-check:
	$(guard)
	@[ -n "$(EMPTY)" ] || $(CARGO) fmt --all -- --check

clippy:
	$(guard)
	@[ -n "$(EMPTY)" ] || { $(RUN) $(CARGO) clippy -j$(JOBS) --workspace --all-targets -- -D warnings; }

check: fmt-check clippy test

windows:
	$(guard)
	@[ -n "$(EMPTY)" ] || { $(RUN) $(CARGO) build -j$(JOBS) --workspace --release --target $(WINDOWS); }

# Software adapter (lavapipe) unless GTL_RENDER_ADAPTER says otherwise; MALLOC_ARENA_MAX=2 keeps one lavapipe device
# under 3 GB of address space.
RENDERCHECK_ARGS ?=
render-check:
	$(RUN) $(CARGO) build -j$(JOBS) --release -p render-check
	$(RUN) env GTL_RENDER_ADAPTER=$${GTL_RENDER_ADAPTER:-software} MALLOC_ARENA_MAX=2 \
		$${CARGO_TARGET_DIR:-target}/release/render-check run $(RENDERCHECK_ARGS)

clean:
	$(CARGO) clean
