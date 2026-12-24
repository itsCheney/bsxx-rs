//! Compiled `BSXScript` scripts, versions 2.0 and 3.0 to 3.3.
//!
//! The file starts with a 16-byte signature, `BSXScript 3.0` to `3.3` (or
//! `2.0`, see below) padded with zeros, then u32 header fields. A file whose every byte is
//! inverted (bitwise not) is read the same way once turned back; the
//! engine accepts both.
//!
//! | Offset | Field |
//! | --- | --- |
//! | 0x10 | size of the VM stack, in 4-byte slots |
//! | 0x14 | number of registers |
//! | 0x18 | size of a byte array, one per choice (option) |
//! | 0x1C | number of `@` variables, `#` variables and float variables |
//! | 0x28 | number of 8-byte entries right after the header, at 0xA8 |
//! | 0x2C | code offset, u32 code size |
//! | 0x34 | size of a byte array, one per message |
//! | 0x38 + 0x10 * n | table `n` (0 to 6): u32 list offset, u32 list size in bytes, u32 block offset, u32 block size in bytes |
//!
//! | Table | Holds |
//! | --- | --- |
//! | 0 | labels: 8-byte entries, u32 code offset and u32 name offset (in UTF-16 units) into the block |
//! | 1 | string constants (file names, command text) |
//! | 2 | names of `@` variables |
//! | 3 | names of `#` variables |
//! | 4 | names of float variables |
//! | 5 | character names |
//! | 6 | messages |
//!
//! Version 2.0 has no float variables: the count at 0x24 and table 4 are
//! missing, and everything behind them moves up.
//!
//! | Offset in 2.0 | Field |
//! | --- | --- |
//! | 0x10 to 0x20 | as above |
//! | 0x24 | number of entries after the header, which start at 0x94 |
//! | 0x28 | code offset, u32 code size |
//! | 0x30 | size of a byte array, one per message |
//! | 0x34 + 0x10 * n | the tables 0, 1, 2, 3, 5 and 6, in this order |
//!
//! The byte code is the same in both. [`Script`] numbers the tables as in
//! 3.x; table 4 of a 2.0 script is empty.
//!
//! Tables 1 to 6 are lists of u32 offsets, in UTF-16 units, into their
//! block of zero-terminated UTF-16LE strings. Opcode 0x38 marks where label
//! `n` sits in the code. What the entries after the header mean is not
//! known yet.
//!
//! The code is byte code: one opcode byte, then operands whose length
//! depends on the opcode (see [`instruction_len`]).

use crate::bytes::{cstr_utf16, slice, u32_at};
use crate::{Error, Result};

/// Number of string or label tables in the header.
pub const TABLES: usize = 7;
/// Table of labels.
pub const LABEL_TABLE: usize = 0;
/// Table of string constants.
pub const CONSTANT_TABLE: usize = 1;
/// Table of `@` variable names.
pub const GLOBAL_TABLE: usize = 2;
/// Table of `#` variable names.
pub const VARIABLE_TABLE: usize = 3;
/// Table of character names.
pub const NAME_TABLE: usize = 5;
/// Table of message text.
pub const MESSAGE_TABLE: usize = 6;
/// Table of float variable names.
pub const FLOAT_TABLE: usize = 4;

/// Where the header fields that moved between versions 2.0 and 3.x sit.
struct Layout {
    /// Size of the fixed header; the entries follow it.
    len: usize,
    /// Number of float variables.
    floats: Option<usize>,
    entries: usize,
    code: usize,
    messages: usize,
    first_table: usize,
    /// Which table each header record is.
    tables: &'static [usize],
}

const LAYOUT_2: Layout = Layout {
    len: 0x94,
    floats: None,
    entries: 0x24,
    code: 0x28,
    messages: 0x30,
    first_table: 0x34,
    tables: &[
        LABEL_TABLE,
        CONSTANT_TABLE,
        GLOBAL_TABLE,
        VARIABLE_TABLE,
        NAME_TABLE,
        MESSAGE_TABLE,
    ],
};

const LAYOUT_3: Layout = Layout {
    len: 0xA8,
    floats: Some(0x24),
    entries: 0x28,
    code: 0x2C,
    messages: 0x34,
    first_table: 0x38,
    tables: &[
        LABEL_TABLE,
        CONSTANT_TABLE,
        GLOBAL_TABLE,
        VARIABLE_TABLE,
        FLOAT_TABLE,
        NAME_TABLE,
        MESSAGE_TABLE,
    ],
};

/// One header table: a list of entries and the block they point into.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Table {
    pub list_offset: usize,
    pub list_size: usize,
    pub block_offset: usize,
    pub block_size: usize,
}

/// A script file, kept whole; tables are read on demand.
#[derive(Debug, Clone)]
pub struct Script {
    data: Vec<u8>,
    /// Major and minor version: (2, 0) or (3, 0) to (3, 3).
    pub version: (u8, u8),
    /// Whether the file was stored inverted.
    pub inverted: bool,
    pub stack_size: u32,
    pub registers: u32,
    pub globals: u32,
    pub variables: u32,
    pub floats: u32,
    /// Number of choices, one flag each in the save files.
    pub choices: u32,
    /// Number of messages, one read flag each in the save files.
    pub messages: u32,
    pub code_offset: usize,
    pub code_size: usize,
    pub tables: [Table; TABLES],
    /// The entries right after the header, as raw (u32, u32) pairs.
    pub header_entries: Vec<(u32, u32)>,
}

impl Script {
    pub fn parse(mut data: Vec<u8>) -> Result<Script> {
        let inverted = version(&data).is_none() && {
            let head: Vec<u8> = data.iter().take(16).map(|b| !b).collect();
            version(&head).is_some()
        };
        if inverted {
            data.iter_mut().for_each(|b| *b = !*b);
        }
        let version = version(&data).ok_or(Error::Signature("BSXScript 2.0 or 3.x"))?;
        let layout = if version.0 == 2 { LAYOUT_2 } else { LAYOUT_3 };
        if data.len() < layout.len {
            return Err(Error::Truncated {
                what: "BSXScript header",
                offset: data.len(),
            });
        }
        let word = |at: usize| u32_at(&data, at, "BSXScript header").map(|v| v as usize);
        let code_offset = word(layout.code)?;
        let code_size = word(layout.code + 4)?;
        slice(&data, code_offset, code_size, "BSXScript code")?;
        let mut tables = [Table::default(); TABLES];
        for (n, &table) in layout.tables.iter().enumerate() {
            let at = layout.first_table + 0x10 * n;
            let t = &mut tables[table];
            *t = Table {
                list_offset: word(at)?,
                list_size: word(at + 4)?,
                block_offset: word(at + 8)?,
                block_size: word(at + 12)?,
            };
            slice(&data, t.list_offset, t.list_size, "BSXScript table")?;
            if t.block_offset > data.len() {
                return Err(Error::Truncated {
                    what: "BSXScript table",
                    offset: t.block_offset,
                });
            }
            // The engine never reads a block size, so one that runs past
            // the end of the file is cut to the data. String reads check
            // their own offsets against the block.
            t.block_size = t.block_size.min(data.len() - t.block_offset);
        }
        let entries = word(layout.entries)?;
        slice(&data, layout.len, entries * 8, "BSXScript header entries")?;
        let header_entries = (0..entries)
            .map(|i| {
                (
                    word(layout.len + i * 8).unwrap() as u32,
                    word(layout.len + i * 8 + 4).unwrap() as u32,
                )
            })
            .collect();
        Ok(Script {
            inverted,
            stack_size: word(0x10)? as u32,
            registers: word(0x14)? as u32,
            globals: word(0x1C)? as u32,
            variables: word(0x20)? as u32,
            floats: layout.floats.map_or(Ok(0), &word)? as u32,
            choices: word(0x18)? as u32,
            messages: word(layout.messages)? as u32,
            header_entries,
            data,
            version,
            code_offset,
            code_size,
            tables,
        })
    }

    /// The whole file.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    /// The u32 header field at `offset`.
    pub fn header_field(&self, offset: usize) -> Option<u32> {
        u32_at(&self.data, offset, "BSXScript header").ok()
    }

    pub fn code(&self) -> &[u8] {
        &self.data[self.code_offset..self.code_offset + self.code_size]
    }

    /// Entry count of a string table (tables 1 to 6).
    pub fn string_count(&self, table: usize) -> usize {
        self.tables[table].list_size / 4
    }

    /// String `index` of table `table` (1 to 6).
    pub fn string(&self, table: usize, index: usize) -> Result<String> {
        let t = &self.tables[table];
        if index >= t.list_size / 4 {
            return Err(Error::Invalid(format!(
                "string {index} is past the end of table {table}"
            )));
        }
        let units = u32_at(&self.data, t.list_offset + index * 4, "string offset")? as usize;
        let block = &self.data[t.block_offset..t.block_offset + t.block_size];
        cstr_utf16(block, units * 2, "string")
    }

    pub fn message(&self, index: usize) -> Result<String> {
        self.string(MESSAGE_TABLE, index)
    }

    pub fn name(&self, index: usize) -> Result<String> {
        self.string(NAME_TABLE, index)
    }

    /// Name of label `index`.
    pub fn label_name(&self, index: usize) -> Result<String> {
        let t = &self.tables[LABEL_TABLE];
        if index >= t.list_size / 8 {
            return Err(Error::Invalid(format!("label {index} does not exist")));
        }
        let units = u32_at(&self.data, t.list_offset + index * 8 + 4, "label")? as usize;
        let block = &self.data[t.block_offset..t.block_offset + t.block_size];
        cstr_utf16(block, units * 2, "label name")
    }

    /// Index of the label called `name`.
    pub fn find_label(&self, name: &str) -> Option<usize> {
        (0..self.tables[LABEL_TABLE].list_size / 8)
            .find(|&i| self.label_name(i).is_ok_and(|n| n == name))
    }

    /// The labels: (code offset, name offset) for each.
    pub fn labels(&self) -> Result<Vec<(u32, u32)>> {
        let t = &self.tables[LABEL_TABLE];
        (0..t.list_size / 8)
            .map(|i| {
                let at = t.list_offset + i * 8;
                Ok((
                    u32_at(&self.data, at, "label table")?,
                    u32_at(&self.data, at + 4, "label table")?,
                ))
            })
            .collect()
    }

    /// Walks the code instruction by instruction.
    pub fn instructions(&self) -> Instructions<'_> {
        Instructions {
            code: self.code(),
            pos: 0,
        }
    }
}

/// The major and minor version from the signature, if this is a script of
/// a version read here.
pub fn version(data: &[u8]) -> Option<(u8, u8)> {
    let sig = data.get(..16)?;
    if &sig[..10] != b"BSXScript " || sig[13..].iter().any(|&b| b != 0) {
        return None;
    }
    match &sig[10..13] {
        b"2.0" => Some((2, 0)),
        [b'3', b'.', c @ b'0'..=b'3'] => Some((3, c - b'0')),
        _ => None,
    }
}

/// One instruction: its offset in the code, opcode and operand bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction<'a> {
    pub offset: usize,
    pub opcode: u8,
    pub operands: &'a [u8],
}

impl Instruction<'_> {
    /// For a message (0x1D): kind, message index and character name index.
    pub fn message(&self) -> Option<(u8, u32, Option<u32>)> {
        if self.opcode != 0x1D {
            return None;
        }
        let ops = self.operands;
        let kind = *ops.first()?;
        let msg = u32_at(ops, 1, "message").ok()?;
        let name = match kind {
            1..=3 => Some(u32_at(ops, 5, "message").ok()?),
            _ => None,
        };
        Some((kind, msg, name))
    }
}

/// Total length of the instruction at the start of `code`, opcode
/// included. `None` for an opcode not known yet.
///
/// The same lengths walk every script of versions 3.1, 3.2 and 3.3 seen
/// so far, and the 2012 engine reads 2.0 with the same ones; 3.0 is not
/// checked.
pub fn instruction_len(code: &[u8]) -> Option<usize> {
    let op = *code.first()?;
    let u32_op = |at: usize| u32_at(code, at, "operand").ok().map(|v| v as usize);
    Some(match op {
        0x00..=0x02 | 0x0A | 0x0B => 1,
        0x03..=0x09 => 5,
        0x0C..=0x19 | 0x3A..=0x3C => 18,
        0x1A..=0x1C | 0x3D => 12,
        0x1D => {
            let kind = *code.get(1)? as usize;
            let extra = if kind > 1 { 4 * u32_op(10)? } else { 0 };
            6 + 4 * kind + extra
        }
        0x1E..=0x32 | 0x35 | 0x37 | 0x39 | 0x3F..=0x41 => 1,
        0x33 => 13,
        0x34 | 0x36 | 0x38 => 5,
        0x3E => 5 + 4 * u32_op(1)?,
        _ => return None,
    })
}

/// Iterator over the code; yields an error at an unknown opcode or a cut
/// instruction and stops.
pub struct Instructions<'a> {
    code: &'a [u8],
    pos: usize,
}

impl<'a> Iterator for Instructions<'a> {
    type Item = Result<Instruction<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.code.len() {
            return None;
        }
        let rest = &self.code[self.pos..];
        let offset = self.pos;
        let Some(len) = instruction_len(rest).filter(|&l| l <= rest.len()) else {
            self.pos = self.code.len();
            return Some(Err(Error::Invalid(format!(
                "unknown or cut instruction {:#04x} at code offset {offset:#x}",
                rest[0]
            ))));
        };
        self.pos += len;
        Some(Ok(Instruction {
            offset,
            opcode: rest[0],
            operands: &rest[1..len],
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16z(s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(|u| u.to_le_bytes())
            .collect()
    }

    /// A script with the given code, names and messages.
    fn build(code: &[u8], names: &[&str], messages: &[&str]) -> Vec<u8> {
        build_as(&LAYOUT_3, b"BSXScript 3.1\0\0\0", code, names, messages)
    }

    fn build_as(
        layout: &Layout,
        signature: &[u8; 16],
        code: &[u8],
        names: &[&str],
        messages: &[&str],
    ) -> Vec<u8> {
        let mut out = vec![0u8; layout.len];
        out[..16].copy_from_slice(signature);
        let set = |out: &mut Vec<u8>, at: usize, v: usize| {
            out[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes())
        };
        let code_at = out.len();
        out.extend_from_slice(code);
        set(&mut out, layout.code, code_at);
        set(&mut out, layout.code + 4, code.len());
        for (table, strings) in [(NAME_TABLE, names), (MESSAGE_TABLE, messages)] {
            let mut list = Vec::new();
            let mut block = Vec::new();
            for s in strings.iter() {
                list.extend_from_slice(&((block.len() / 2) as u32).to_le_bytes());
                block.extend_from_slice(&utf16z(s));
            }
            let record = layout.tables.iter().position(|&t| t == table).unwrap();
            let hdr = layout.first_table + 0x10 * record;
            let list_at = out.len();
            set(&mut out, hdr, list_at);
            set(&mut out, hdr + 4, list.len());
            out.extend_from_slice(&list);
            let block_at = out.len();
            set(&mut out, hdr + 8, block_at);
            set(&mut out, hdr + 12, block.len());
            out.extend_from_slice(&block);
        }
        out
    }

    #[test]
    fn text_and_code() {
        let mut code = vec![0x0B, 0x03, 7, 0, 0, 0];
        // Message kind 1: message 1, name 0.
        code.extend_from_slice(&[0x1D, 1, 1, 0, 0, 0, 0, 0, 0, 0]);
        code.push(0x0A);
        let s = Script::parse(build(&code, &["名前"], &["一行目", "二行目"])).unwrap();
        assert_eq!(s.version, (3, 1));
        assert_eq!(s.message(1).unwrap(), "二行目");
        assert_eq!(s.name(0).unwrap(), "名前");
        assert!(s.message(2).is_err());
        let ins: Vec<_> = s.instructions().collect::<Result<_>>().unwrap();
        let ops: Vec<u8> = ins.iter().map(|i| i.opcode).collect();
        assert_eq!(ops, [0x0B, 0x03, 0x1D, 0x0A]);
        assert_eq!(ins[1].operands, [7, 0, 0, 0]);
        assert_eq!(ins[2].message(), Some((1, 1, Some(0))));
        assert_eq!(ins[3].offset, code.len() - 1);
    }

    /// The 2.0 header has no float fields: every later one sits earlier.
    #[test]
    fn version_2_header() {
        let mut data = build_as(
            &LAYOUT_2,
            b"BSXScript 2.0\0\0\0",
            &[0x0B, 0x0A],
            &["名前"],
            &["一行目", "二行目"],
        );
        // One entry after the header, in front of the code.
        data.splice(0x94..0x94, [0xE8, 3, 3, 1, 4, 0, 0, 0]);
        for at in [0x28].into_iter().chain((0x34..0x94).step_by(8)) {
            let v = u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
            data[at..at + 4].copy_from_slice(&(v + 8).to_le_bytes());
        }
        for (at, v) in [(0x18, 6u32), (0x1C, 3), (0x20, 7), (0x24, 1), (0x30, 2)] {
            data[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        let check = |s: Script| {
            assert_eq!(s.version, (2, 0));
            assert_eq!((s.globals, s.variables, s.floats), (3, 7, 0));
            assert_eq!((s.choices, s.messages), (6, 2));
            assert_eq!(s.header_entries, [(0x0103_03E8, 4)]);
            assert_eq!(s.code(), [0x0B, 0x0A]);
            assert_eq!(s.name(0).unwrap(), "名前");
            assert_eq!(s.message(1).unwrap(), "二行目");
            assert_eq!(s.tables[FLOAT_TABLE], Table::default());
        };
        check(Script::parse(data.clone()).unwrap());
        check(Script::parse(data.iter().map(|b| !b).collect()).unwrap());
        data.truncate(0x90);
        assert!(Script::parse(data).is_err());
    }

    #[test]
    fn variable_lengths() {
        assert_eq!(instruction_len(&[0x3E, 2, 0, 0, 0]), Some(13));
        assert_eq!(instruction_len(&[0x1D, 0, 0, 0, 0, 0]), Some(6));
        let mut m = vec![0x1D, 2, 0, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0];
        m.resize(40, 0);
        assert_eq!(instruction_len(&m), Some(6 + 8 + 12));
        assert_eq!(instruction_len(&[0x42]), None);
    }

    #[test]
    fn unknown_opcode_stops() {
        let s = Script::parse(build(&[0x0A, 0x7F, 0x0A], &[], &[])).unwrap();
        let ins: Vec<_> = s.instructions().collect();
        assert_eq!(ins.len(), 2);
        assert!(ins[1].is_err());
    }

    #[test]
    fn inverted_file() {
        let plain = build(&[0x0A], &["名"], &["文"]);
        let inv: Vec<u8> = plain.iter().map(|b| !b).collect();
        let s = Script::parse(inv).unwrap();
        assert!(s.inverted);
        assert_eq!(s.message(0).unwrap(), "文");
    }

    #[test]
    fn block_size_past_the_end_is_cut() {
        let mut data = build(&[0x0A], &[], &["文", "二"]);
        // The message table is the last one; its block size word runs past
        // the end of the file.
        let at = 0x38 + 0x10 * MESSAGE_TABLE + 12;
        data[at..at + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        let s = Script::parse(data).unwrap();
        let t = s.tables[MESSAGE_TABLE];
        assert_eq!(t.block_size, s.bytes().len() - t.block_offset);
        assert_eq!(s.message(0).unwrap(), "文");
        assert_eq!(s.message(1).unwrap(), "二");
        assert!(s.message(2).is_err());
    }

    #[test]
    fn signature() {
        assert_eq!(version(b"BSXScript 3.3\0\0\0"), Some((3, 3)));
        assert_eq!(version(b"BSXScript 2.0\0\0\0"), Some((2, 0)));
        assert_eq!(version(b"BSXScript 2.1\0\0\0"), None);
        assert_eq!(version(b"BSXScript 3.4\0\0\0"), None);
        assert_eq!(version(b"BSXScript 3.0\0\0x"), None);
        assert!(Script::parse(b"BSXScript 3.0\0\0\0".to_vec()).is_err());
    }
}
