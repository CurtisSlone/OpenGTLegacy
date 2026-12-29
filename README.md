# Grand Tour Legacy

![Grand Tour Legacy](assets/images/title-logo.png)

Grand Tour Legacy is a PC game engine that plays the cars and courses of Gran Turismo 1 through 4 together, read from
discs you own. It is written in Rust.

This repository holds code and documentation only. It contains no game data: no cars, courses, textures, sounds or
music from any disc. To play, you need your own copies of the games. The installer reads them and builds a local
content folder.

## What is here

| Folder | Holds |
|---|---|
| `apps/` | programs: the game, the installer, the Showroom (car viewer), CourseRunner (course viewer) |
| `tools/` | content tools, checks |
| `systems/` | game systems: physics, drawing, career, menus, replays, camera, audio, HUD |
| `content/` | OVol, the shared content format every title is installed into, and layout-check for title readers |
| `content/titles/` | readers for each game's disc formats (GT1, GT2, GT3, GT4) |
| `engine/` | renderer, audio output, input, storage, UI |
| `third-party/` | a patched copy of wgpu-hal (see its own README) |

Code depends only downward: apps on tools and systems, systems on content and engine.

## Building

You need the Rust toolchain named in `rust-toolchain.toml` (rustup installs it on first build).

```
cargo build --release -p game-app
```

### macOS (Apple Silicon)

Install Apple's command line tools (`xcode-select --install`) and [rustup](https://rustup.rs), then build the game and
its own files (menu layout and pictures), which it looks for in `content` next to the program:

```
cargo build --release -p game-app -p ovol-tools
target/release/ovol-tools assets target/release/content assets
target/release/game
```

The game draws through Metal. The macOS build has no sound output and reads no controllers yet: play with the keyboard.

### Checks

`make` runs formatting checks, clippy and the tests. See the top of the `Makefile` for the other targets, including
the Windows build.

`cargo xtask check` runs clippy (Linux and Windows), the tests and the source checks in one command.

Tests that need real game data are skipped when no data is found. They read installed content or disc images from
paths given at run time and never write to them.

## License

Everything in this repository is released into the public domain under CC0 1.0 (see `LICENSE`), except
`third-party/wgpu-hal`, which keeps its own MIT and Apache-2.0 licenses.

Gran Turismo is a trademark of Sony Interactive Entertainment. This project is not affiliated with or endorsed by
Sony Interactive Entertainment or Polyphony Digital.
