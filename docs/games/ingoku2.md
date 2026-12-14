# 淫獄の放課後2

DL version, 2025 (archive dated 2025-01-31). The download holds an installer folder. The game files are in `Files/`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `Files/ingk2dl.exe` | `3c2b90dc7d9f1933ff357130858870dbaa5b8bd77c4b141e3c5d8fa99505803e` | The engine. PE time stamp 2024-12-10 01:27:36 UTC, 32-bit, not packed. |
| `Files/startup.exe` | `6c8fbda66551e6d1f9ae5f364747be730c02336df6e2a1704449177378eea988` | Launcher, time stamp 2024-05-01. |
| `Files/boot.exe` | `6a5d66bd495c3bba4bbee6c601c07678550e5c3817460c9c1d701a891e5e6f23` | Time stamp 2024-12-10. |
| `Files/bsxx.dat` | `f2dfc8b15523bd06219c464038eff50e258d195ba83b9b27f299dbaa1bb0be30` | Script, `BSXScript 3.3`. |

## What reads

- 21 archives, 22,508 files.
- 6,989 pictures. Frames: BGRA with LZ 3,420, BGRA with run-length 2,657, 8-bit with run-length 1,096, BGR with run-length 126, BGR with LZ 3. All decode.
- Three compositions in `GraphicsBU04.bsa` are only the 0x20-byte header with a frame count of 1: `a/f/body/bu04f0081a_hair.bsg`, `bu04f6001a_hair.bsg` and `bu04f6081a_hair.bsg`. The reader treats these as having no frames. What the engine does with them is not known.
- The script: 1.87 MB of code, 2,923 labels, 34,451 messages, 24 character names, 59 `#` and 1 `@` variables.
- `bsxx-tool check` reports 0 errors.

The engine is not packed, so it can be read for the VM work.

## Not yet

Everything that runs: the VM, engine calls, screens. The `.link`, `_layout` and `.db` files and `bsxx.cfg`.

## Support

Static check against 侵蝕, from the engine, `bsxx.cfg`, the layout files and the script. Nothing was run on the game's pictures or sound. Engine details are in [../builds/engine-2022-25.md](../builds/engine-2022-25.md).

- **Engine.** `ingk2dl.exe` has the same code as `snskdl.exe` (and as `ingkdl.exe`, which it matches byte for byte except for the launcher sync name and the position of some data): `.text` is equal once the relocated address fields are masked, and so are all strings the program reads. The addresses of the 侵蝕 page hold.
- **Script.** `bsxx-tool run` runs 100,000 engine opcodes headless with no VM error. Same eight `system` calls as the first game (`title`, `op`, `staffroll`, `custom map`, `ActionType1` x2, `is animeted` x2). No Lua opcode, no `system2`, no attach. Layer kinds used: 1, 2, 3, 0xB, 0x10, 0x11, 0xA0. The 188 names loaded as kind 0xA0 are exactly the 188 keys of `[button object]`. 59 `#` variables and 4 registers.
- **cfg.** Parses. The same 33 sections as 侵蝕. No new key. Fewer keys: no `select frame` in the data screen (the runtime treats the picture as optional). 30 data slots per page (28 in 侵蝕), read from the cfg. Different values: the positions of the title buttons, the game menu, the museum buttons and the free-sight controls. The dress screen section has more `level` keys (`level124` to `level133`) and `ch04 dress12`; it reads them in loops. `museum_buex_layout` equals 侵蝕's in structure; `bgv_layout` differs in the voice row names. `max strip = 7`.
- **Screens.** The same set as 侵蝕. In the runtime: title, config, save and load, custom map, backlog, museum, dress. Not in the runtime: free-sight, status (no layout, so nothing to show), the clickable game menu, plain `map` (empty section; the script does not call it). `boot.lua` is the same file as in 侵蝕; no Lua call in the script.
- **Unused keys.** As for 侵蝕 (see the first game's list). One line of `[system button]` (`quick load`) lacks a comma; the runtime does not read that section.

**Verdict: expected to run like 侵蝕.** No addition found. Unknown: what the engine does with the three header-only compositions of `GraphicsBU04.bsa` (a hair picture of a character body); a run check will show whether they are asked for. A run check needs this game's archives (only `bsxx.dat` and the exe are on disk): `bsxx-tool snap --title 1 --until map`, then click-throughs and a trace compare.

### Run check

Run with the release `bsxx-tool` on the extracted `Files` folder (1024x768), IPAGothic as the font.

- **Script.** `bsxx-tool run bsxx.dat 3000000` ran 3,000,000 engine opcodes headless (about 20 s) with no VM error and no unknown opcode; it ends in the day loop (morning, map, night) because the headless run never picks a map icon. The only `system` calls are the eight of the static check.
- **Boot, title.** Warning page, then the title picture with its six buttons.
- **Story.** `--title 1` plus 20 and 60 clicks: corridor and office backgrounds, a character picture and the message window draw correctly; text is fine.
- **Config, load, museum.** All three draw with their buttons and tabs. The load screen has 30 slots per page as in the cfg. The museum CG and scene modes show character tabs and counters at 0.
- **Map.** `--title 1 --until map --ms 2500` reaches the first map: the school building picture, several character cards, the rest and go-home buttons. Nothing missing was reported. This game gives no `image_load_ex` kind 2 note.
- **Failures.** None seen. The three header-only compositions of `GraphicsBU04.bsa` were not asked for in these runs (not proof for the dress screen, which was not opened).
