# キョウセイ支配

Package version, 2024, from the disc image (`kss.iso`). Game files sit at the top of the disc. The tools read straight from the image: `bsxx-tool check kss.iso`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `kss.exe` | `2d14dab923bd4f63309e02ddc0bde0312ee0e2d87cf84db67d9cbdbd9de94281` | The engine. PE time stamp 2024-03-06 04:25:08 UTC, 32-bit, not packed. |
| `boot.exe` | `a6e6bdd2d39b8d36c4e61e8857ad847a67abb8add53bc66cc586fc9263f69127` | Time stamp 2024-03-06. |
| `StartUp.exe` | `6c8fbda66551e6d1f9ae5f364747be730c02336df6e2a1704449177378eea988` | Launcher, time stamp 2024-05-01. |
| `bsxx.dat` | `233a5933c0bc365558a772bbc151473a83090c1550e9510f9195153ba9c95b6e` | Script, `BSXScript 3.3`. |

## What reads

- 21 archives, all `BSAr` version 3, 22,794 files.
- 6,898 pictures (7,200 frames): BGRA with LZ or run-length, BGR with LZ or run-length, 8-bit with run-length. All decode.
- The script: 1.85 MB of code, 2,970 labels, 36,707 messages, 82 `#` and 1 `@` variables. Every instruction has a known length.

## Not yet

Everything that runs. The `.link`, `_layout` and `.db` files, `bsxx.cfg`, `cg.dat` and `scene.dat`.

## Support

Static check against 侵蝕, from the engine, `bsxx.cfg`, the layout files, a `common.dat` sample and the engine strings. There is no script of this game on disk, so what the script calls is not known. Engine details are in [../builds/engine-2022-25.md](../builds/engine-2022-25.md).

- **Engine.** `kss.exe` is the disc version and a different compile of the same engine: `.text` is 1 KB smaller and some object members sit at other offsets. It lacks the launcher handshake of the download builds (no `boot.exe` check, no shared-memory calls), so it starts without `boot.exe`. All other strings equal 侵蝕's, including the named-command table and the cfg names; the opcode dispatch table is identical. A difference in code beyond the launcher part was not ruled out (not compared function by function). The addresses of the 侵蝕 page do not apply to it.
- **Save sample.** `samples/saves/full-cg/kss_common.dat` (40,465 bytes) decodes with the 2022-and-later layout of `bsxx-tool save`: five CG groups, three window flags, 36,707 read flags (the script's message count), 3,036 CG names and 188 scenes seen. So the common file has the same shape as 侵蝕's.
- **cfg.** Parses. The same 33 sections as 侵蝕. New keys: `[system button] status` (a game menu button for the status screen) and two more data slots (`slot28 pos`, `slot29 pos`). The data screen has 30 slots per page (28 in 侵蝕); the runtime takes the count and the cells from the cfg, so this needs nothing. Also more dress keys (`ch05 dress09`, `dress51`, `level124` to `level127`; read in loops by the dress screen), a different `[bu color adjustment]` list and a `[button object]` list of 161 names. The game menu is laid out differently (same keys) and uses `switch_lamp` for its three lamps instead of `switch_lamp_auto`. One line of `[system button]` (`quick load`) lacks a comma before `game`; the runtime does not read that section, and what the engine does with it is unknown.
- **Layouts.** `define.bsa` holds `status_layout`, the only one of the five games that does. It parses with our brace reader: a base picture `status_base`, a back button (result 125), and an `inventory` page with a base and 48 picture slots, each shown when a `#` variable condition holds (`#status_chNN` equal to a stage number, `#status_chNN_evNN` not zero). The conditions are strings; the runtime would have to evaluate them against the VM's variables. `museum_buex_layout` has the two extra `bg_select` entries (`bar_base`, `scroll_bar`) that the bu mode does not read.
- **Screens.** Same set as 侵蝕, plus a working status screen (`[status screen] layout = status_layout`, no `script name`; opened by the status button and F6). Present in the runtime: title, config, save and load (30 per page), custom map, backlog, museum, dress, status, free-sight (only a script's `open freesight` reaches it; none of this game's buttons or keys do). Not present: plain `map` (`[map phase]` is empty). `boot.lua` is the same file as in 侵蝕 and the only Lua file, so no Lua `state` screen can exist.
- **Unused keys.** As for 侵蝕, plus the status entries above.

**Verdict: expected to run like 侵蝕 except for the status screen; unknown until the script can be run.** Needs: a check that the disc build's different compile does not change what the opcodes do. A run check needs `bsxx.dat`, the pictures and the archives of this game (the disc image), then the same `bsxx-tool snap` run and a trace of `kss.exe` under Wine (the probe point is at another address, see the builds page).

### Run check

Run with the release `bsxx-tool` on `kss.iso` in place (1024x768), IPAGothic as the font. The script is read from the image (`bsxx.dat` inside it); the disc build starts without the launcher.

- **Script.** `bsxx-tool run kss.iso/bsxx.dat 3000000` ran 3,000,000 engine opcodes headless (about 15 s) with no VM error and no unknown opcode. The only `system` calls are `title`, `op`, `staffroll`, `custom map`, `ActionType1` and `is animeted`. It ends in the day loop (morning, map, night). Opcodes seen are those of 侵蝕, so the disc compile showed no difference in these runs (not compared against the original).
- **Boot, title.** Warning page, title picture with six buttons.
- **Story.** `--title 1` reaches a sickroom background with the day-start messages; the first map is reached after fewer than 20 clicks (the opening is short), so 20 and 60 clicks show the map scene itself.
- **Config, load, museum.** All draw with their buttons; the load screen has 30 slots per page. The museum CG and scene modes show the character tabs and counters at 0.
- **Map.** `--title 1 --until map --ms 2500` reaches the map: school building picture, five character cards in the middle, two at the right, the title card, rest and go-home buttons. No missing pictures were reported.
- **Status screen.** The status button of the game menu and F6 open it: the hex-pattern base over the scene, five character rows with their portraits, event cells that show a picture when their variable is not 0 and the placeholder otherwise, a close button at the top right (lights on hover; it and the right button close the screen). The two event cells shown right after the opening scenes come from variables the script sets; whether the original shows the same ones was not compared. Not checked against the original program. See [../runtime.md](../runtime.md#status-screen).
- **Failures.** The note `unsupported: image_load_ex for kind 0x2` appears before the map; the layers are loaded (`plate_base`, `plate` and the `map_chNN_disable` pieces use kind 2 here) and the map looks complete, but what the original does with them is not known.
