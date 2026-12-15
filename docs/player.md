# Player

`bsxx-player` is a desktop window around the runtime (see [runtime.md](runtime.md)). It draws the runtime's picture, passes mouse and keyboard to it, and plays its sound. It keeps no game logic of its own.

```sh
cargo run --release -p bsxx-player -- <game folder or .iso>
```

With no path, the current folder is used when it holds `bsxx.dat`; otherwise the usage is printed. Options:

- `--font FILE`: the font for the message text (see below).
- `--no-audio`: do not open a sound device.

## Window

The window opens at the game's size (`[main window]` of `bsxx.cfg`, else 800x600). It can be resized; the picture keeps its aspect ratio and the rest is black. Mouse positions are mapped back to game pixels. Alt+Enter or F11 switches borderless full screen. Closing the window quits. So does the game's own quit (Esc asks first).

The game advances by the real time between frames (about 60 a second); one step is at most 100 ms, so a stalled window does not make the game jump ahead.

## Keys and mouse

| Input | Does |
| --- | --- |
| Left button | click, or press a button of the game menu, a choice, a map icon |
| Right button | right click (hides the window, leaves a scene replay) |
| Wheel up | open the backlog while a message waits; scrolls screens |
| Enter, Space | advance the text |
| Ctrl (held) | skip |
| Tab | hide the window |
| F6, F7 | status screen, dress screen |
| PageUp | backlog |
| 0 to 9 | dress stage (when the game has one) |
| Esc | ask to quit; also ends a movie |
| Alt+Enter, F11 | full screen |

Movies (`movie/op.mpg`, `movie/staffroll.mpg`, MPEG-1 with MP2 audio) are decoded and played when the script calls them. The picture is fitted into the game screen and the sound is mixed with the rest. A click or a key (Esc included) ends the movie. The decoder is [pl_mpeg](https://github.com/phoboslab/pl_mpeg) (see `THIRD_PARTY.md`); a build without the `movie` feature of `bsxx-runtime` skips movies.

## Saves

Saves go to the user data folder, never into the game folder:

| System | Folder |
| --- | --- |
| Linux | `~/.local/share/bsxx-rs/<game>/save` |
| macOS | `~/Library/Application Support/bsxx-rs/<game>/save` |
| Windows | `%APPDATA%\bsxx-rs\<game>\save` |

`<game>` is the name of the game folder (or of the image without `.iso`). The folder is created at start. It holds the original save files (`common.dat`, `no001` and so on; see [saves.md](saves.md)). `common.dat` is read at start. The path is printed at start.

## Font

The games name a font of the system that is not in their files, so the player looks for a Japanese one, in this order:

- Windows: `msgothic.ttc`, `msmincho.ttc`, `YuGothR.ttc`, `meiryo.ttc` in the `Fonts` folder of Windows.
- macOS: the Hiragino collections in `/System/Library/Fonts`, then Arial Unicode.
- Linux: what `fc-match :lang=ja` names, then the IPA, Noto CJK, Takao and VL Gothic paths.

A file counts only if it has hiragana, katakana and a common kanji. A `.ttc` collection is read at its first face. `--font FILE` overrides the search. Without a font the text is blank and a note is printed.

## Sound

Sound comes out through the system's default output device (`cpal`). The runtime mixes at 44100 Hz on its own clock; the player passes what was mixed each frame to the device, converting the rate and channels when the device differs. Without a device, or with `--no-audio`, a note is printed and the game goes on silent.

The `audio` cargo feature (on by default) holds this. `cargo build -p bsxx-player --no-default-features` leaves it out and needs no system sound library. On Linux the build needs ALSA headers (`libasound2-dev` on Debian and Ubuntu).

## Releases

The GitHub workflow in `.github/workflows/release.yml` builds the player and the tool for four targets: Linux x86_64, Windows x86_64, macOS arm64 and macOS x86_64. Pushing a tag named `v*` builds the four archives and creates a draft GitHub release with them; someone has to review and publish that draft by hand. Running the workflow by hand (workflow_dispatch) builds the archives as workflow artifacts only, and creates no release.

## Not done

- Movies are decoded on the main thread; a slow machine may stutter.
- No file dialog; the game is given on the command line.
- The sound queue is not tuned for latency (up to a second is held).
