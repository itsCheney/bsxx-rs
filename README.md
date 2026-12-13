> [!WARNING]
> Early work. The file formats are read and the script VM runs headless; there is no picture or sound yet.

# bsxx-rs

English | [简体中文](README.zh-CN.md)

A reimplementation of BISHOP's BSXX engine in Rust. It reads the original game files; you need your own copy of the game. Engine behaviour is taken from the game files and, where needed, from the engine program, which the runtime itself never loads.

## Status

The format readers cover `BSAr` archives, `BSS-Graphics` images and `BSS-Composition` containers, and the layout of `BSXScript 3.x` scripts (header, tables, labels, instruction lengths). The script VM runs scripts headless and logs the engine opcodes (`bsxx-tool run`). Per-game status is in [docs/games.md](docs/games.md).

## Getting started

Rust 1.85 or newer.

```sh
cargo build --release
cargo run --release -p bsxx-tool -- check <game folder>
```

A package disc image (`.iso`) works in place of the folder; it is read as it is, nothing is extracted.

The tool's commands are in [docs/cli.md](docs/cli.md).

## Docs

- [Games](docs/games.md): how far each game gets.
- [File formats](docs/formats.md): archives, images, scripts and text files, and how sure each part is.
- [Script VM](docs/vm.md): opcodes, engine opcodes and their arguments.
- [Sound](docs/sound.md): the sound opcodes, files, mixer, volumes and fades.
- [Engine and games](docs/engine.md): what all games share, the engine generations, screens set up by data, Lua.
- [Runtime](docs/runtime.md): what the headless runtime does, and how sure each part is.
- [Engine builds](docs/builds/): address tables of the programs read.
- [Command line](docs/cli.md): `bsxx-tool`.
- [Third-party references](THIRD_PARTY.md).

## Layout

| Crate | What it is |
| --- | --- |
| `bsxx-format` | File formats. No platform code. |
| `bsxx-vm` | Script VM. Engine opcodes are handed back to the caller. No platform code. |
| `bsxx-trace` | Trace files and the trace diff, for comparing runs with the original program ([docs/trace.md](docs/trace.md)). |
| `bsxx-audio` | Sound: Ogg Vorbis decoding, a software mixer and the sound opcodes' behaviour. Headless, no sound device. |
| `bsxx-tool` | Command line tool to inspect a game folder, run a script headless and compare traces. |

The runtime and the desktop player come next, in their own crates.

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
