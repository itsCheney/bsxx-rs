# File formats

What `bsxx-format` reads. "How sure" says where each part comes from:

- **Game**: checked on a game's files with `bsxx-tool check`.
- **Exe**: read from the engine program.
- **Public**: taken from public tools (see [THIRD_PARTY.md](../THIRD_PARTY.md)), not yet checked.

## BSAr archives (`bsa.rs`)

| Part | How sure |
| --- | --- |
| Header, version 3, folder tree with `>` and `<` entries | Game (館) |
| Versions 1 and 2 | Public |
| Shift-JIS names | Public (館 uses ASCII names only) |

The header is 16 bytes: `BSAr`, u16 `0x63`, u16 version at 8, u16 entry count at 0xA, u32 index offset at 0xC. Version 1 entries are 0x28 bytes (0x20-byte name, u32 offset, u32 size). Versions 2 and 3 use 12-byte entries (u32 name offset into the name block after the index, u32 offset, u32 size). A name starting with `>` opens a folder; `<` closes it. What version 3 changes over version 2 is not known yet.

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
| Composition header fields 0x12 to 0x1F | Not known |

Header fields are listed at the top of `bsg.rs`. Rows are bottom-up. Compressed pictures pack each channel on its own: run-length (signed count bytes), or LZ with a control byte followed by a delta pass. The x and y offsets place the picture on its canvas.

## BSXScript 3.x (`script.rs`)

| Part | How sure |
| --- | --- |
| Signature `BSXScript 3.0` to `3.3` | Game for 3.1 to 3.3 (see [games.md](games.md)); 3.0 public |
| Code offset and size, the seven header tables and what they hold | Game (3.1 to 3.3, same layout) |
| Label table and the 0x38 marks that place each label | Game (3.1 to 3.3) |
| Instruction lengths | Game (3.1 to 3.3): every script walks with no gap, same lengths in all three |
| Header sizes (stack, registers, variables, choice and message arrays), label names, inverted files | Exe (3.3) |
| Entries after the header (count at 0x28) | Not known |
| Operands and opcodes | Exe, see [vm.md](vm.md) |
| Version 3.0 | Public |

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

The u32 fields at 0x1C, 0x20 and 0x24 are the entry counts of tables 2, 3 and 4. Strings are zero-terminated UTF-16LE; a table's list holds u32 offsets, in UTF-16 units, into its block. The message instruction (0x1D) carries a kind byte, a message index and, for kinds 1 to 3, a name index.

Opcodes are described in [vm.md](vm.md).

## Disc images (`iso.rs`)

| Part | How sure |
| --- | --- |
| ISO 9660 tree, Joliet names preferred, primary volume otherwise | Game (キョウセイ支配) |
| Files in several extents | Public |
| Interleaved files | Not read (error) |
| UDF-only images | Not read |

Package discs carry an ISO 9660 tree next to a UDF one, so the ISO 9660 tree is enough. The whole tree is read when the image opens; file data is read on demand, in place. `game.rs` puts a folder and an image behind one interface and finds the game folder, the one holding `bsxx.dat`.

## Other files

Sound is Ogg Vorbis, stored uncompressed inside the archives (the engine reads the bytes straight from the file at the entry's offset) or loose in a folder, and is looked up by name before the first dot. See [sound.md](sound.md). Seen in 館's archives, not read yet: `.link` text files naming another picture (`bu01f0001a`), `_layout` and `.db` files in a brace-delimited text format, and `bsxx.cfg` next to the script.
