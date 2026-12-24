# Save files

The original engine keeps its saves in a folder per game: one `common.dat` for the state shared by all slots, and one file per slot. `bsxx_format::save` reads and writes both, byte for byte, and `bsxx-tool save` prints them.

How each statement was checked: **Read** means read from the program's code, **Files** means checked on real save files. Where neither is marked, it is a plain description. Addresses for the 侵蝕 build are in [builds/snskdl-2023.md](builds/snskdl-2023.md).

Real files seen: `common.dat` from 侵蝕 and キョウセイ支配 (2022 engine) and from 放課後3 (2016 engine), and four slot files from 侵蝕 (a manual slot 1, 2 and 3 and a quick save, all 2022 engine). The slot parts below are marked **Files** where those four showed them, **Read** otherwise.

## Where saves live

The game does not work out its data folder itself. It reads the string value `DataPath` from `HKCU\Software\Bishop\<title>` (the title is the game's name, for example `侵蝕　DL版` with a full-width space) and adds a `\` if it is missing. When the key is missing the folder is the current directory. (Read) Files: with no `DataPath` value (as when the game is run under Wine and no launcher has written the key), the game wrote `save\` in the game folder.

The launcher, which has to start the game (the game refuses to run otherwise), creates the key and sets `DataPath` to `%LOCALAPPDATA%\BISHOP\<GAME>\`, where `<GAME>` is a short id such as `SNSK` for 侵蝕. So the usual place is `%LOCALAPPDATA%\BISHOP\<GAME>\save\`. (Read for the launcher of 淫獄の放課後; the `SNSK` name is from the player's readme.)

The game creates `save\` at start-up. If that fails, it tells the player that nothing will be saved.

| File | What |
| --- | --- |
| `save\common.dat` | Shared state. One file. |
| `save\no%03d` | One slot per file, no extension. Thumbnail and text are inside. |
| `save\buex_ds%02d.dat` | One stored arrangement of the museum's bu mode (the data store screen). See [below](#data-store-files). |

Slot numbers (Files): the manual slot n is the file `no%03d` with n starting at 1, so `no001` is the first slot on the data screen. The quick save is `no-01` (slot -1). The auto save is slot 0 (`no000`, the top-left cell of the data screen). The game writes it every time the custom map phase begins; the runtime does the same. Files: 侵蝕 wrote `no000` on entering the first day map, and a manual save on the map (`no005`) holds UI mode 9 and the map's button objects (kind 0xA0, two-frame icons with their positions), which the reader decodes like any other layer. Files are rewritten in place, with no backup. (Read)

## The header hash

Every save file starts with 32 ASCII bytes, lowercase hex, no terminator: the MD5 of the code section of `bsxx.dat`, taken from the code offset and size in the script header (see [formats.md](formats.md)). Files, on all three games; the MD5 of the whole script is not it. The text tables are not covered, so a save only fails to match when the code changed.

The engine hashes the file as it sits on disk. A script stored inverted is hashed inverted; `Script::save_hash` does the same. (Read; no inverted script with a save has been seen.)

Nothing else in a save is checksummed, signed, compressed or encrypted, and there is no length or footer.

## What the loader does on a mismatch

All Read, same in the three engines:

- `common.dat`: if the hash differs, nothing is loaded and the defaults stay, with no message. The next save overwrites the file with the new hash. A read error or a count that does not match the script in a later part also stops quietly, keeping what was already applied.
- Slot: a wrong hash is silently ignored. A later read error shows a "the save data may be damaged, restart the game" box.
- Slot list: a slot with a wrong hash or no file shows as empty.

The writer refuses to save while a picture is still loading.

## common.dat

All numbers little endian. Several arrays have no length in the file, so a reader needs a layout from outside (`CommonLayout`): the option type count (item 15), the voice character count (31), the window count (33), and whether the two optional blocks (18, 19) are present. Items 1 to 17 and 20 to 35 were **Files** on the three real files; the walk ends exactly at the end of each. The meanings are mostly **Read**.

| # | Size | Field |
| --- | --- | --- |
| 1 | 32 | Hash |
| 2 | u32 | Last data slot used (the page is this divided by the slots per page). 80 and 7 in the files |
| 3 | u32 | Slot screen sort mode, 0 to 3 |
| 4 | u32 | Full screen mode, 0 or 1 (set when the window goes to full screen or back, and read at start to open the window that way) |
| 5 | u8 | Not known |
| 6 | u32 | Screen change effects (wipe) switch, 1 in the files |
| 7 | u32 | "Liquid" level, cycles from 0 to a maximum set in the game's config. 2 in the 2022 files, 0x7FFFFFFF in 放課後3 |
| 8, 9 | f32, f32 | Message speed and auto speed, as the config screen keeps them (`1 - slider`; 0.5 is the default, 0 is instant). 0 and 0 in 放課後3: the slider at its far end, and 0 is the instant setting in the old builds too (Read, see below) |
| 10 | u32 | Message window background colour, ARGB |
| 11 | u32 | Layer action mask, one bit per action kind, 0xFFFFFFFF = all on |
| 12 | u32 | Effect switches (blink, parts animation, cut-in, steam, hair, ahe, jerk, bits of the config screen); bit 31 is the master switch that gates the others. 0x80001DFF in the 2022 files |
| 13 | 4 x u8 | Auto mode on, cease skip (stop skip at choices), skip unread, voice mode (0 to 3). One 侵蝕 file has skip unread on |
| 14 | u32 | BGM selector of the config screen: 0 normal, 1 the alternative set (Read) |
| 15 | N x u8 | One byte per select-window type. No length; N = 2 in the files |
| 16 | u32 | Number of costume tables (one per character), 5 in the files |
| 17 | per table: u32 n, n x u8 | Per costume table, the "costume seen ever" byte of each element (one element per costume number, element 0 is the all-costumes entry) |
| 18 | optional | The cells of the common data tables (see [builds/engine-2012.md](builds/engine-2012.md#data-tables)): u32 table count; per table u32 columns, u32 rows, then the cells as f64, column by column. The loader stops when a size is not that of the table. Always there in 2012; never seen in a file (Read) |
| 19 | optional | "Unlock" list: u32 count; per entry u32 length, name bytes, u32 value. Present only when the achievement database loaded (`[main window] achievement db` names a file that loads); otherwise nothing is read or written. One entry per top-level entry of the database, in file order, locked ones too (value 0, unlocked 1). The name is the entry key, the id of `実績解除 IDnn` (`ID01`), not the display name. On load every entry is first locked, then the saved entries apply in order: only value 1 unlocks, unknown ids are skipped, a repeated id is last wins; a name is cut to 0x103 bytes. Read in all builds; never seen in a file |
| 20 | u32 + bytes | Choice flags, one byte per choice: how many times it was picked, saturating at 255 (script header 0x18) |
| 21 | u32 + bytes | Read flags, one byte per message (header 0x34); 1 = read |
| 22 | u32 + i32s | The `@` variables (header 0x1C); `[-1]` in the files |
| 23 | u32 + bytes | One byte per `cg.dat` entry, first byte of each entry = seen |
| 24 | u32 + bytes | One byte per `scene.dat` entry, same idea |
| 25 | u32 + bytes | Lua table text from the game's `StoreCommonData`; 2012 and 2022 engines only. `{}` in the files |
| 26 | f32 | Master volume, 0 to 1 (Read: the reader passes it to the master setter, which clamps it) |
| 27 | 2 x f32 | BGM volume, attenuated BGM volume |
| 28 | 2 x f32 | SE volume, BGS volume |
| 29 | 2 x f32 | Voice volume, BGV volume |
| 30 | i32 | Voice manager field, -1 in the files, not known |
| 31 | M x (4 bytes, f32, f32) | Per character voice map: key is two UTF-16 characters (`01` to `05`, the value of a `voiceNN` key of `[config screen]`), then the character's voice volume and its background voice volume. No count; M = 5 in the files, in key order |
| 32 | 2 x f32 | Voice manager fields, 1.0 and 1.0, not known |
| 33 | W x u8 | One byte per registered window: its hold switch, 1 at first (Read; see [runtime.md](runtime.md#windows-and-text)). W = 3 in the files |
| 34 | u32 E, E x (u32 s, s x 12 bytes) | Museum lists. E = 10, all empty in the files. Item: three u32 (page and position of a scene in the scene list, and a third word, 0 for a plain add; it is added to the scene's first label number when the scene is played, so it is a start offset). The scene playlists are kept here: the overlay has ten page buttons and each is one list of its own, with no size limit (Read) |
| 35 | u32 N, then bytes | Flag table: the scene chart of 館. N is the number of blocks of the chart (0 in the files of games without one). Then per page one byte per block and one per line, holding the seen bit (Read in the engine; the crate keeps the bytes raw) |

The file ends after item 35.

The volume items (27 to 29) are copied to and from the voice manager's fields as plain floats by the writer and reader (Read, in all builds that have them); the files hold the `[default volume]` values until the player changes them, so the scale is the config screen's 0 to 1. The master volume is item 26, read and written right after the settings block (Read, in all builds); the engine's own start value is 1.0. See [open guesses](guesses.md).

### What the runtime does with the settings

`load_common` applies these to `Options`, `save_common` writes the live values back, and an unchanged file round trips byte for byte (a flag word such as 7 for the wipe switch keeps its value while the setting stays on). Items 4 to 14 and the volumes and the voice map are applied for every layout.

| Field | Stored in | Runtime |
| --- | --- | --- |
| Full screen | item 4 | `Options::full_screen`, read by `Session::fullscreen()` at start |
| Screen change effects | item 6 | `Options::wipe` |
| Message speed, auto speed | items 8, 9 | `Options::text_speed`, `Options::auto_factor` |
| Message window colour and alpha | item 10 | `Options::window_color` (red, green, blue, alpha from ARGB) |
| Layer actions | item 11 | `Options::layer_actions` |
| Effect switches (blink, cut-in, steam, hair, ahe, jerk and the master) | item 12 | `Options::effects` |
| Auto mode | item 13, byte 0 | `Session::auto` |
| Cease skip, skip unread | item 13, bytes 1, 2 | `Options::cease_skip`, `Options::skip_unread` |
| Voice mode | item 13, byte 3 | `Options::voice_mode` |
| BGM selector | item 14 | `Options::bgm_selector` |
| Master volume | item 26 | `Options::master_volume` |
| Six group volumes | items 27 to 29 | `Options` volumes |
| Per character voice and background voice volume | item 31 | `Options::actor_voice`, `Options::actor_bgv`; the entry belongs to the actor whose `voiceNN` key holds the entry's two characters |

### The settings block in the older builds

Read in the writer, reader and defaults function of `kk.exe`, `mk4.exe`, `hkg3.exe`, `snk.exe` and `snk2.exe` ([addresses](builds/engine-2014-20.md)). The block is the same list of fields in the same order in all of them and in the 2023 build; only the offset of its start differs. Items 2 to 14 are written as 4, 4, 4, 1, 4, 4, 4, 4, 4, 4, 4 bytes, then four single bytes and 4 bytes, from the system object, starting at +0x82C in the 2023 build, +0x830 in `snk.exe` and `snk2.exe`, +0xD20 in `hkg3.exe`, +0xD00 in `mk4.exe` and +0xCE0 in `kk.exe`.

| Item | Field | `mk4.exe` | `hkg3.exe` | `snk.exe`, `snk2.exe` | Same meaning as 2023 |
| --- | --- | --- | --- | --- | --- |
| 4 | Full screen | +0xD08 | +0xD28 | +0x838 | yes (the window mode switch writes 1 or 0) |
| 5 | Byte | +0xD0C | +0xD2C | +0x83C | recomputed by the engine, not a setting |
| 6 | Wipe | +0xD10 | +0xD30 | +0x840 | yes (effects only run when the master bit and this are on) |
| 7 | Liquid | +0xD14 | +0xD34 | +0x844 | yes; default 0x7FFFFFFF in `kk.exe`, `mk4.exe`, `hkg3.exe`; `snk.exe` takes it from `[main window] liquid mode` (`hell` 0x7FFFFFFF, `zetsurin` 2, `normal` 1, else 0) |
| 8 | Message speed | +0xD18 | +0xD38 | +0x848 | yes: wait is the cfg `speed` times it; 0 shows the text at once |
| 9 | Auto speed | +0xD1C | +0xD3C | +0x84C | yes: the factor of the auto wait |
| 10 | Window colour | +0xD20 | +0xD40 | +0x850 | yes (ARGB, default the cfg `bg color`) |
| 11 | Layer action mask | +0xD24 | +0xD44 | +0x854 | yes, default all ones |
| 12 | Effect word | +0xD28 | +0xD48 | +0x858 | yes; default 0x80000097 plus 8 when the cfg has `detailed effect setting` (`snk.exe`: 0x80000E97, `snk2.exe`: the 2023 value 0x80001D97 and the cfg additions) |
| 13 | Auto, cease skip, skip unread, voice mode | +0xD2C to +0xD2F | +0xD4C to +0xD4F | +0x85C to +0x85F | yes (voice mode compared with 1, 2, 3) |
| 14 | BGM selector | +0xD30 | +0xD50 | +0x860 | yes (`kk.exe` has no such item) |

The classic config screen's sliders set items 8 and 9 as `1 - slider` (`hkg3.exe`), the same as the 2023 screen, and all default speeds are the float 0.5. The reveal code of every old build compares the message speed with 0 first and shows all text at once when it is 0, and otherwise waits `speed * factor` per glyph (compare in `mk4.exe`, `hkg3.exe`, `snk.exe`, `snk2.exe`). So the 0 and 0 of the 放課後3 file means both sliders at the fast end, not a different scale, and the runtime applies it as it is.

`kk.exe` (黒の教室, 2014) has no effect word: after the layer mask it writes twelve single bytes (+0xD08 to +0xD13) instead of items 12 to 14. Read in its writer, reader, initialiser, config screen handler and the places that test them; the effect bytes match the bits of the later word by the same tests (compare `mk4.exe`):

| Byte | Offset | Meaning | Default | Same as |
| --- | --- | --- | --- | --- |
| 0 | +0xD08 | Blink (eye animation) | 1 | effect bit 0 |
| 1 | +0xD09 | Parts animation | 1 | bit 1 |
| 2 | +0xD0A | Cut-in animation (needs the cut-in) | 1 | bit 2 |
| 3 | +0xD0B | Cut-in | 1 when the cfg has `detailed effect setting`, else 0 | bit 3 |
| 4 | +0xD0C | Auto mode on | 0 | item 13 byte 0 |
| 5 | +0xD0D | X countdown | 1 | bit 4 |
| 6 | +0xD0E | Hair (under hair) | 0 | bit 5 |
| 7 | +0xD0F | Steam | 1 | bit 7 |
| 8 | +0xD10 | Master switch of the effects (the others and the wipe and layer mask need it) | 1 | bit 31 |
| 9 | +0xD11 | Cease skip (a choice drops skip) | 0 | item 13 byte 1 |
| 10 | +0xD12 | Skip unread (otherwise skip passes read lines only) | 0 | item 13 byte 2 |
| 11 | +0xD13 | Voice mode 0 to 3 (compared with 1, 2 and 3) | 0 | item 13 byte 3 |

The classic config screen's control ids are 6 (cut-in), 7 (cut-in animation), 8 (parts animation), 9 (blink), 10 (x countdown), 12 (hair), 13 (steam) and one for the master switch; ids 1 to 5 toggle the layer mask bits and 0 the wipe. Id 11 switches a byte outside the block (+0x700) that is not saved; it is probably the ahe switch (see [open guesses](guesses.md)). Jerk has no switch in this build. The runtime reads the 12 bytes into the same fields as the later layout (`Options::effects` bits, `auto`, `cease_skip`, `skip_unread`, `voice_mode`), keeps the bits that have no byte, and writes them back byte for byte unless a setting changed. A file is read as this layout when generation 2014 and all 12 bytes are 0 or 1 (the last 0 to 3); a later build's effect word has 0x80 in its top byte unless the effects are off. No `common.dat` of `kk.exe` was seen; the 12 bytes were decoded from the program, so the file layout is not checked against a real file.

Not in `common.dat` (nothing was found in the writer): the per character voice on/off switches (the voice manager starts with all switches on), the square mode, auto select and mouse or wheel options. The mouse chord and wheel bytes come from `bsxx.ini`, which the engine only reads. The original writes `common.dat` when the engine ends and whenever a slot is saved, not when a setting is changed; `Session::write_common` does the first and the slot save the second, and `bsxx-player` calls it when its window closes.

Item 15 and 31 and 33 have game-data lengths (the number of `type%d pos0` keys in the select window config, the `ch%d default volume` keys, the registered windows). `CommonLayout::guess` tries 0 to 16, 0 to 32 and 0 to 8, with the two optional blocks off, a zero flag table and printable ASCII voice keys, and takes the one layout that ends exactly at the end of the file. It finds `2, 5, 3` for the three files. If several layouts fit, it takes the one with the fewest windows when that is unique, otherwise it fails.

Sizes of the real files: 40001 (侵蝕), 40465 (キョウセイ支配), 35749 (放課後3). Values seen: 36301, 36707 and 32212 read flags; 3004, 3036 and 3090 CG flags; 215, 188 and 119 scene flags.

## Slot files

The crate follows the writer in the 2022 program and the differences found in the older ones. Files: the four 侵蝕 slot files decode to the last byte and write back identically.

Sizes (Files): 54772 bytes for slot 1 and slot 2 (one background object), 55603 for slot 3 and the quick save taken on the same screen (a background, five reserved objects and a character picture). The slot size field is 0xC250 in all four: 49152 + 0x250.

| # | Size | Field |
| --- | --- | --- |
| 1 | 32 | Hash |
| 2 | u32 | SZ = 0x250 + thumbnail length. The slot list skips SZ bytes after reading it |
| 3 | SZ - 0x250 | Thumbnail: 32-bit pixels, width x height x 4 bytes. Files: 49152 bytes in all four files, which is 128 x 96 x 4: the config has `thumbnail ratio = .125` and a 1024 x 768 screen, and the size is the floor of each side times the ratio. Pixel order not checked (bottom-up BGRA is likely) |
| 4 | 0x250 | Info record, below |
| 5 | | System state, below |
| 6 | u8 | Messages still to come in the group that the command `sync` started (Read) |
| 7 | i32 | Current BGM string index, -1 for none (see [sound.md](sound.md)) |
| 8 | u32 n + n x u32 | Looping effects (string indices) |
| 9 | u32 n + n x (4 bytes, u32) | Looping voices: character prefix, string index |
| 10 | u32 n + n x (4 bytes, u32) | Pan settings: the prefix of a voice name (its first two characters) and a float, -1 left or 1 right, applied on load unless the config turns pan off (Read) |
| 11 | | Object (layer) manager: 17 colour adjustment bytes, then the layers up to the end mark 0xFF. See below. Files |
| 12 | | Windows: a u32 state per window; the extra window's record has two forms. 3 windows, all 0 in the files. Files (the extra window and the custom window with its Lua call are Read). **Gauge form** (2014 and 2016 builds, `hkg3.exe` and `cs.exe`): one row per gauge row of the extra window (`desire` in `bsxx.cfg`); the state word, then a start and a target u32 per row (i32 values, start -1 = never set). With no rows the window writes nothing, not even its state word. **Level form** (2018 and later builds): the state word and one u32, a strip level. Always 8 bytes. `kk.exe` and `mk4.exe` have no extra window |
| 13 | | Flag table: the current page and the current block id (two u32), then a u32 count and bytes laid out as in common item 35 but holding the current bit. All 0 in the files. Read in the engine; Files |

`SlotSave` decodes items 1 to 13. `SlotLayout` carries what the file does not say: the window count (3), which window, if any, is the extra window, and its form (`ExtraWindowKind::Level`, or `Gauge { rows }`, where the row count comes from the game, not from the file). `WindowState` holds an optional state word and the extra words. `SlotLayout::guess` knows no extra window; the runtime builds the gauge layout itself. When items 11 to 13 do not parse to exactly the end of the file, they are kept as raw bytes (`raw_rest`) and written back unchanged.

### Layer nodes (Files)

The layers are a list. A layer's number in the opcodes is its position in the list, back to front (Read). A free layer slot is not saved: deleting a layer removes it from the list, so the later layers move down by one. When a layer beyond the current count is set, the gap is filled with placeholder "reserved" layers (kind 2, hidden, no picture), which are saved like any other layer (Read; in no003 the bustup is at list position 6, after a background and five reserved layers).

The first 17 bytes are the colour adjustment of the manager (Read for the meanings; the values are the files'):

| Bytes | Field |
| --- | --- |
| 0 | Enabled: 1 on, 0 off (1 in all files) |
| 1 to 4 | Script colour operator, u32: char code of `*`, `+`, `-`, `/`, `&` or `^`, or 0 for none (0 in all files) |
| 5 to 8 | Script colour, u32 0xAARRGGBB (0 in all files) |
| 9 to 12 | Background colour operator, u32, same codes (0x2A, `*`, in no001 and no002; 0 in no003) |
| 13 to 16 | Background colour, u32 0xAARRGGBB (0x267E8080 in no001 and no002, the value of `bg01001ab = *0x267e8080` in the config; 0 in no003) |

The script colour is used when its operator is not 0, otherwise the background colour (Read). The background colour is set from the config for each background picture, also for the one the file names, so the stored one has no effect at a load (Read).

Then the nodes. Each node is:

| Size | Field |
| --- | --- |
| u32 | Kind: 1 background, 0x81 silhouette, 2 parts object (also the reserved layers), 3 bustup (character picture), 0xE0 + n screen effect n (Read; 1, 2 and 3 in the files) |
| u8 | Visibility: 0 shown, 0xFF hidden, 0xFE picture failed to load (Read; 0 for the background and bustup, 0xFF for reserved) |
| u32, u32 | Two parameters: the two effect parameters of a screen effect, 0 for pictures (Read; 0 in the files, no screen effect in them) |
| u32 n + n UTF-16 units | Name: `bg01001ab`, `reserved`, `bu01u0012a06` |
| 80 bytes | Base payload, below |
| 29 + 2n bytes | Only for kind 2: animation part, below |

The list ends with the u32 0xFF. The name of a bustup is its current picture, with the part and expression codes in it.

Base payload (Read for the meanings; the last column is the value in the files, as background / bustup / reserved):

| Field | Bytes | Meaning | Files |
| --- | --- | --- | --- |
| `x`, `y` | i32, i32 | Position, where a move starts | 0, 0 / -663, 0 / 0, 0 |
| `x2`, `y2` | i32, i32 | Position of the drawing copy; written together with `x`, `y` | same as `x`, `y` |
| `delta_x`, `delta_y` | i32, i32 | Draw offset of the picture, set by keyframes | 0 |
| `src_left`, `src_top` | i32, i32 | Top left of the current cell (top = cell height x frame) | 0 |
| `cell_width`, `cell_height` | u32, u32 | Size of one cell | 1024 x 768 / 2350 x 2990 / 0 x 0 |
| `frame`, `frame_count` | u32, u32 | Current frame; frames stacked vertically (at least 1) | 0, 1 |
| `blend` | u32 | Blend mode of the picture: 0 copy, 2 alpha | 0 / 2 / 2 |
| `alpha` | u8 | Opacity, 0 to 255 | 0xFF |
| `alpha_padding` | 3 bytes | Stack bytes after `alpha` that the engine did not set; kept as they are | varies |
| `scale` | f32 | Scale, 1.0 at the start | 1.0 |
| `rotation` | 3 x f32 | Angles X, Y, Z | 0 |
| unknown | 2 x u32 | Not known; compared with each other when the transform is built | 0 |

The -663 of the bustup is (1024 - 2350) / 2, a picture centred on the 1024 pixel wide screen. The engine does not work it out: the kind 3 loader reads no picture size, and the position is the two extra numbers of `image_load_ex` (the script passes it; see [runtime.md](runtime.md#layers)). The position setter writes both pairs, so the file holds the same value twice, and the drawing code reads the second pair (Read).

Animation part, only for kind 2 (Read): the state of an attached keyframe animation.

| Field | Meaning | Files |
| --- | --- | --- |
| u32 n + n units | Name of the keyframe script; empty when none | empty |
| u8 | Running: 1 while a script is loaded and playing | 0 |
| u32 | Elapsed milliseconds (0 when not playing); the loader starts the clock again from it | 0 |
| u32 | Passes left, from the script's count; 0 loops for ever | 0 |
| u32 | Last frame played | 0 |
| u32 | Stop frame; 0x7FFFFFFF is none | 0x7FFFFFFF |
| u32 | Stop state; 0xFFFFFFFF is none or running, 0 once a stop was honoured | 0xFFFFFFFF |
| u32 | Elapsed milliseconds of the current pass | 0 |

The extra part of other classes in the program (jerk, steam, cutin) has the same shape, and a custom object adds one u32 (Read). The file does not store the class, so the reader picks the shape per node: kind 2 is read with the animation part, others without, and if the list then does not end at the end of the file it tries the other shapes.

Info record, 0x250 bytes, read by the slot list:

| Offset | Field |
| --- | --- |
| 0x000 | Date, 16 UTF-16 units, `YYYY/MM/DD` |
| 0x020 | Time, 16 units, `HH:MM:SS` |
| 0x040 | Value of the variable the script header names for register id 0 (see [formats.md](formats.md)); Read |
| 0x044 | Same for register id 1 |
| 0x048 | -1 when the global flag table is empty, else a flag word |
| 0x04C | u32 index of the script label that was running (the VM's current label when the slot was saved); the name of the scene caption comes from it. Files: 41 (`L90_100`) in `no001` and `no002`, 42 (`L01_003`) in `no003` and `no-01`; a slot saved in the map has `map_main` |
| 0x050 | 256 units: the text of the current and previous messages, `\r\n` between them |

The writer takes the date and time from the C library's local time of the 64-bit clock (Read), so they are local time; the runtime does the same through the system's time zone. The list sorts slots by the digits of date and time joined. When the date cannot be read, the field holds whatever was on the stack.

System state (item 5), in order:

1. The play-time block, 9 u32, in every generation (Read in the 2014 to 2020 programs). Two of them are elapsed milliseconds that the loader re-bases; the rest are counters, meaning not known.
2. u32 UI mode. The loader treats 3 as select, 7 as map screen, 9 as custom map, 10 as custom state, any other as normal. Files: 1 in every real slot (normal play). The runtime keeps the mode of a loaded file, stores 9 while the custom map phase runs, 7 while the plain map phase runs, 10 while a custom state is open, and 1 after a slot of these modes; a load of mode 9 or 7 goes back into that phase (see [runtime.md](runtime.md#map-phase) and [plain map phase](runtime.md#plain-map-phase)).
3. u32 length, then that many UTF-16 units: the name of the custom state (`state <name>`) that is open. With UI mode 10 the loader opens it again (Read in the 2012 program).
4. u8, initial value 1: the button shortcut switch of the scripts (`SetSysButtonShortcut`; Read in the 2012 program).
5. Three u32 counters (reset on a new game), then the costume tables as in common item 16 and 17, but with the "dress stage" byte (the third byte of each element). The third counter (+0x884) is the global dress stage: 0 = off, 1..7 = stage 0..6 for everybody. In a costume table each element is 3 bytes in memory: seen ever (saved in common.dat), a "base body" flag set from the config (not saved), and the dress stage 0..6 chosen for this playthrough (saved in the slot). In element 0 the stage byte is 0 = off, k = stage k-1 for all costumes of that character. See [runtime.md](runtime.md#dress-screen).
6. Optional: the cells of the private data tables, as common item 18.
7. Script VM state, below.
8. 2012 and 2022 engines only: Lua table text from `StorePrivateData`.

VM state, with the `bsxx-vm` names:

| Field | Notes |
| --- | --- |
| `pc`, `sp` | u32 each; `pc` is a code offset |
| `stack` | u32 count and the whole array (header 0x10, 1024 in the files seen) |
| `registers`, `variables` | u32 count and values (headers 0x14 and 0x20) |
| last message, ring start, ring write | u32 each |
| `message_ring` | 50 x i32 code offsets, -1 = empty. A circular buffer: entries run on from ring start (the oldest), and when it is full a new message overwrites the oldest and ring start moves on by one (Read; the files are not full yet) |
| `choices` | u32 count and 24-byte records, six u32 in this order: unknown, id (the choice number, an index into the choice flags), kind (-2, -1 or a label), value, target, extra (the message index). The unknown first word is -1 in a new record (Read; no file has a choice yet) |
| `select_operand` | i32 |
| `label` | i32, -1 = none. Not in the 2014 to 2018 builds; written from 2020 on |
| `pending` | u32 offset and a byte |

Counts are checked against the script on load. The `@` variables, choice flags and read flags are not in slots; they live in `common.dat`.

## How the runtime maps layers

The runtime keeps its layers as a list in which a deleted layer leaves an empty slot, so layer numbers stay put. A save writes each used slot as one node: its kind, visibility (0 shown, 0xFF hidden, 0xFE picture not loaded), name, `x` and `y` (also as `x2` and `y2`), the draw offset, the frame (`src_top` is cell height times frame), alpha, scale and blend mode, with the cell size of its picture. A node of kind 2 gets the animation part with the values of the real files (stop frame 0x7FFFFFFF, stop state 0xFFFFFFFF). Empty slots at the end are dropped; an empty slot before a used one is written as a hidden `reserved` node, the padding the engine writes itself. Screen-effect layers are not written.

A load puts the nodes in the list in order, so the positions are the node numbers. A `reserved` node becomes an empty slot. The rest load their picture by name and then take position, draw offset, frame, alpha, scale, rotation, blend mode and visibility from the node. The 17 colour adjustment bytes set the tint of the character pictures (see [runtime.md](runtime.md#drawing)). When a loaded slot is saved again, the nodes it came from keep every field the runtime has no state for (cell size, the two unknown fields, the alpha padding bytes), so an unchanged slot gives the same bytes. The values of the info record that stand for the day and the time of day are kept from the loaded file; for a new save the variables of register ids 0 and 1 are written (Read).

## How the runtime maps the dress state

The costume tables of common item 17 and slot item 5 are the dress state of [runtime.md](runtime.md#dress-screen). `load_common` (and the folder's `common.dat` when a slot is saved or loaded) takes the seen bytes, `load_slot` takes the three counters (view position as the bits of a float, view preset, global dress stage) and the stage bytes, before the layers are rebuilt; the saves write the live values back into the file's own tables, element by element, so a file keeps its table sizes (the real ones: 12, 12, 12, 11 and 8 elements, one more than `chN max wear no`). The base-body marker byte is not in any file; it comes from the config. A new game clears the counters and the stage bytes and keeps the seen bytes.

## Generations

| | 2012 | 2014-18 | 2020 | 2022+ |
| --- | --- | --- | --- | --- |
| Seen | 特別授業3SLG (program only, no file) | 放課後3 | 支配の教壇II (program only, no file) | 侵蝕, キョウセイ支配 |
| Lua blocks (common 25, slot item 5.8) | yes | no | no | yes |
| Play-time block in slots | 6 u32 | 9 u32 | 9 u32 | 9 u32 |
| Label in the VM state | no | no | yes | yes |

### 2012

Where the files of `tjslg.exe` differ (Read; no original file has been seen):

- `common.dat` items 12 to 14 are ten single bytes: blink, parts animation, cut-in animation, cut-in, auto mode, steam, the master switch of the effects, cease skip, skip unread and the voice mode. Item 15 always has 2 bytes. Item 31 has one entry per `voiceNN` key of `[config screen]`. In item 33 the custom information windows follow the three of the engine; their byte is the hold switch, 1 at first. The file ends after item 34.
- The info record of a slot has 0x248 bytes: there is no flag word and no label, and the text is at 0x048.
- The system state starts with 6 u32 instead of 9, then the UI mode, the three counters and the 17 bytes of the colour adjustment, which are not in the layer part then. The text, the byte and the costume tables follow.
- A slot ends after the states of the windows, the custom ones last. The program lets each custom window add data of its own through `store_data`; the scripts of the game have none.

New files of such a game are written in this layout.

The play-time block (from 2014) and the label field (from 2020) of the 2014 to 2020 builds are Read (2014-20 programs) from the save writers of the old programs; no 2014 to 2020 slot file has been seen. See [builds/engine-2014-20.md](builds/engine-2014-20.md).

`common.dat` has no Lua and no label field, so the layout detection cannot tell 2014-18 from 2020 and reports the older name. In the older engines the two optional table blocks are guarded by flags in the system object; they are off in the files. (Files for 放課後3; Read for the 2014 to 2020 programs.) The window, object and museum internals of the older builds were not compared with the 2022 build.

## Not known

- The meaning of most scalar fields in `common.dat` (items 4 to 6, 8, 9, 11, 13, 14, 30, 32, the second float of the voice map).
- The lists other than the playlists (no sample file has an item), the optional unlock block.
- The thumbnail pixel order, the play-time counters, the two unknown object fields (+0x94, +0x98), the meaning of the first word of a choice record, the on-disk form of a button object node (kind 0xA0; the runtime writes it like the other picture nodes) and the slot 0 the game writes on entering the map (no real file exists; the runtime's is made as a normal slot with UI mode 9), the window state values (all 0 in the files) and a non-empty slot flag table.
- What the Lua code stores in its tables; it lives in the game's embedded archive and was not read.

## bsxx.ini

The game folder ships a `bsxx.ini` (on a disc `startup.exe` writes it at the first start), and the game loads it from the data folder at start-up. (Read) It is binary, not text. In 侵蝕 it holds four zero-terminated UTF-16 strings, then four bytes, then two u16:

1. The game id with the brand, such as `SNSK@BISHOP`.
2. The registry title, such as `侵蝕　DL版`.
3. The hero's given name, then the family name. They are what the message macros `\B` and `\A` stand for (Read; see [runtime.md](runtime.md#windows-and-text)).
4. Bytes `01 03 01 00`, then u16 2000 and u16 0. The first byte is the step of one wheel notch or page key in the backlog, as a signed value (Read; it is 1 when the file ends after the strings, and `bsxx_format::ini::Ini::bytes` keeps the four bytes). What the other three bytes and the two u16 mean is not known.

## Data store files

`save\buex_ds00.dat` to `buex_ds35.dat`: one file for each cell of the data store grid in the museum's bu mode (36 cells, the number of `thumb_pos` entries in `museum_buex_layout`). A cell is empty when its file is missing or does not read. There is no hash and no length field. (Read from the code and checked on a file the original wrote: a 128 x 96 thumbnail.)

The file is the editor's state in a fixed order, and `bsxx_format::budata` reads and writes it byte for byte:

| Part | Content |
| --- | --- |
| thumbnail | width x height x 4 bytes, the same size as a slot thumbnail (Read: the editor and the slot thumbnail buffer both take the size from the same two game-state fields) |
| backdrop | 4 bytes: a flag (1 for a gallery CG), then page, index and variant; for a plain picture the page and the place in the page (Read: the flag picks the CG manager or a plain picture; a plain picture is number page times the thumbnails of a page plus place, in a list of names kept by the game state, the same list that `random bg` draws from) |
| `--order--` | `u32 n`, then n character entries from the front one: 3 words (character number from 1, flags with 2 = hidden, position as a float from -1 to 1), `u32 m` = 6, then the selected entry of the switch rows pose, view, stage, outfit, underwear and face |
| `--mesgwnd--` | the window text size (-1, 0, 1), then the name and the body text records |
| `--freemsg--` | `u32 n`, then n free messages: balloon (0 none, 1 rectangle, 2 ellipse), size (-1, 0, 1), the box (x, y, width, height), text colour, edge colour (0xAARRGGBB), a text record. Messages without text are left out |
| `--buinfo--` | the effect option word, view position (float), view preset, global dress stage, `u32 g`, then g tables of `u32 n` and n stage bytes (the same form as the dress part of a slot) |

The section names are plain ASCII with no terminator. A text record is seven words (cell width, line height, x, y, cursor column, cursor row, 1 for vertical writing), then `u32 n` and n lines, each a `u32` length in UTF-16 units and the units. The file ends with the last table.

Loading a slot takes everything back: backdrop, order, positions, switches, texts, effect options, view and dress stages.
