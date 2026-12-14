# 淫獄の放課後

DL version, 2023 (archive dated 2023-01-27). The files sit at the top of the game folder, with no `data` folder.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `ingkdl.exe` | `070d225ef5bcdf4dfa1a4113ef8e2991ed129b7db0a449b342cfcb4504e75a38` | The engine. PE time stamp 2022-12-05 10:08:33 UTC, 32-bit, not packed (normal `.text`). |
| `startup.exe` | `53f9ae74095b04a92ef087570f5c93a0d3da7f69914750053151ae9bf2eee6eb` | Launcher, time stamp 2022-12-05. |
| `boot.exe` | `3a791b159ae05a5d6c924ec9aecdebeb010b1d3629c88369679070774f04843f` | Time stamp 2011. |
| `bsxx.dat` | `62f0a113093bf093b723a30d2c1978e30604ea81ec1e3c83b6730a524c3b7b1a` | Script, `BSXScript 3.3`. |

## What reads

- 21 archives, all `BSAr` version 3, 22,472 files.
- 7,028 pictures. Frames: BGRA with LZ 3,680, BGRA with run-length 2,426, 8-bit with run-length 1,077, BGR with run-length 86, BGR with LZ 1. All decode.
- The script: 1.76 MB of code, 2,651 labels, 33,346 messages, 32 character names, 57 `#` and 1 `@` variables. Every instruction has a known length.
- `bsxx-tool check` reports 0 errors.

The engine is not packed, so it can be read for the VM work.

Sound: `bgm.bsa`, `se.bsa`, `sesys.bsa` and `Voice01.bsa` to `Voice05.bsa` index and play with `bsxx-audio` (see [../sound.md](../sound.md)).

## Not yet

Everything that runs: the VM, engine calls, screens. The `.link`, `_layout` and `.db` files and `bsxx.cfg`.

## Support

Static check against 侵蝕, from the engine, `bsxx.cfg`, the layout files and the script. Nothing was run on the game's pictures or sound. Engine details are in [../builds/engine-2022-25.md](../builds/engine-2022-25.md).

- **Engine.** `ingkdl.exe` has the same code as `snskdl.exe`: `.text` is byte for byte equal once the relocated address fields are masked, and every string the program reads (named commands, cfg sections and keys) is equal. Only the launcher sync name differs. The addresses of the 侵蝕 page hold. Its time stamp (2022-12) is eight months older than 侵蝕's, so this is the same engine, not an older one.
- **Script.** Read with `bsxx-tool run`: 100,000 engine opcodes run headless with no VM error. The header has 3 registers (侵蝕 has 4); the VM takes the count from the header. Only eight `system` calls in the whole script: `title`, `op`, `staffroll`, `custom map` (once) and `ActionType1` and `is animeted` (twice each, the second with an argument). No Lua opcode, no `system2`, no attach (0x3F). Layer kinds used: 1, 2, 3, 0xB, 0x10, 0x11 and 0xA0 (map icons). Every name loaded as kind 0xA0 (161) is a key of `[button object]` and the list is the same size.
- **cfg.** Parses with `bsxx_format::cfg`. The same 33 sections as 侵蝕. No new key. Fewer entries than 侵蝕: `[button object]` 161 (191), `[bu color adjustment]` 50 (90), thumbnails of the museum CG and scene pages 49 and 51 (52 and 59). Four extra `dress screen` keys (`common state7`, `level124` to `level129`) for a screen the runtime has not got. Values that differ: `max strip = 8` (7 in 侵蝕), positions of the title buttons, the game menu and the museum buttons. `museum_buex_layout` has two more entries under `bg_select` (`bar_base`, `scroll_bar`); the bu mode of the runtime does not read them. `define.bsa` has no `status_layout`, as in 侵蝕. `bgv_layout` differs only in the voice row names.
- **Screens.** The cfg configures the same screens as 侵蝕. Title, config, save and load, custom map, backlog and the museum (music, voice, CG, scene, bu) are in the runtime. Not in the runtime: the dress screen and its menu button (`system button dress`), the free-sight screen, the status screen (no layout in this game, so nothing to show), the plain `map` (`[map phase]` is empty; the script calls only `custom map`), the clickable game menu buttons. `boot.lua` is the same file as in 侵蝕 and the only Lua file; the script has no `state` or Lua call, so no Lua screen is used.
- **Keys the runtime does not use here.** `max strip` (the runtime default is 7; this game needs 8, see below), `eye pattern`, `hair suffix` and the other `[main window]` keys (`liquid mode`, `forced anime level`, `bg signature`, `sfx bg`, `screen tile`), `multi messages` and the `mm` keys, the date and time of the information window, `auto hide` and `show area` of the game menu. Same as for 侵蝕 (found by searching `crates/` for the key text, so a key built from parts may be missed).

**Verdict: expected to run like 侵蝕.** Needs one specific thing: the number of outfit stages must come from `[bustup setting] max strip` (8 here) instead of the default 7, or the stage search for character pictures stops one stage short (the runtime tries the digit of the name first, so the effect is probably small; a Guess). Everything else the script uses is already in the runtime. A run check needs this game's pictures and sound (`bsxx.dat` and the exe are on disk, the archives are not): `bsxx-tool snap --title 1 --until map` and a click-through of the first scenes, then a compare with a trace of the original under Wine.
