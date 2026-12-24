> [!WARNING]
> Early work. The games run headless: pictures, sound, windows, screens and original save files work. There is a player too (`bsxx-player`, for Windows, macOS, Linux, Android and iOS; see [docs/player.md](docs/player.md)), still early.

# bsxx-rs

English | [简体中文](README.zh-CN.md)

A reimplementation of BISHOP's BSXX engine in Rust. It reads the original game files; you need your own copy of the game. Engine behaviour is taken from the game files and, where needed, from the engine program, which the runtime itself never loads.

## Status

The format readers cover `BSAr` archives, `BSS-Graphics` images and `BSS-Composition` containers, and the layout of `BSXScript` 2.0 / 3.x scripts (header, tables, labels, instruction lengths). The script VM runs scripts headless and logs the engine opcodes (`bsxx-tool run`). The runtime draws the layers, transitions, windows and the engine screens (title, config, save and load, backlog, museum, map, dress, status), mixes the sound, and reads and writes the original save files; `bsxx-tool snap` runs a game and writes the screen as a PNG. Per-game status is in [docs/games.md](docs/games.md).

## Getting started

Rust 1.88 or newer.

```sh
cargo build --release
cargo run --release -p bsxx-tool -- check <game folder>
```

A package disc image (`.iso`) works in place of the folder; it is read as it is, nothing is extracted.

The tool's commands are in [docs/cli.md](docs/cli.md).

To play, run the desktop player on a game folder or image (see [docs/player.md](docs/player.md)):

```sh
cargo run --release -p bsxx-player -- <game folder or .iso>
```

Builds for Windows, macOS, Linux, Android (APK) and iOS (unsigned IPA) are on the [releases page](https://github.com/itsCheney/bsxx-rs/releases). On a phone or tablet the app opens a list of folders; copy the game folder (or its `.iso`) to the device and pick it there ([docs/player.md](docs/player.md#android-and-ios)).

## Docs

- [Games](docs/games.md): how far each game gets.
- [File formats](docs/formats.md): archives, images, scripts and text files, and how sure each part is.
- [Script VM](docs/vm.md): opcodes, engine opcodes and their arguments.
- [Sound](docs/sound.md): the sound opcodes, files, mixer, volumes and fades.
- [Engine and games](docs/engine.md): what all games share, the engine generations, screens set up by data, Lua.
- [Runtime](docs/runtime.md): what the headless runtime does, and how sure each part is.
- [Open guesses](docs/guesses.md): what is still a guess and why.
- [Saves](docs/saves.md): the original save files and how the runtime maps them.
- [Traces](docs/trace.md): comparing runs with the original program.
- [Engine builds](docs/builds/): address tables of the programs read.
- [Command line](docs/cli.md): `bsxx-tool`.
- [Player](docs/player.md): the player on desktop, Android and iOS: keys, touch, saves, fonts, sound.
- [Third-party references](THIRD_PARTY.md).

## Layout

| Crate | What it is |
| --- | --- |
| `bsxx-format` | File formats. No platform code. |
| `bsxx-vm` | Script VM. Engine opcodes are handed back to the caller. No platform code. |
| `bsxx-trace` | Trace files and the trace diff, for comparing runs with the original program ([docs/trace.md](docs/trace.md)). |
| `bsxx-runtime` | The engine without a window: layers, actions, transitions, windows, screens and saves; draws the screen as an RGBA picture. |
| `bsxx-audio` | Sound: Ogg Vorbis decoding, a software mixer and the sound opcodes' behaviour. Headless, no sound device. |
| `bsxx-tool` | Command line tool to inspect a game folder, run a script headless and compare traces. |
| `bsxx-player` | The player: a window around the runtime, with sound output. The same crate is the iOS app. |
| `bsxx-android` | The Android app's entry point (a native activity around `bsxx-player`). |

Packaging for the phones is in `mobile/` (`build-apk.sh`, `build-ipa.sh`).

## Rules for this project

- Game data never goes into the repository: no images, scripts, sound, executables or dumps. Tests use small files built in code.
- The runtime never needs or loads the executable, and copy protection is out of scope.
- Unknown opcodes and engine calls are reported with their arguments. They are never treated as success just to keep a script going.

Before committing, run `cargo test --workspace`.

## Credits

The archive and image layouts follow [GARbro](https://github.com/morkt/GARbro) (MIT). See [THIRD_PARTY.md](THIRD_PARTY.md).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

The license gives no rights to the original games, their programs, pictures, sound or scripts.
