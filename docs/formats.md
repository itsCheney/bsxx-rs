# File formats

What `bsxx-format` reads. "How sure" says where each part comes from:

- **Game**: checked on a game's files with `bsxx-tool check`.
- **Exe**: read from the engine program.
- **Public**: taken from public tools (see [THIRD_PARTY.md](../THIRD_PARTY.md)), not yet checked.

## BSAr archives (`bsa.rs`)

| Part | How sure |
| --- | --- |
| Header, versions 1 to 3, folder tree with `>` and `<` entries | Public |
| Shift-JIS names | Public |

The header is 16 bytes: `BSAr`, u16 `0x63`, u16 version at 8, u16 entry count at 0xA, u32 index offset at 0xC. Version 1 entries are 0x28 bytes (0x20-byte name, u32 offset, u32 size). Versions 2 and 3 use 12-byte entries (u32 name offset into the name block after the index, u32 offset, u32 size). A name starting with `>` opens a folder; `<` closes it. What version 3 changes over version 2 is not known yet.

## BSS-Graphics and BSS-Composition (`bsg.rs`)

| Part | How sure |
| --- | --- |
| Header fields, colour modes 0 to 2, compressions 0 to 2 | Public |
| Palette as 256 BGRA entries, drawn opaque | Public |
| Composition frame list | Public |
| Composition header fields 0x12 to 0x1F | Not known |

Header fields are listed at the top of `bsg.rs`. Rows are bottom-up. Compressed pictures pack each channel on its own: run-length (signed count bytes), or LZ with a control byte followed by a delta pass. The x and y offsets place the picture on its canvas.

## BSXScript 3.x (`script.rs`)

| Part | How sure |
| --- | --- |
| Signature `BSXScript 3.0` to `3.3` | Public |
| Code offset and size, seven header tables, names in table 5 and messages in table 6 | Public (3.0) |
| Instruction lengths | Public (3.0) |
| Tables 0 to 4, header fields 0x10 to 0x28 and 0x34 | Not known |
| Operand meanings | Not known |
| Changes in 3.1 to 3.3 | Not known |

Strings are zero-terminated UTF-16LE; a table's list holds u32 offsets, in UTF-16 units, into its block. Table 0 has 8-byte entries, which may be labels. The message instruction (0x1D) carries a kind byte, a message index and, for kinds 1 to 3, a name index.

Opcodes so far, from public notes: 0x00 to 0x0B control flow (jumps, conditional jumps, call, return, label jumps), 0x0C to 0x19 and 0x3A to 0x3C binary operators, 0x12 move, 0x1A negate, 0x3D not, 0x1D message. The rest need the engine.
