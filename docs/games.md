# Games

| Game | Release | Script | Status |
| --- | --- | --- | --- |
| [館 ～官能奇譚～ インモラルエディション](games/yakata.md) | 2020 | 3.2 | All archives, pictures and the script read |
| [淫獄の放課後](games/ingoku.md) | 2023 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕 |
| [侵蝕](games/shinshoku.md) | 2023 | 3.3 | All archives, pictures and the script read |
| [キョウセイ支配](games/kyouseishihai.md) | 2024 | 3.3 | All archives, pictures and the script read; static check: disc build of the same engine, like 侵蝕 plus a status screen; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕; the status screen is missing |
| [淫獄の放課後2](games/ingoku2.md) | 2025 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕 |
| [放課後3 ～狙われた純潔～](games/houkago3.md) | 2016 | 3.1 | All archives, pictures and the script read; static check: script 3.1, extra window with desire gauge keys and a `desire` command; no Lua; play-time block in slots, no label field; see [engine-2014-20](builds/engine-2014-20.md) |
| [黒の教室](games/kuro-no-kyoushitsu.md) | 2014 | 3.1 | All archives, pictures and the script read; static check: script 3.1, oldest engine of the five (no extra window); no Lua; opcodes as 侵蝕 except 0x41 empty; see [engine-2014-20](builds/engine-2014-20.md) |
| [牝教師4 ～穢された教壇～](games/mekyoushi4.md) | 2014 | 3.1 | All archives, pictures and the script read; static check: script 3.1, same engine group as 黒の教室; no Lua, no extra window; see [engine-2014-20](builds/engine-2014-20.md) |
| [支配の教壇](games/shihai-no-kyoudan.md) | 2018 | 3.2 | All archives, pictures and the script read; static check: script 3.2, adds liquid, strip and `movie`/`pts`/`pcall` commands; no Lua, no label field in slots; see [engine-2014-20](builds/engine-2014-20.md) |
| [支配の教壇II](games/shihai-no-kyoudan-2.md) | 2020 | 3.3 | All archives, pictures and the script read; static check: script 3.3, closest to 侵蝕 (loader, VM state with label field); no Lua, no launcher check; see [engine-2014-20](builds/engine-2014-20.md) |
| [隷従の制服](games/reijuu-no-seifuku.md) | 2025 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕, needs keyframe rotation; run check: script runs 3M opcodes without error, title, story, config, load and museum draw like 侵蝕; first map shows a stray street picture in its top 150 px |

"Read" means `bsxx-tool check` opens every archive and decodes every picture and script without errors. Nothing runs yet.

Tests that need a game read its `data` folder from `BSXX_GAME`:

```sh
BSXX_GAME=<game>/data cargo test --release -p bsxx-format --test game
```

`BSXX_GAME` may also name a package disc image (`.iso`).
