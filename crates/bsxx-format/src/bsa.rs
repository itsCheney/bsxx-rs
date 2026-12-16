//! `BSAr` resource archives.
//!
//! Header (16 bytes): `BSAr`, u16 `0x63` at 4, u16 version (1 to 3) at 8,
//! u16 entry count at 0xA, u32 index offset at 0xC. The index lists entries
//! in order; an entry whose name starts with `>` opens a folder and one
//! starting with `<` closes it, so the archive is a tree.
//!
//! - Versions 1 and 2: 0x28-byte entries, a 0x20-byte name then u32 offset
//!   and size.
//! - Version 3: 12-byte entries, u32 name offset (into the name block right
//!   after the index), u32 offset, u32 size.
//!
//! Names are Shift-JIS. Paths use `/` between folders.

use crate::bytes::{cstr_sjis, slice, u16_at, u32_at};
use crate::{Error, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// One file in an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Path inside the archive, folders joined with `/`.
    pub path: String,
    /// Offset of the data from the start of the archive.
    pub offset: u64,
    pub size: u32,
}

/// The index of an archive: its version and files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Index {
    pub version: u16,
    pub entries: Vec<Entry>,
}

impl Index {
    /// Reads the index of an archive held in memory.
    pub fn parse(data: &[u8]) -> Result<Index> {
        let index_offset = header(data)?.2 as usize;
        let tail = data.get(index_offset..).ok_or(Error::Truncated {
            what: "BSAr index",
            offset: index_offset,
        })?;
        parse_index(data, tail, data.len() as u64)
    }

    /// Finds a file by path, ignoring ASCII case and accepting `\` for `/`.
    pub fn find(&self, path: &str) -> Option<&Entry> {
        let want = path.replace('\\', "/");
        self.entries
            .iter()
            .find(|e| e.path.eq_ignore_ascii_case(&want))
    }
}

/// Returns (version, count, index offset) after checking the signature.
fn header(data: &[u8]) -> Result<(u16, u16, u32)> {
    if data.len() < 16 || &data[..4] != b"BSAr" || u16_at(data, 4, "BSAr header")? != 0x63 {
        return Err(Error::Signature("BSAr"));
    }
    let version = u16_at(data, 8, "BSAr version")?;
    if !(1..=3).contains(&version) {
        return Err(Error::Unsupported {
            what: "BSAr version",
            value: version as u32,
        });
    }
    Ok((
        version,
        u16_at(data, 0xA, "BSAr count")?,
        u32_at(data, 0xC, "BSAr index offset")?,
    ))
}

/// `tail` is the archive from the index offset to its end.
fn parse_index(head: &[u8], tail: &[u8], file_len: u64) -> Result<Index> {
    let (version, count, _) = header(head)?;
    let count = count as usize;
    let (stride, names) = if version < 3 {
        (0x28, &[][..])
    } else {
        let names = tail.get(count * 12..).ok_or(Error::Truncated {
            what: "BSAr name block",
            offset: count * 12,
        })?;
        (12, names)
    };
    let mut folders: Vec<String> = Vec::new();
    let mut entries = Vec::new();
    for i in 0..count {
        let rec = slice(tail, i * stride, stride, "BSAr entry")?;
        let (name, offset, size) = if version < 3 {
            (
                cstr_sjis(&rec[..0x20], 0, "BSAr name")?,
                u32_at(rec, 0x20, "BSAr entry")?,
                u32_at(rec, 0x24, "BSAr entry")?,
            )
        } else {
            let name_off = u32_at(rec, 0, "BSAr entry")? as usize;
            if name_off >= names.len() {
                return Err(Error::Truncated {
                    what: "BSAr name",
                    offset: name_off,
                });
            }
            (
                cstr_sjis(names, name_off, "BSAr name")?,
                u32_at(rec, 4, "BSAr entry")?,
                u32_at(rec, 8, "BSAr entry")?,
            )
        };
        if name.is_empty() {
            return Err(Error::Invalid(format!("BSAr entry {i} has no name")));
        }
        if let Some(dir) = name.strip_prefix('>') {
            folders.push(dir.to_string());
        } else if name.starts_with('<') {
            folders.pop();
        } else {
            if offset as u64 + size as u64 > file_len {
                return Err(Error::Invalid(format!(
                    "BSAr entry {name} ({offset:#x}+{size:#x}) is past the end of the archive"
                )));
            }
            let mut path = folders.join("/");
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(&name);
            entries.push(Entry {
                path,
                offset: offset as u64,
                size,
            });
        }
    }
    Ok(Index { version, entries })
}

/// An archive opened for reading, from a file or any seekable reader. Only
/// the header and index are read up front.
pub struct Archive<R = File> {
    file: R,
    pub index: Index,
}

impl Archive<File> {
    pub fn open(path: impl AsRef<Path>) -> Result<Archive<File>> {
        Archive::from_reader(File::open(path)?)
    }
}

impl<R: Read + Seek> Archive<R> {
    pub fn from_reader(mut file: R) -> Result<Archive<R>> {
        let len = file.seek(SeekFrom::End(0))?;
        file.seek(SeekFrom::Start(0))?;
        let mut head = [0u8; 16];
        file.read_exact(&mut head)
            .map_err(|_| Error::Signature("BSAr"))?;
        let (_, _, index_offset) = header(&head)?;
        if index_offset as u64 > len {
            return Err(Error::Truncated {
                what: "BSAr index",
                offset: index_offset as usize,
            });
        }
        file.seek(SeekFrom::Start(index_offset as u64))?;
        let mut tail = Vec::with_capacity((len - index_offset as u64) as usize);
        file.read_to_end(&mut tail)?;
        let index = parse_index(&head, &tail, len)?;
        Ok(Archive { file, index })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.index.entries
    }

    /// Reads the bytes of one file.
    pub fn read(&mut self, entry: &Entry) -> Result<Vec<u8>> {
        self.file.seek(SeekFrom::Start(entry.offset))?;
        let mut buf = vec![0; entry.size as usize];
        self.file.read_exact(&mut buf)?;
        Ok(buf)
    }

    /// Reads a file by path (see [`Index::find`]).
    pub fn read_path(&mut self, path: &str) -> Result<Option<Vec<u8>>> {
        match self.index.find(path).cloned() {
            Some(e) => self.read(&e).map(Some),
            None => Ok(None),
        }
    }
}

/// Builds a version 3 archive from (name, data) pairs; `>dir` and `<`
/// entries carry no data. For tests here and in other modules.
#[doc(hidden)]
pub fn build_v3(items: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = vec![0u8; 16];
    let mut recs = Vec::new();
    let mut names = Vec::new();
    for (name, data) in items {
        let off = out.len() as u32;
        out.extend_from_slice(data);
        recs.push((names.len() as u32, off, data.len() as u32));
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode(name);
        names.extend_from_slice(&sjis);
        names.push(0);
    }
    let index_offset = out.len() as u32;
    for (n, o, s) in recs {
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&o.to_le_bytes());
        out.extend_from_slice(&s.to_le_bytes());
    }
    out.extend_from_slice(&names);
    out[..4].copy_from_slice(b"BSAr");
    out[4..6].copy_from_slice(&0x63u16.to_le_bytes());
    out[8..10].copy_from_slice(&3u16.to_le_bytes());
    out[10..12].copy_from_slice(&(items.len() as u16).to_le_bytes());
    out[12..16].copy_from_slice(&index_offset.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_tree() {
        let data = build_v3(&[
            ("top.dat", b"abc"),
            (">bg", b""),
            ("背景.bsg", b"xy"),
            (">sub", b""),
            ("deep", b"z"),
            ("<", b""),
            ("<", b""),
            ("last", b"q"),
        ]);
        let index = Index::parse(&data).unwrap();
        assert_eq!(index.version, 3);
        let paths: Vec<_> = index.entries.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["top.dat", "bg/背景.bsg", "bg/sub/deep", "last"]);
        let e = index.find("BG\\SUB\\DEEP").unwrap();
        assert_eq!(&data[e.offset as usize..][..e.size as usize], b"z");
    }

    #[test]
    fn v1_v2_entries() {
        let mut out = vec![0u8; 16];
        out.extend_from_slice(b"hello");
        let index_offset = out.len() as u32;
        for (name, off, size) in [(">d", 0u32, 0u32), ("a.txt", 16, 5), ("<", 0, 0)] {
            let mut rec = [0u8; 0x28];
            rec[..name.len()].copy_from_slice(name.as_bytes());
            rec[0x20..0x24].copy_from_slice(&off.to_le_bytes());
            rec[0x24..0x28].copy_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&rec);
        }
        out[..4].copy_from_slice(b"BSAr");
        out[4..6].copy_from_slice(&0x63u16.to_le_bytes());
        out[8..10].copy_from_slice(&1u16.to_le_bytes());
        out[10..12].copy_from_slice(&3u16.to_le_bytes());
        out[12..16].copy_from_slice(&index_offset.to_le_bytes());
        // Version 2 has the same entries (the engine's version 2 class is
        // the base of its version 1 class).
        for version in [1u8, 2] {
            out[8] = version;
            let index = Index::parse(&out).unwrap();
            assert_eq!(
                index.entries,
                [Entry {
                    path: "d/a.txt".into(),
                    offset: 16,
                    size: 5
                }]
            );
        }
    }

    #[test]
    fn rejects_bad_input() {
        assert!(matches!(
            Index::parse(b"PK\0\0............"),
            Err(Error::Signature(_))
        ));
        let mut data = build_v3(&[("a", b"1")]);
        data[8] = 9;
        assert!(matches!(
            Index::parse(&data),
            Err(Error::Unsupported { .. })
        ));
    }
}
