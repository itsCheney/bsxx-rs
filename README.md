# bsxx-rs

[![CI](https://github.com/itsCheney/bsxx-rs/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/itsCheney/bsxx-rs/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/itsCheney/bsxx-rs)](https://github.com/itsCheney/bsxx-rs/releases/latest)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

**English** | [简体中文](README.zh-CN.md)

A cross-platform reimplementation, in Rust, of the BSXX engine used by BISHOP's games from 2012 on.

**Status:** work in progress. 21 games, from 2012 to 2025, open and run, some checked more closely than others; see [docs/games.md](docs/games.md).

## Screenshots

<table>
  <tr><th colspan="2">館 ～官能奇譚～ インモラルエディション</th></tr>
  <tr><td><img src="docs/screenshots/yakata-scene.webp" width="400" alt="Message window"></td><td><img src="docs/screenshots/yakata-config.webp" width="400" alt="Config screen"></td></tr>
  <tr><td align="center">Message window</td><td align="center">Config screen</td></tr>
  <tr><th>侵蝕</th><th>放課後3 ～狙われた純潔～</th></tr>
  <tr><td><img src="docs/screenshots/shinshoku-scene.webp" width="400" alt="A background, windows hidden"></td><td><img src="docs/screenshots/houkago3-scene.webp" width="400" alt="Message window and game menu"></td></tr>
  <tr><td align="center">A background, windows hidden</td><td align="center">Message window and game menu</td></tr>
  <tr><th colspan="2">Android and iOS app</th></tr>
  <tr><td><img src="docs/screenshots/app-library.webp" width="400" alt="Library"></td><td><img src="docs/screenshots/app-game.webp" width="400" alt="A game with the touch buttons"></td></tr>
  <tr><td align="center">Library</td><td align="center">A game with the touch buttons</td></tr>
</table>

The games belong to their makers and are not part of this repository. The app pictures were taken in a desktop window.

## Play

You need your own copy of the game. Get bsxx-rs from the [releases](https://github.com/itsCheney/bsxx-rs/releases/latest).

- **Windows, macOS, Linux:** run `bsxx-player <game folder>`. A disc image (`.iso` or `.mdf`) opens directly too.
- **Android 8 or newer:** install the APK, copy your games to the device and choose their folder in the app.
- **iOS and iPadOS 14 or newer:** the IPA is unsigned; install it with AltStore, SideStore or Sideloadly. The games go in the app's folder in the Files app.

Saves are the original's own format and go to the game's `save` folder.

| Key | Action |
| --- | --- |
| Click, Enter, Space | Go on |
| Hold Ctrl | Skip |
| Right click | Hide the windows, or close a screen |
| Mouse wheel up, Page Up | Backlog |
| Alt+Enter, F11 | Full screen |
| Escape | Quit (asks first), or end a movie |

The other keys, the touch gestures and the font options are in [docs/player.md](docs/player.md).

## Build

Rust 1.88 or newer and a C compiler. Linux also needs the ALSA headers (`libasound2-dev`).

```sh
git clone https://github.com/itsCheney/bsxx-rs
cd bsxx-rs
cargo run --release -p bsxx-player -- <game folder or image>
```

`bsxx-tool` looks into a game's files, runs it without a window and compares traces ([docs/cli.md](docs/cli.md)):

```sh
cargo run --release -p bsxx-tool -- check <game folder or image>
```

Run `cargo test --workspace` before committing. The packaging scripts for the phones are in `mobile/`.

## Docs

- [Games](docs/games.md), [player](docs/player.md), [command line](docs/cli.md)
- [Engine and games](docs/engine.md), [runtime](docs/runtime.md), [script VM](docs/vm.md), [sound](docs/sound.md)
- [File formats](docs/formats.md), [saves](docs/saves.md)
- [Traces](docs/trace.md), [open guesses](docs/guesses.md)
- Engine builds: [2012](docs/builds/engine-2012.md), [2014 to 2020](docs/builds/engine-2014-20.md), [2022 to 2025](docs/builds/engine-2022-25.md), [侵蝕 address tables](docs/builds/snskdl-2023.md)

## Crates

| Crate | What it is |
| --- | --- |
| `bsxx-format` | File formats: archives, pictures, scripts, saves, disc images |
| `bsxx-vm` | Script VM; hands engine opcodes back to the caller |
| `bsxx-runtime` | The engine without a window: layers, transitions, windows, screens, saves, Lua |
| `bsxx-audio` | Ogg Vorbis decoding, mixer and the sound opcodes |
| `bsxx-movie` | MPEG-1 movies |
| `bsxx-player` | The player for desktop, and the mobile app |
| `bsxx-android` | Entry point of the Android app |
| `bsxx-tool` | Command line tool |
| `bsxx-trace` | Trace files and their diff |

## Rules

- Game data never goes into the repository: no scripts, sound, programs or dumps, and no pictures other than the screenshots in `docs/screenshots/`. Tests use small files built in code.
- The runtime never runs the game's program, and copy protection is out of scope.
- Unknown opcodes and engine calls are reported with their arguments, never treated as success.

## Credits and licence

The archive and picture layouts follow [GARbro](https://github.com/morkt/GARbro) (MIT); some script header fields come from [BSXScript_Tool](https://github.com/crskycode/BSXScript_Tool). Movies are decoded by [PL_MPEG](https://github.com/phoboslab/pl_mpeg), and Lua scripts run on [Lua 5.2](https://www.lua.org/). See [THIRD_PARTY.md](THIRD_PARTY.md).

GPL-3.0-or-later, see [LICENSE](LICENSE). The licence gives no rights to the original games, their programs, pictures, sound or scripts.
