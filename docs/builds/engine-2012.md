# Engine of 2012 (特別授業3SLG)

Static comparison of `tjslg.exe` with `kk.exe` (黒の教室, 2014, see [engine-2014-20.md](engine-2014-20.md)), from the Ghidra decompile of both. The program was not run.

| Exe | Game | Size | SHA-256 (first 16) | Script it accepts |
| --- | --- | --- | --- | --- |
| `tjslg.exe` | 特別授業3SLG | 1,475,072 | `39d5b1872d806343` | `BSXScript 2.0` |

It is 32-bit, image base 0x400000, not packed. Like the later programs it takes only its own script version, stored plain or with every byte inverted. (Read)

## Script

The header has no float variables, so fields after 0x20 sit earlier than in 3.x; see [../formats.md](../formats.md). The byte code is that of 3.x: the VM half has the same opcodes, lengths and operand kinds (without 0x106, the float variable), and the engine half takes 0x1D to 0x41 with the same arguments. (Read)

## What differs from 2014

| Part | 2012 |
| --- | --- |
| Named commands (0x37) | The names of 2014 without `達成率`, `get scene`, `set scene`, and without the `open` screens `cg`, `scene` and `strip`. |
| Data tables | `[main window] db name` lists tables that the script and Lua share; the 2014 program has no such key. See below. |
| Lua | Lua 5.2.0 is built in, `boot` is run at start-up, 0x41 runs its string as Lua and `state <name>` opens a Lua screen. The programs of 2014 to 2020 have none of this. |
| Windows | `mesg`, `game` and `info`. There is no `[follow window view]`: `window_show` sets only the window it names. |
| Save files | `common.dat` has 10 switch bytes in a row (12 in `kk.exe`), the data tables and the Lua data; the slots have a shorter info record and system state. See [../saves.md](../saves.md#2012). |

(Read)

## Museum

Four modes instead of five: BGM, CG, scene and bu (no bgv). The other differences are in the data: (Read)

- `cg.dat` has no mode word and no reserved field per CG, and its picture indices are u32.
- `scene.dat` is UTF-8. Several lines can share one place; they are the routes of a scene (see [../runtime.md](../runtime.md#museum)).
- The thumbnails of a page are one picture, `cg_thumb<page>` or `scene_thumb<page>`, with the slots stacked in it. Without it they are made at .15 of the screen size.
- The two click modes of the scene page are areas of the hit table (0x3C and 0x3D), and the `click mode` picture marks the chosen one.
- `museum_base` is a Windows bitmap. The engine takes these next to its own picture format, with 8, 24 or 32 bits a pixel.

## Data tables

`db name` names a brace file with two groups, `common` and `private`. Each entry gives an id and the name of a CSV file: the first line has the table's name and the column names, every other line a row name and its numbers. Common tables belong to `common.dat`, private ones to a save slot; a reset sets the private tables back to the values of the files. (Read)

A 0x37 string that is none of the named commands is an assignment, such as `#a = $#ID_BP[0,'key'] * 10 / 100`:

- The target is a variable (`#name`, `@name`) or a table cell, the operator `=`, `+=`, `-=`, `|=` or `&=`.
- A cell is `$#TABLE[column,row]` (private) or `$@TABLE[column,row]` (common). The table goes by its id or its name, a column or row by its number from 0 or its name, with or without single quotes. One index alone is the row of column 0.
- Cells are doubles. They are rounded down when read, and all arithmetic is on 32-bit integers. A division by zero ends the statement without a store.

(Read) All 626 assignments of the game's script are read.

## Lua

Lua 5.2.0 with its standard library. `boot` of the `embed` archive runs at start-up. These parts of the game are Lua classes, a global table each, in a script of the same name that is loaded when the table is first needed: (Read)

| Part | How it opens |
| --- | --- |
| Training, territory and day result | `state training`, `state territory`, `state day_result` |
| Status screen | the status command, `[status screen] script name` |
| Custom information windows | windows whose name is `*` and three characters (`*cs1`, `*mdt`), shown with `window_show` |

A state screen has the methods `initialize`, `draw`, `update`, `doaction` (a click, cancel or the wheel) and `rebuild`. A slot saved while one is open keeps its name, and loading the slot opens it again. (Read)

## Addresses

| What | Address |
| --- | --- |
| Script loader | 0x4406B0 |
| VM reset | 0x440C00 |
| VM fetch loop | 0x440CB0 |
| Engine step | 0x415010 |
| Named commands (0x37) | 0x416460 |
| Common file: write, read | 0x41AEC0, 0x41B0D0 |
| System object part of `common.dat`: write, read | 0x446360, 0x446800 |
| Slot file: write | 0x41B330 |
| System state of a slot: write | 0x446D60 |
| VM state: write, read | 0x4422F0, 0x4424C0 |
| Run a Lua string | 0x439FF0 |
| cfg start-up reader | 0x443FC0 |
