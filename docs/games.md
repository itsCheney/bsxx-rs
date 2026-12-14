# Games

| Game | Release | Script | Status |
| --- | --- | --- | --- |
| [館 ～官能奇譚～ インモラルエディション](games/yakata.md) | 2020 | 3.2 | All archives, pictures and the script read; run check (headless, 200 clicks from the title): scenes, title and load screen draw (1280x720); missing: config screen, `op`, `set scene`, `達成率`, `image_load_ex` kind 3 |
| [淫獄の放課後](games/ingoku.md) | 2023 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕 |
| [侵蝕](games/shinshoku.md) | 2023 | 3.3 | All archives, pictures and the script read |
| [キョウセイ支配](games/kyouseishihai.md) | 2024 | 3.3 | All archives, pictures and the script read; static check: disc build of the same engine, like 侵蝕 plus a status screen; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕; the status screen opens from its menu button and F6 and draws its layout |
| [淫獄の放課後2](games/ingoku2.md) | 2025 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕 |
| [放課後3 ～狙われた純潔～](games/houkago3.md) | 2016 | 3.1 | All archives, pictures and the script read; static check: script 3.1, extra window with desire gauge keys and a `desire` command; no Lua; play-time block in slots, no label field; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes and load screen draw, reaches the school map; missing: config screen, `auto save`, map buttons in the older `value, n` form, keyframe rotation, `image_load_ex` kind 2 |
| [黒の教室](games/kuro-no-kyoushitsu.md) | 2014 | 3.1 | All archives, pictures and the script read; static check: script 3.1, oldest engine of the five (no extra window); no Lua; opcodes as 侵蝕 except 0x41 empty; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes and load screen draw; missing: config screen, `達成率`, `image_load_ex` kinds 2 and 3; a players' common.dat matches the script hash |
| [牝教師4 ～穢された教壇～](games/mekyoushi4.md) | 2014 | 3.1 | All archives, pictures and the script read; static check: script 3.1, same engine group as 黒の教室; no Lua, no extra window; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes and load screen draw; missing: config screen, `image_load_ex` kinds 2 and 3 |
| [支配の教壇](games/shihai-no-kyoudan.md) | 2018 | 3.2 | All archives, pictures and the script read; static check: script 3.2, adds liquid, strip and `movie`/`pts`/`pcall` commands; no Lua, no label field in slots; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes and load screen draw, reaches the map; missing: config screen, map buttons in the older `value, n` form (no icons on the map) |
| [支配の教壇II](games/shihai-no-kyoudan-2.md) | 2020 | 3.3 | All archives, pictures and the script read; static check: script 3.3, closest to 侵蝕 (loader, VM state with label field); no Lua, no launcher check; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes, load and config screens draw, reaches the map; missing: map buttons in the older `value, n` form (no icons on the map) |
| [隷従の制服](games/reijuu-no-seifuku.md) | 2025 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕, needs keyframe rotation; run check: script runs 3M opcodes without error, title, story, config, load and museum draw like 侵蝕; first map shows a stray street picture in its top 150 px |

"Read" means `bsxx-tool check` opens every archive and decodes every picture and script without errors. A "run check" is `bsxx-tool snap` started from the title and clicked 200 times, plus the load and config screens opened directly; "missing" lists what the runtime reported as unsupported. The six titles of 2014 to 2020 also hit a `reset` opcode the runtime does not run yet.

Tests that need a game read its `data` folder from `BSXX_GAME`:

```sh
BSXX_GAME=<game>/data cargo test --release -p bsxx-format --test game
```

`BSXX_GAME` may also name a package disc image (`.iso`).
