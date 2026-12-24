# Games

| Game | Release | Script | Status |
| --- | --- | --- | --- |
| [館 ～官能奇譚～ インモラルエディション](games/yakata.md) | 2020 | 3.2 | All archives, pictures and the script read; run check: title, scenes, load and config screens draw (1280x720); 400 clicks run without a stop; the cfg names info window pictures the game does not ship, so, as in the 2020 and 2023 builds, there is no information window |
| [淫獄の放課後](games/ingoku.md) | 2023 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕 |
| [侵蝕](games/shinshoku.md) | 2023 | 3.3 | All archives, pictures and the script read; the reference build for the runtime; original saves load and save byte-exact; title, story, config, save and load, backlog, museum, map with its information window, dress, free-sight screens and the museum's standing picture editor match the original's shots; the character colour adjustment is applied |
| [キョウセイ支配](games/kyouseishihai.md) | 2024 | 3.3 | All archives, pictures and the script read; static check: disc build of the same engine, like 侵蝕 plus a status screen; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕; the status screen opens from its menu button and F6 and draws its layout |
| [淫獄の放課後2](games/ingoku2.md) | 2025 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕 |
| [放課後3 ～狙われた純潔～](games/houkago3.md) | 2016 | 3.1 | All archives, pictures and the script read; static check: script 3.1, extra window with desire gauge keys and a `desire` command; no Lua; play-time block in slots, no label field; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes, load and config screens draw; the school map shows and hovers; keyframe rotation is implemented from the 2023 build (Read: this build has the same turned-picture and keyframe code, see [engine-2014-20](builds/engine-2014-20.md)) |
| [黒の教室](games/kuro-no-kyoushitsu.md) | 2014 | 3.1 | All archives, pictures and the script read; static check: script 3.1, oldest engine of the five (no extra window); no Lua; opcodes as 侵蝕 except 0x41 empty; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes, load and config screens draw, nothing reported missing; a players' common.dat matches the script hash |
| [牝教師4 ～穢された教壇～](games/mekyoushi4.md) | 2014 | 3.1 | All archives, pictures and the script read; static check: script 3.1, same engine group as 黒の教室; no Lua, no extra window; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes, load and config screens draw, nothing reported missing |
| [支配の教壇](games/shihai-no-kyoudan.md) | 2018 | 3.2 | All archives, pictures and the script read; static check: script 3.2, adds liquid, strip and `movie`/`pts`/`pcall` commands; no Lua, no label field in slots; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes, load and config screens draw; the map shows and hovers; nothing reported missing |
| [支配の教壇II](games/shihai-no-kyoudan-2.md) | 2020 | 3.3 | All archives, pictures and the script read; static check: script 3.3, closest to 侵蝕 (loader, VM state with label field); no Lua, no launcher check; see [engine-2014-20](builds/engine-2014-20.md); run check: title, scenes, load and config screens draw; the map shows and hovers; nothing reported missing |
| [隷従の制服](games/reijuu-no-seifuku.md) | 2025 | 3.3 | All archives, pictures and the script read; static check: same engine code as 侵蝕; run check: script runs 3M opcodes without error, title, story, config, load, museum and first map draw like 侵蝕 |
| 学園3 (`gk3ie.exe`) | 2015 | 3.1 | All archives, pictures and the script read (its 2009 `sesys.bsa` is a version 2 archive); run check: title, story, load and config draw; `store flags`, `restore flags` and the hex card button values are implemented; nothing else reported missing |
| 恥辱の制服 (`cs.exe`) | 2015 | 3.1 | All archives, pictures and the script read; run check: title, story, load and config draw; the extra window's gauges (`desire`) are implemented from the program and not compared with the original yet |
| 修羅の痴漢道 (`mros.exe`) | 2016 | 3.1 | All archives, pictures and the script read; run check: title, story, load, config and the route map draw; `実績解除` (achievement unlock) shows its notice and is kept in `common.dat` |
| 三射面談 (`smie.exe`) | 2016 | 3.1 | All archives, pictures and the script read (a version 2 `sesys.bsa`, a composition nested in a composition); run check: title, story, load and config draw; `random bg` is implemented; the plain map phase with `map.dat` is implemented from the program and not compared with the original yet (see [engine-2014-20](builds/engine-2014-20.md)) |
| 屈辱 (`ktjk.exe`) | 2017 | 3.2 | Disc image; all archives, pictures and the script read; run check: title, story, load and config draw, nothing reported missing |
| 屈辱2 (`ktjk2.exe`) | 2019 | 3.2 | Disc image; all archives, pictures and the script read; run check: title, story, load and config draw, nothing reported missing |
| 屈辱3 (`ktjk3.exe`) | 2021 | 3.3 | Disc image (UDF only); all archives, pictures and the script read; run check: title, story, load and config draw, nothing reported missing |
| しりこん☆まじっく (`slie.exe`) | 2021 | 3.3 | Disc image whose long file names are only in its UDF tree; all archives, pictures and the script read; run check: title, story, load, config and the map draw; the cfg names `item0_head` and `item0_foot` window pictures the game does not ship |
| 恥辱の制服2 (`cs2dl.exe`) | 2022 | 3.3 | All archives, pictures and the script read; run check: script runs 3M opcodes without error, title, story, load and config draw, nothing reported missing |
| 特別授業3SLG (`tjslg.exe`) | 2012 | 2.0 | Played from the disc image by an automatic player: title, story, map, choices, the Lua screens (training, territory, day result, status), save and load, up to day 235; the staff roll, scene replay and the museum were started directly. Screens agree with the pictures of the game's manual. Not run next to the original yet, and no ending was reached by play; saves were checked against the program only, as no original save was at hand. See [engine-2012](builds/engine-2012.md) |

"Read" means `bsxx-tool check` opens every archive and decodes every picture and script without errors. A "run check" is `bsxx-tool snap` started from the title and clicked 200 times, plus the load and config screens opened directly; "missing" lists what the runtime reported as unsupported.

Tests that need a game read its `data` folder from `BSXX_GAME`:

```sh
BSXX_GAME=<game>/data cargo test --release -p bsxx-format --test game
```

`BSXX_GAME` may also name a package disc image (`.iso`).
