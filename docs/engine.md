# Engine and games

What every BSXX game shares, and what changes between them. Read from the engine programs of eleven titles, 2012 to 2025 (see [games.md](games.md)).

## One engine, three generations

The games do not add their own commands. The script opcodes are the same in every title, and the named commands that scripts call through opcode 0x37 (`system`) are the same within each generation of the engine:

| Generation | Titles | Named commands |
| --- | --- | --- |
| 2012 | 特別授業3SLG | The names below without `達成率`, `get scene` and `set scene`, and without the `open` screens `cg`, `scene` and `strip`; Lua is built in (see [builds/engine-2012.md](builds/engine-2012.md)) |
| 2014 to 2016 | 黒の教室, 牝教師4, 放課後3 | 22 names: `auto save`, `custom map`, `title`, `staffroll`, `map`, `op`, `forced LayerAction`, `ActionType`, `is animeted`, `sync`, `state`, `open` (screens: `save`, `load`, `config`, `backlog` or `log`, `status`, `dress`, `freesight`, `cg`, `scene`, `strip`), `random`, `random bg`, `store flags`, `restore flags`, `get scene`, `set scene`, `color adjustment`, `pan`, `実績解除`, `達成率` |
| 2016 (放課後3) | 放課後3 | The 22 above plus `desire` (updates the extra window's gauge; Read in the decompile, see [builds/engine-2014-20.md](builds/engine-2014-20.md)) |
| 2018 | 支配の教壇 | The 22 above plus `finish custom anime`, `movie`, `pts`, `pcall`, `set levelmeter` (27) |
| 2020 | 支配の教壇II (館's program is protected and was not read) | 29: the 27 above plus `get object count`, `clear object` |
| 2022 to 2025 | 淫獄の放課後, 侵蝕, キョウセイ支配, 淫獄の放課後2, 隷従の制服 | The same 29 as 2020; no name is added from 2022 on |

(Read: the named-command function of each program, by its strings and decompile; see [builds/engine-2014-20.md](builds/engine-2014-20.md) for how each row was checked.)

See [builds/engine-2014-20.md](builds/engine-2014-20.md) for the static comparison of the 2014 to 2020 programs with 侵蝕.

## Screens are engine screens, set up by data

The title, map, save and load, config, backlog, gallery (museum), status, dress and free-sight screens, the game menu and the message, choice and information windows are classes of the engine, not of a game. Each game sets them up with data:

- `bsxx.cfg` (Shift-JIS, INI-style sections such as `[title phase]`, `[config screen]`, `[custom map phase]`): picture names, button positions, fonts, which variables receive a screen's result.
- Layout files in `define.bsa` for a few screens (extended config, museum voice and picture screens, status), in a brace-delimited text format with `;` comments.
- Animation files (`eyecatch*.txt`), keyframes in an XML-like format.

So a game needs no code of its own here: the work is to port each engine screen once, reading its setup from the game's files. (Read; layouts seen in 侵蝕's files.)

## Lua (2012, and 2022 and later)

The engine of 2012 and the newer one run Lua 5.2. At start-up it runs `boot.lua` from `embed.bsa`. Lua can read and write script variables, call labels, keep its own saved tables, unlock achievements, and draw custom screens: the `state <name>` command opens a screen whose logic is the Lua class `name`, and opcode 0x41 runs a line of Lua. Lua scripts ship with each game in `embed*` archives, so they are game data too. 侵蝕 ships only `boot.lua` and opens no Lua screen. (Read, Files)

## What this means for the port

- One shared engine, no per-game modules unless a later title proves otherwise.
- An engine profile per generation (and per build where the programs differ), chosen from the program's hash, as with silky-rs. Commands a build lacks are reported, never run.
- No game constants in code: screen positions, names and variables come from `bsxx.cfg` and the layout files.
- A Lua 5.2 interpreter for the generations that have one, with the engine functions listed in the address page of the build.
