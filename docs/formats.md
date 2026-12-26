# File formats

What `bsxx-format` reads. "How sure" says where each part comes from:

- **Game**: checked on a game's files with `bsxx-tool check`.
- **Exe**: read from the engine program.
- **Public**: taken from public tools (see [THIRD_PARTY.md](../THIRD_PARTY.md)), not yet checked.

## BSAr archives (`bsa.rs`)

| Part | How sure |
| --- | --- |
| Header, version 3, folder tree with `>` and `<` entries | Game (館) |
| Version 2 | Game (学園3, 三射面談, しりこん☆まじっく: `sesys.bsa`) |
| Version 1 | Public |
| Shift-JIS names | Public (館 uses ASCII names only) |

The header is 16 bytes: `BSAr`, u16 `0x63`, u16 version at 8, u16 entry count at 0xA, u32 index offset at 0xC. Version 1 and 2 entries are 0x28 bytes (the 2023 exe's version 2 index class is the base of its version 1 class; 三射面談 ships a version 2 `sesys.bsa`) (0x20-byte name, u32 offset, u32 size). Version 3 uses 12-byte entries (u32 name offset into the name block after the index, u32 offset, u32 size). A name starting with `>` opens a folder; `<` closes it.

## BSS-Graphics and BSS-Composition (`bsg.rs`)

| Part | How sure |
| --- | --- |
| Header fields; BGRA with run-length or LZ, BGR and 8-bit with run-length | Game (館) |
| 8-bit with LZ or uncompressed | Game (牝教師4, 黒の教室) |
| BGR with LZ, uncompressed BGRA | Game (放課後3, 淫獄の放課後) |
| Uncompressed BGR | Public |
| Palette as 256 BGRA entries, drawn opaque | Public |
| 8-bit with palette offset 0: no palette, drawn as grey | Game (支配の教壇, `_hit` button masks) |
| Composition frame list | Game (館, one or two frames) |
| Composition with only its header: no frames | Game (淫獄の放課後2) |
| Composition as a frame of a composition: a child at the origin, its frames drawn in place | Exe (2023) and game (三射面談) |
| Composition header fields 0x12 to 0x1F | Not known |

Header fields are listed at the top of `bsg.rs`. Rows are bottom-up. Compressed pictures pack each channel on its own: run-length (signed count bytes), or LZ with a control byte followed by a delta pass. The x and y offsets place the picture on its canvas. The engine also reads plain Windows bitmaps of 8, 24 or 32 bits a pixel (Read in the 2012 program; TJSLG has one).

## BSXScript 2.0 and 3.x (`script.rs`)

| Part | How sure |
| --- | --- |
| Signature `BSXScript 3.0` to `3.3` | Game for 3.1 to 3.3 (see [games.md](games.md)); 3.0 public |
| Code offset and size, the seven header tables and what they hold | Game (3.1 to 3.3, same layout) |
| Label table and the 0x38 marks that place each label | Game (3.1 to 3.3) |
| Instruction lengths | Game (3.1 to 3.3): every script walks with no gap, same lengths in all three |
| Header sizes (stack, registers, variables, choice and message arrays), label names, inverted files | Exe (3.3) |
| Entries after the header (count at 0x28) | Register aliases: u16 id, u16 kind, u32 index; kind 0x103 is a `#` variable (ids 0, 1, 2, 10, 1000, 100 to 104 seen in two games, mapped to `#` variables 0 to 9). The engine reads ids 0 and 1 for the info record of a save slot. Other kinds not known |
| Operands and opcodes | Exe, see [vm.md](vm.md) |
| Version 3.0 | Public |
| Version 2.0: header fields, tables and entries | Exe (2012, see [builds/engine-2012.md](builds/engine-2012.md)) and the header of the script of 特別授業3SLG, whose tables add up to the file size |

The script is one file, `bsxx.dat`, next to the archives. The engine accepts only its own script version, and also a file with every byte inverted. Header fields are listed at the top of `script.rs`. Each header table is (list offset, list size, block offset, block size):

| Table | Holds |
| --- | --- |
| 0 | Labels: 8-byte entries, code offset and name offset |
| 1 | String constants: file names, call text |
| 2 | Names of `@` variables |
| 3 | Names of `#` variables |
| 4 | Names of float variables (empty in every game checked) |
| 5 | Character names |
| 6 | Messages |

The u32 at 0x18 is the number of choice flags and the u32 at 0x34 the number of messages (one read flag each); both size arrays in the [save files](saves.md). The u32 fields at 0x1C, 0x20 and 0x24 are the entry counts of tables 2, 3 and 4. Strings are zero-terminated UTF-16LE; a table's list holds u32 offsets, in UTF-16 units, into its block. The engine ignores the block size (Read), so a size past the end of the file is cut to the data. The message instruction (0x1D) carries a kind byte, a message index and, for kinds 1 to 3, a name index.

Version 2.0 has no float variables, so the count at 0x24 and table 4 are not in its header and later fields sit earlier: entry count at 0x24, code at 0x28, message count at 0x30, tables 0 to 3, 5 and 6 from 0x34, entries from 0x94. The byte code is the same. (Read)

Opcodes are described in [vm.md](vm.md).

## Disc images (`iso.rs`)

| Part | How sure |
| --- | --- |
| ISO 9660 tree, Joliet names preferred, primary volume otherwise | Game (キョウセイ支配) |
| UDF tree (anchor at sector 256, partition and logical volume descriptors, file set, file entries, short, long and embedded data, 8-bit and UCS-2 names), used when there is no Joliet volume and the volume recognition sequence has NSR02 or NSR03 | Public |
| Files in several extents | Public |
| Images of whole raw sectors: 2352 bytes each, or 2448 with subchannel data, mode 1 or 2 (an `.mdf`, some `.iso` files) | Public |
| Interleaved files | Not read (error) |
| UDF metadata and virtual partitions | Not read (error) |

Order of preference: Joliet, then UDF, then the primary volume. Package discs carry an ISO 9660 tree with 8.3 names next to a UDF tree with the long names the engine looks up, so UDF has to win over the primary volume. Some discs are UDF only. The whole tree is read when the image opens; file data is read on demand, in place. `game.rs` puts a folder and an image behind one interface and finds the game folder, the one holding `bsxx.dat`.

## map.dat (`mapdat.rs`)

The data of the plain map phase of the 2015 and 2016 programs (`smie.exe` names it `[map phase] outsource`). Read from the program's reader; no file of it was on hand, so the reader is tested on files built in code. All numbers are little endian. A count is one byte read as signed, so a count over 127 is refused. A string is zero ended Shift-JIS, 255 bytes at most.

| Part | Content |
|---|---|
| Signature | 16 bytes: `BSX MAP INFO r3` and a zero |
| Time variable | string, the script variable that holds the time of day (`#time`) |
| Time zones | count, then `i32` each: the values the time variable may have; a value not in the list stops the phase |
| Picture names | count, then a string each; the name `null` is a blank 1 by 1 picture; numbers that point here are 1 based; a number past the list fails the phase's begin (Read) |
| Places | count, then per place: `u8` (not read by the engine), `i16` x, `i16` y, count, then two `i32` per entry. The entries are rows: the row for `n` characters has `n` offsets, so icon `k` of `n` uses entry `n(n-1)/2 + k` |
| Characters | count, then per character: string (progress variable), string (gone variable), count of stages, then per stage `i32` threshold, count `k`, and `k` pairs of bytes (place number, picture number; both 1 based, 0 for none), one pair per time zone |
| Result variables | count, then a string each; they are set to -1 when the phase begins and the first gets the number of the chosen character |

Where a character stands: skipped when a variable is unknown or the gone variable is not 0; else the first stage whose threshold is above the progress value is found (none: the character is not on the map, so the last stage only ends the story) and the stage before it is used, or the first stage when the first one is found. The pair at the index of the current time zone gives the place and the icon.

## Other files

Sound is Ogg Vorbis, stored uncompressed inside the archives (the engine reads the bytes straight from the file at the entry's offset) or loose in a folder, and is looked up by name before the first dot. See [sound.md](sound.md). The text files below are not read yet; this is what all eleven games in [games.md](games.md) hold. The per-user `bsxx.ini` the engine writes is a binary settings file, covered with the saves.

## Text files

| Part | How sure |
| --- | --- |
| `bsxx.cfg` layout, sections, value forms | Game (all eleven); read by `bsxx_format::cfg`, all eleven parse |
| Layout files, lists, `.db` | Game (all eleven); read by `bsxx_format::layout`, all 47 files parse |
| Animation files | Game (all eleven); read by `bsxx_format::anime`, all 95 files parse |
| `.link` files | Game (all eleven); read by `bsxx_format::link` |
| Keyframe tags and the lenient parse (stops at the first error, case-free names) | Read (the runtime uses it) |
| How keyframes are tweened | Read (in the runtime, see [runtime.md](runtime.md)) |
| `bsxx.cfg` reader rules: names compared exactly (case counts), a key given twice keeps its last value, a section named twice continues the first, lines before the first section are skipped | Read (2023 build, [builds/snskdl-2023.md](builds/snskdl-2023.md)); the 2016 and 2020 builds use the same `CFG` class, their reader was not compared line by line |
| Layout string escapes (none: the text is kept as written), first of equal keys found | Read (2023 build, same table) |

### `bsxx.cfg`

Loose next to `bsxx.dat`. Shift-JIS, CRLF, INI style: `[section]` lines, then `key = value`. Keys hold spaces (`line length`, `quick save`); keys and values are padded with tabs. `;` starts a comment, also after a value. Names are compared exactly, case included; a key given twice keeps its last value; a section named twice continues the first (Read). The 2023 reader also stops reading the rest of the file at a line it cannot take (a line with no `=`, a key with an empty value, a `[` line with no name); the runtime skips such a line and goes on. Every game has the same 30 sections (`[main window]`, `[default font]`, `[message window]`, `[select window]`, `[system button]`, `[title phase]`, `[config screen]`, `[museum phase - cg]` and so on); some add `[map phase]`, `[extra window]`, `[pcall parameter]`, `[detailed sound setting]`, `[detailed effect setting]`. No section repeats. A key repeats only in `[bu color adjustment]` (five games, one or two keys each), sometimes with a different value.

Value forms seen:

- Integers, also as small sums: `182+68*9`, `25*3`, `116+28*0`.
- Floats with no leading zero: `.125`.
- Comma lists, items may be sums: `btn_voice, 4, 88, 122, game`; `196, 38, 632, 25*3`. The lines of `[system button]` are divided at any run of commas, spaces and tabs, so a missing comma does no harm; a line that does not give exactly five items, the last at least four letters long, makes no button (Read).
- Picture and db names; `printf` patterns (`cg_thumb%d_%d`).
- Regular expressions, and a pattern with its replacement after a comma: `(bg[0-9]{5})a([a-z]),$1b$2`.
- Script variable names: `#loveero_meter.delta`, comma lists of them.
- Colour values marked `*0x` or `&0x` (`[bu color adjustment]`).
- Text with `$0` and `\n` kept literally in the file (`prohibited` of `[default font]`).

### Layouts, lists and `.db` files

In `define.bsa`: `museum_buex_layout`, `bgv_layout` (all games), `system_config_ex.layout` (2020 on), `status_layout`, `bgm_select`, `scene_name.db`, `chart.db`. UTF-8 without BOM, CRLF. A small brace format:

- A file is one value, normally an object `{ ... }`.
- Object members are `key: value`; keys are bare names or quoted strings (`"L00_001_01": "..."` in `scene_name.db`).
- Arrays `[ ... ]`. Commas are optional between members and items: array rows on their own lines have none, `pos:[424, 5]` has one.
- Strings are in `"` or `'`. The text between the quotes is kept as written: a backslash only stops the next character (or the four after `\u`) from ending the string, and nothing is turned into another character (Read). The 2023 reader also takes `true`, `false`, `null`, `/` and `%`, and `+` joins two strings; no file uses these.
- When a key is given twice in one object, the first is the one found (Read).
- Values: quoted strings, integers, floats (`.5`, `0.094`), negative numbers, and sums with `+ - * ( )` (`1024-(80+128)`). No bare words as values.
- `;` starts a comment to the end of the line.

`scene_name.db` is an object of `"label name": "display name"` members, one per script label that starts a named scene (286 in 侵蝕, `L01_003`: `無敵の掌握能力`; keys end in `_EV` for some). The key is the whole label name, compared exactly. A save slot's caption `【name】より` comes from it ([saves.md](saves.md), [runtime.md](runtime.md#scene-caption)). `bsxx_format::layout::SceneNames` reads it. The cfg key `[main window] scene name db = scene_name` names it without the extension.

<a id="chart-db"></a>`chart.db` (館; `[main window] chart db = chart`) is `{ page: [ ... ] }`. A page is `{ block: [...] line: [...] }`. A block is `{ id:0x0100NN00, pos:[x, y], label:"L00_001", property:{ "thumb": ... } }`: a scene of the script (`label`), its place on the page, and the pictures of its thumbnail (one name, or a list; a picture may carry `,x` after its name). A line is `{ id:0x0200NN00, source:{ id, pos }, destination:{ id, pos } }`: the `id` of an end is the block id with a connector number in the low byte. 館 has 8 pages, 222 blocks and 247 lines. `bsxx_format::chart::Chart` reads it. In a slot the chart state is the last item (current page, current id, the number of blocks, then per page one byte per block and one per line, holding the current bit only). `common.dat` has the same table without the page and id, holding the seen bit (Read in the engine). The runtime reads and writes both.

`bgm_select` is `{ set: [ ["bgm07", "bgm13"] ... ] }`: one row per music room entry, one name per mode.

### Animation files

`eyecatch*.txt` and a few others (`A-H-E.txt`, `deal.txt`, `turn.txt`) in `define.bsa`. UTF-8, XML-like, one `<layer>` per file holding `<frame/>` keyframes:

| Element | Attributes seen |
| --- | --- |
| `layer` | `fps` (`29.97`, `60`), `begin`, `end`, `continue="true"`, `anchor="x y"`, `surface="a b"` |
| `frame` | `no` (may be fractional, `4.5`), `pos="x y"` (may be fractional), `delta_pos="x y"`, `opacity` (0 to 100), `scale`, `x_angle` |

A frame sets only the attributes it names. The runtime also knows `takeover`, `layerIncremental` on `layer` and `y_angle`, `z_angle`, `view` (four numbers), `layer` on `frame`; the shipped files do not use them (Read).

### `.link` files

In the picture archives, next to the pictures (`b/f/link/bu05f0061b.link`). The whole file is one picture name and CRLF: the picture to use in place of this one.

