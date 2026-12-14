# 隷従の制服

2025. Download layout: no installer, `startup.exe` with `startup.ini` and `startup.bmp`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `rsdl.exe` | `9d25ebe5f5f63972135fff3811832dfa39723409cab98759e96e18d8d1cc6756` | The engine. PE time stamp 2025-08-15 06:44:19 UTC, 32-bit. Not packed, `.text` entropy 6.65. |
| `startup.exe` | `6c8fbda66551e6d1f9ae5f364747be730c02336df6e2a1704449177378eea988` | Launcher, time stamp 2024-05-01. |
| `boot.exe` | `02464b840f3c91cf8d1c7159dab9612ba955621710abdca15013c63a88906c17` | Time stamp 2025-08-15. |
| `bsxx.dat` | `0947d577e5ff1b02ca1656002a0f5ed3339c5b5233fa0b2b2d98343de6ebae7c` | Script, `BSXScript 3.3`, 6,240,692 bytes. |

## What reads

- 21 archives, all `BSAr` version 3, 22,704 files. New next to the older titles: `embed.bsa` and a Lua file in the archives (the folder ships `COPYING_lua`).
- 6,783 pictures. All decode.
- The script: 1.82 MB of code, 2,978 labels, 35,566 messages. Every instruction has a known length.

## Not yet

The Lua files and what calls them.

## Support

Static check against 侵蝕, from the engine and the text files. There is no script of this game on disk (only `rsdl.exe` is on disk), so what the script calls is not known. `rsdl.exe` names 隷従の制服 in its resources and its cfg matches this game. Engine details are in [../builds/engine-2022-25.md](../builds/engine-2022-25.md).

- **Engine.** `rsdl.exe` is the same code as `snskdl.exe`: 6 bytes of `.text` differ and all lie in relocated fields; 55 bytes of `.rdata` differ (the launcher sync name and a few values). All strings the program reads are equal, so the named-command table and the cfg names are the same. The addresses of the 侵蝕 page hold. It is dated 2025-08, the newest of the five.
- **cfg.** Parses. The same 33 sections as 侵蝕. New key: `[cg viewer] bgv all stop` (a button of the CG viewer that stops the background voice, with `bgv volume region`, `bgv detail` and `bgv volume`; the runtime draws the viewer's detail buttons and reports them as not done). 35 data slots per page (28 in 侵蝕; read from the cfg, so no change). No `select frame` in the data screen (optional). `[button object]` has 193 names (new `map_ch05_*`), more `[bu color adjustment]` names, `ch04 dress12`. Different values: the positions of the title buttons, the museum buttons and the free-sight controls. `max strip = 7`.
- **Layouts and keyframe scripts.** `define.bsa` has the same layout files as 侵蝕 (no `status_layout`). All parse. New keyframe scripts for chapter and title cards (`eyecatch_chbase`, `chbg`, `chbu`, `chtitle`, `harembase`, `haremtitle`, `logo`, `bg1`, `bg2`); they parse with the runtime's parser. Three of them (`chtitle`, `haremtitle`, `logo`) turn the picture about the x axis (from 90 or 96 degrees to 0, with a scale and opacity change); the runtime applies this (see [../runtime.md](../runtime.md)). 侵蝕's scripts use none.
- **Screens.** The same set as 侵蝕. In the runtime: title, config, save and load (35 per page), custom map, backlog, museum, dress. Not in the runtime: free-sight, status (no layout, so nothing to show) and the CG viewer's background voice stop, plain `map` (empty section). `boot.lua` is the same file as in 侵蝕, the only Lua file; so no Lua `state` screen can exist (the archive has no other Lua).

**Verdict: expected to run like 侵蝕; unknown until the script can be run.** The cfg keys it adds are small. Needs: the CG viewer's bgv stop. A run check needs `bsxx.dat`, the archives and pictures (the folder has no data on disk besides the exe), then `bsxx-tool snap` and a trace compare; the probe spec of 侵蝕 can be reused as is.

### Run check

Run with the release `bsxx-tool` on `reijuu-orig` (the original script and cfg; 1024x768), IPAGothic as the font.

- **Script.** `bsxx-tool run bsxx.dat 3000000` ran 3,000,000 engine opcodes headless (about 24 s) with no VM error and no unknown opcode. The `system` calls are the usual set; it ends in the day loop (morning, map, night). The header, opcodes and the named commands are those of 侵蝕, so the static check held.
- **Boot, title.** Warning page, then the title picture with its six buttons. The buttons draw in the cfg's places.
- **Story.** `--title 1` plus 20 and 60 clicks: a room background, a character picture and the message window draw correctly; text is fine.
- **Config, load, museum.** All draw with their buttons. The load screen has 35 slots per page and the museum tabs and counters show. The CG viewer's background voice stop was not exercised.
- **Map.** `--title 1 --until map` (also with `--ms 30000`) reaches the first map: a city picture, seven character cards (one apart from the others), the rest and go-home buttons. The place strips (kind 2, 1024x150) are placed by the two extra numbers of `image_load_ex` (y 171, 323 and 475), which the runtime used to ignore; they all landed at the top left, so the top 150 pixels showed a street strip over the sky. Fixed: the sky shows on top, and the character cards sit inside their strips. The third strip is turned into `reserved` by the script at this stage and does not show. No original shot of this map to compare.
- **Keyframe rotation.** The title, chapter and logo cards were not reached in `snap` runs (the script calls sit in parts of the story the clicks did not reach). The three scripts were played by hand on the card pictures: the picture tilts about its middle, shrinks to a thin band at 90 degrees and opens to full height while its opacity rises. Not compared with the original.
