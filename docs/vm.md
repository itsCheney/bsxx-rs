# Script VM

How the engine runs `bsxx.dat`, as read from the engine of 侵蝕 (2023, see [builds/snskdl-2023.md](builds/snskdl-2023.md)) and checked against how the scripts of 館 and 侵蝕 use it. The code is in `crates/bsxx-vm`.

How sure:

- **Read**: read from the engine program.
- **Scripts**: from how the scripts use it.
- **Run**: our VM runs the scripts this way without errors (headless, no comparison with the original yet).

## Two halves

The engine splits the opcodes in two. The VM half (arithmetic, moves, jumps, calls, choice registration) runs in a loop until it meets an opcode the engine has to carry out: a message, a picture, a sound, a wait, a window, a choice. The engine runs that one opcode and the frame ends; the next frame fetches again. A label mark (0x38) is handed to the engine too, which fetches on in the same frame. (Read)

There is no table of engine functions called by number: the engine opcodes are fixed, 0x1D to 0x41, and are the same set in every game read so far. Menus and other screens are not built in script; the script calls them by name through opcode 0x37 (`system`), for example `title` or `staffroll`. (Read, Scripts)

The engine of 2022 and later builds also runs Lua 5.2: `boot.lua` from `embed.bsa` at start-up, Lua screens through the `state` command, and opcode 0x41. See [engine.md](engine.md). (Read)

## State

| Part | Size | Notes |
| --- | --- | --- |
| Registers | header 0x14 (3 or 4) | Every arithmetic and move instruction writes its result to a register. Conditional jumps test register 0. |
| Stack | header 0x10 slots (1024) | A call pushes the return address and the current label; a return pops them. Opcode 0x0B empties it. |
| `@` variables | header 0x1C | Kept over a reset. |
| `#` variables | header 0x20 | Cleared by a reset. |
| Float variables | header 0x24 | None in the scripts seen; not supported yet. |
| Current label | | Set by every label mark. |
| Choices | | Registered by 0x33, shown by 0x34. |

The entries right after the header (count at header 0x28) are 8 bytes each: a u16 register id, a u16 kind (0x102 `@` variable, 0x103 `#` variable) and a u32 index. They map register ids to variables; the engine looks one up by id when it needs to write a value into the script (only register 1000, the choice value, so far). In 侵蝕 id 1000 is `#` variable 4. (Read)

All values are 32-bit signed integers; arithmetic wraps, comparisons and division are signed. Strings are passed as indices into the string constants (table 1). (Read)

Engine opcodes take their arguments from the stack slots just above the stack pointer: argument 1 is slot `sp + 1`, argument 2 is `sp + 2`, and so on. Scripts fill them with moves to kind 0x104 operands right before the opcode. No engine opcode returns a value. (Read, Scripts)

## Operands

An operand is a u16 kind and a u32 value.

| Kind | Meaning |
| --- | --- |
| 0x100 | Integer in the instruction |
| 0x101 | String constant index in the instruction (moves only) |
| 0x102 | `@` variable |
| 0x103 | `#` variable |
| 0x104 | Stack slot, counted from the stack pointer |
| 0x105 | Register |
| 0x106 | Float variable |

## VM opcodes

Layout of the 18-byte instructions: opcode, a zero byte, u32 result register, operand A (6 bytes), operand B (6 bytes). The 12-byte ones have one operand. (Read)

| Opcode | Length | What it does |
| --- | --- | --- |
| 0x00 | 1 | Reset: clear stack, `#` variables, choices and the message ring; go to label `boot`. Then the engine resets and the script goes on at the label `title` with a transition (see [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds)). |
| 0x01 | 1 | Quit. |
| 0x02 | 1 | Close (another way; not read yet). The pc stays put. |
| 0x03 | 5 | Go to label n. |
| 0x04 | 5 | Go to code offset. |
| 0x05, 0x06 | 5 | Go to code offset if register 0 is non-zero (0x05) or zero (0x06). |
| 0x07, 0x08 | 5 | Remember label n's offset (and whether it was 0x08); cleared when that label's mark is reached. Purpose not known. |
| 0x09 | 5 | Call label n. |
| 0x0A | 1 | Return. |
| 0x0B | 1 | Empty the stack. |
| 0x0C to 0x0F | 18 | A > B, A < B, A >= B, A <= B |
| 0x10, 0x11 | 18 | A != B, A == B |
| 0x12 | 18 | Move B into A (and into the result register). |
| 0x13 to 0x19 | 18 | A or B, and, +, -, *, /, % |
| 0x1A | 12 | Negate |
| 0x1B, 0x1C | 12 | Increment, decrement a variable in place |
| 0x33 | 13 | Register a choice (see below). |
| 0x3A to 0x3C | 18 | xor, shift left, arithmetic shift right |
| 0x3D | 12 | Bitwise not |

## Engine opcodes

Arguments are stack slots in order: `i` integer, `s` string. (Read; counts and argument patterns checked in both scripts.)

| Opcode | Name here | Arguments | What it does |
| --- | --- | --- | --- |
| 0x1D | message | inline | Shows a message: kind, message index, name index, and for kinds 2 and 3 a list of more names. Shows the message window and its followers when hidden. Waits for the player unless messages are being skipped. |
| 0x1E | image_load | s file, i layer kind | Loads a picture into a layer. |
| 0x1F | image_load_ex | s, i, i, i | As 0x1E with two more parameters. |
| 0x20 | layer_swap | i, i | Swaps two layers. |
| 0x21 | image_replace | i layer, s file | Replaces the picture of a layer. |
| 0x22 | layer_show | i layer, i mode | -1 deletes the layer; 0 and 1 set a state byte. |
| 0x23 | layer_action | i layer, i mode, ... | Mode 6: run a named action (`name,number`); mode 7: set a frame; others: a timed action. |
| 0x24 | screen_effect | i kind, i, i | 0 reverse, 1 greyscale, 2 blur, 3 blackout, 4 afterimage. |
| 0x25 | cg_seen | s | Marks a picture as seen in `cg.dat`. Loading a picture into a layer marks it too (see [runtime.md](runtime.md#museum)). |
| 0x26 | window_show | i window, i on | Windows 0 to 3 are `mesg`, `game`, `info`, `extr`. The windows `[follow window view]` lists for the one named are set too. |
| 0x27 | commit | i transition, i time | Shows what the layer opcodes set up, with a transition over time × 100 ms. |
| 0x28 | commit_rule | i, i, s rule | As 0x27 with a rule picture. |
| 0x29 | action_stop | i layer | Stops a layer's actions (negative: all). |
| 0x2A | view | i mode, i time, i, i | Moves the view. |
| 0x2B | flash | i r, i g, i b, i count | Flashes the screen. |
| 0x2C | bgm_play | i fade, s file | Fade in 0.1 s units. A leading `*` on the name plays it once. |
| 0x2D | bgm_stop | i fade | |
| 0x2E | loop_se_start | s | Loops a sound effect until stopped; nothing happens if it already loops. |
| 0x2F | loop_se_stop | s, or negative for all | |
| 0x30 | loop_voice_start | s | Loops a background voice until stopped. |
| 0x31 | loop_voice_stop | s, or negative for all | |
| 0x32 | sound_play | s, i repeat | The one-shot sound effect. Repeat 0 plays once, n plays n more times, negative loops. Skipped while skipping. |
| 0x34 | select | inline u32 | Shows the registered choices and waits. |
| 0x35 | wait | i mode, i time | Mode 0 and 1: time × 100 ms; 2: until effects end; 3 and up: until something else ends it. |
| 0x36 | scene_mark | inline label | Marks a scene as seen in `scene.dat`; the operand is an index into the label table; a negative operand ends a scene replay (see [runtime.md](runtime.md)). |
| 0x37 | system | s command | Runs a named engine command: `title`, `staffroll`, `custom map`, `auto save` and others, some with arguments in the text. |
| 0x38 | label | inline label | The code reached a label. |
| 0x39 | image_change | i layer, s file, i kind, i, i | General layer setup (侵蝕 and later). |
| 0x3E | preload_voice | inline list of strings | Skipped while skipping. |
| 0x3F | attach | i layer, s | |
| 0x40 | system2 | s | Another named command; not read yet. |
| 0x41 | lua | s | Runs the string as Lua code. |

Message voices start from the message opcode (0x1D), not from a sound opcode. No sound opcode waits or leaves a value on the stack.

## Choices

0x33 registers a choice: its number, a target, and the message index of its text (third operand). Argument 1 says what the target is: a label (0 and up), the value in argument 2 (-1), or the target as given (-2). 0x34 then shows the list. A picked choice whose argument 1 is a label jumps there. Otherwise (argument 1 negative) its target value is written into the variable that the script's header table lists for register 1000, and the script goes on; a script without that entry drops the value. The pick is also counted in a byte per choice that stops at 255. (Read)

## Not known yet

- What a few `system` commands do (`sync`, `color adjustment`, the scene table); see [engine.md](engine.md) for the list.
- Float variables and how they turn into integers.
