//! Disc images, as package releases ship them: ISO 9660, Joliet and UDF.
//!
//! The file tree comes from the Joliet volume when there is one (UCS-2
//! names), else from the UDF tree when the volume recognition sequence names
//! one (NSR02 or NSR03), else from the primary volume. Package discs keep
//! the long file names only in UDF; their ISO 9660 tree has 8.3 names. UDF
//! is public (see [`crate::udf`]). Files can span several extents. The whole
//! tree is read when the image is opened; file data is read on demand.
//! An image may also hold whole raw sectors (2352 bytes, or 2448 with
//! subchannel data) as disc copying programs write them; see [`Disc`].

use crate::bytes::{slice, u32_at};
use crate::{udf, Error, Result};
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const SECTOR: u64 = 2048;

/// An image file read as plain 2048-byte sectors, whatever it stores.
#[derive(Debug)]
pub(crate) struct Disc {
    file: File,
    /// Bytes from one sector to the next, and where the data starts in it.
    raw: Option<(u64, u64)>,
    pos: u64,
}

impl Disc {
    pub fn open(path: &Path) -> std::io::Result<Disc> {
        let mut file = File::open(path)?;
        let raw = raw_layout(&mut file)?;
        file.seek(SeekFrom::Start(0))?;
        Ok(Disc { file, raw, pos: 0 })
    }
}

/// Raw sectors start with a sync mark; byte 15 is the mode, which says how
/// long the header before the data is.
fn raw_layout(file: &mut File) -> std::io::Result<Option<(u64, u64)>> {
    let sync = |b: &[u8; 16]| b[0] == 0 && b[11] == 0 && b[1..11].iter().all(|&x| x == 0xFF);
    let mut head = [0u8; 16];
    let mut at = |pos: u64| -> std::io::Result<[u8; 16]> {
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut head)?;
        Ok(head)
    };
    let Ok(first) = at(0) else { return Ok(None) };
    if !sync(&first) {
        return Ok(None);
    }
    for step in [2352, 2448] {
        if at(step).is_ok_and(|h| sync(&h)) {
            return Ok(Some((step, if first[15] == 2 { 24 } else { 16 })));
        }
    }
    Ok(None)
}

impl Read for Disc {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let got = match self.raw {
            None => self.file.read(buf)?,
            Some((step, head)) => {
                let (sector, within) = (self.pos / SECTOR, self.pos % SECTOR);
                let n = (buf.len() as u64).min(SECTOR - within) as usize;
                self.file
                    .seek(SeekFrom::Start(sector * step + head + within))?;
                self.file.read(&mut buf[..n])?
            }
        };
        self.pos += got as u64;
        Ok(got)
    }
}

impl Seek for Disc {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let Some((step, _)) = self.raw else {
            self.pos = self.file.seek(to)?;
            return Ok(self.pos);
        };
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
            SeekFrom::End(d) => {
                let len = self.file.metadata()?.len() / step * SECTOR;
                len.checked_add_signed(d)
            }
        };
        self.pos = pos.ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before start")
        })?;
        Ok(self.pos)
    }
}

/// What the descriptors in sectors 16..32 announce.
#[derive(Default)]
struct Recognition {
    iso: bool,
    udf: bool,
}

impl Recognition {
    fn note(&mut self, sector: &[u8]) {
        match sector.get(1..6) {
            Some(b"CD001") => self.iso = true,
            Some(b"BEA01") | Some(b"NSR02") | Some(b"NSR03") => self.udf = true,
            _ => {}
        }
    }
}

/// True when `head` (the start of a file, ideally 32 sectors) has an ISO 9660
/// or UDF volume descriptor in sectors 16 to 31.
pub fn is_iso(head: &[u8]) -> bool {
    let mut r = Recognition::default();
    for n in 16..32usize {
        if let Some(s) = head.get(n * SECTOR as usize..n * SECTOR as usize + 6) {
            r.note(s);
        }
    }
    r.iso || r.udf
}

/// Checks the start of a file on disk for an ISO 9660 or UDF volume
/// descriptor.
pub fn is_iso_file(path: impl AsRef<Path>) -> bool {
    let mut f = match Disc::open(path.as_ref()) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut r = Recognition::default();
    let mut buf = [0u8; 6];
    for n in 16..32u64 {
        if f.seek(SeekFrom::Start(n * SECTOR)).is_err() || f.read_exact(&mut buf).is_err() {
            break;
        }
        r.note(&buf);
    }
    r.iso || r.udf
}

/// One file or directory in the image.
#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub is_dir: bool,
    /// (byte offset in the image, length) of each piece, in order.
    pub extents: Vec<(u64, u64)>,
    /// Indices into [`Image::nodes`]; empty for files.
    pub children: Vec<usize>,
}

impl Node {
    pub fn size(&self) -> u64 {
        self.extents.iter().map(|e| e.1).sum()
    }
}

/// An opened image: its path and file tree. Node 0 is the root.
#[derive(Debug)]
pub struct Image {
    path: PathBuf,
    pub nodes: Vec<Node>,
    /// True when the tree came from the Joliet volume.
    pub joliet: bool,
    /// True when the tree came from the UDF volume.
    pub udf: bool,
}

impl Image {
    pub fn open(path: impl AsRef<Path>) -> Result<Image> {
        let path = path.as_ref().to_path_buf();
        let mut file = Disc::open(&path)?;
        let mut sector = vec![0u8; SECTOR as usize];
        let mut primary = None;
        let mut joliet = None;
        let mut found = Recognition::default();
        let mut iso_done = false;
        for n in 16..256u64 {
            file.seek(SeekFrom::Start(n * SECTOR))?;
            if file.read_exact(&mut sector).is_err() {
                break;
            }
            if n < 32 {
                found.note(&sector);
            } else if iso_done || &sector[1..6] != b"CD001" {
                break;
            }
            if iso_done || &sector[1..6] != b"CD001" {
                continue;
            }
            match sector[0] {
                1 if primary.is_none() => primary = Some(sector[156..190].to_vec()),
                2 if is_joliet_escape(&sector[88..91]) && joliet.is_none() => {
                    joliet = Some(sector[156..190].to_vec())
                }
                255 => iso_done = true,
                _ => {}
            }
        }
        if joliet.is_none() && found.udf {
            match udf::read_tree(&mut file) {
                Ok(nodes) => {
                    return Ok(Image {
                        path,
                        nodes,
                        joliet: false,
                        udf: true,
                    })
                }
                Err(e) if primary.is_none() => return Err(e),
                Err(_) => {}
            }
        }
        let (root, is_joliet) = match (joliet, primary) {
            (Some(r), _) => (r, true),
            (None, Some(r)) => (r, false),
            (None, None) => return Err(Error::Signature("ISO 9660")),
        };
        let rec = Record::parse(&root, 0, is_joliet)?.ok_or(Error::Signature("ISO 9660"))?;
        let mut image = Image {
            path,
            nodes: vec![Node {
                name: String::new(),
                is_dir: true,
                extents: vec![(rec.offset, rec.len)],
                children: Vec::new(),
            }],
            joliet: is_joliet,
            udf: false,
        };
        let mut seen = HashSet::new();
        image.read_dir(&mut file, 0, &mut seen, 0)?;
        Ok(image)
    }

    fn read_dir(
        &mut self,
        file: &mut Disc,
        node: usize,
        seen: &mut HashSet<u64>,
        depth: usize,
    ) -> Result<()> {
        let (offset, len) = self.nodes[node].extents[0];
        if depth > 64 || !seen.insert(offset) {
            return Err(Error::Invalid(format!(
                "ISO 9660 directory at {offset:#x} loops back"
            )));
        }
        if len > 64 << 20 {
            return Err(Error::Invalid(format!(
                "ISO 9660 directory at {offset:#x} is {len} bytes"
            )));
        }
        let mut data = vec![0u8; len as usize];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut data)?;
        let mut pos = 0;
        let mut children: Vec<usize> = Vec::new();
        // A multi-extent file whose last piece is still to come.
        let mut open_file: Option<usize> = None;
        while pos < data.len() {
            let rec = match Record::parse(&data, pos, self.joliet)? {
                Some(r) => r,
                None => {
                    // Records never cross a sector; zeros pad to the next.
                    pos = (pos / SECTOR as usize + 1) * SECTOR as usize;
                    continue;
                }
            };
            pos += rec.size;
            if rec.name.is_empty() {
                continue; // `.` and `..`
            }
            let index = match open_file {
                Some(i) if self.nodes[i].name == rec.name => {
                    self.nodes[i].extents.push((rec.offset, rec.len));
                    i
                }
                _ => {
                    self.nodes.push(Node {
                        name: rec.name.clone(),
                        is_dir: rec.is_dir,
                        extents: vec![(rec.offset, rec.len)],
                        children: Vec::new(),
                    });
                    children.push(self.nodes.len() - 1);
                    self.nodes.len() - 1
                }
            };
            open_file = rec.more.then_some(index);
        }
        self.nodes[node].children = children.clone();
        for c in children {
            if self.nodes[c].is_dir {
                self.read_dir(file, c, seen, depth + 1)?;
            }
        }
        Ok(())
    }

    /// The path of the image on disk.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Finds a child of directory `dir` by name, ignoring case.
    pub fn child(&self, dir: usize, name: &str) -> Option<usize> {
        self.nodes[dir]
            .children
            .iter()
            .copied()
            .find(|&c| names_match(&self.nodes[c].name, name))
    }

    /// Finds a node by path below directory `dir`, ignoring case and
    /// accepting `\` or `/` between parts.
    pub fn find_from(&self, dir: usize, path: &str) -> Option<usize> {
        let mut at = dir;
        for part in path
            .split(['/', '\\'])
            .filter(|p| !p.is_empty() && *p != ".")
        {
            if !self.nodes[at].is_dir {
                return None;
            }
            at = self.child(at, part)?;
        }
        Some(at)
    }

    /// Finds a node by path from the root.
    pub fn find(&self, path: &str) -> Option<usize> {
        self.find_from(0, path)
    }

    /// Opens a file for reading. Each call opens the image again, so
    /// readers do not share a position.
    pub fn open_file(&self, node: usize) -> Result<FileReader> {
        let n = &self.nodes[node];
        if n.is_dir {
            return Err(Error::Invalid(format!("{} is a directory", n.name)));
        }
        Ok(FileReader {
            file: Disc::open(&self.path)?,
            len: n.size(),
            extents: n.extents.clone(),
            pos: 0,
        })
    }
}

fn names_match(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

fn is_joliet_escape(esc: &[u8]) -> bool {
    matches!(esc, b"%/@" | b"%/C" | b"%/E")
}

/// One directory record.
struct Record {
    /// Bytes the record takes.
    size: usize,
    offset: u64,
    len: u64,
    is_dir: bool,
    /// Another extent of the same file follows.
    more: bool,
    /// Empty for `.` and `..`.
    name: String,
}

impl Record {
    /// `None` when the record length is zero (padding).
    fn parse(data: &[u8], at: usize, joliet: bool) -> Result<Option<Record>> {
        let size = data[at] as usize;
        if size == 0 {
            return Ok(None);
        }
        let rec = slice(data, at, size, "ISO 9660 directory record")?;
        if size < 34 {
            return Err(Error::Invalid(format!(
                "ISO 9660 directory record at {at:#x} is {size} bytes"
            )));
        }
        let ext_attr = rec[1] as u64;
        let lba = u32_at(rec, 2, "ISO 9660 extent")? as u64;
        let len = u32_at(rec, 10, "ISO 9660 size")? as u64;
        let flags = rec[25];
        if rec[26] != 0 || rec[27] != 0 {
            return Err(Error::Unsupported {
                what: "ISO 9660 interleaved file, unit size",
                value: rec[26] as u32,
            });
        }
        let name_len = rec[32] as usize;
        let raw = slice(rec, 33, name_len, "ISO 9660 name")?;
        let name = if raw == [0] || raw == [1] {
            String::new()
        } else if joliet {
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            strip_version(&String::from_utf16_lossy(&units)).to_string()
        } else {
            let s: String = raw.iter().map(|&b| b as char).collect();
            strip_version(&s).trim_end_matches('.').to_string()
        };
        Ok(Some(Record {
            size,
            offset: (lba + ext_attr) * SECTOR,
            len,
            is_dir: flags & 2 != 0,
            more: flags & 0x80 != 0,
            name,
        }))
    }
}

/// Drops a `;1` version suffix.
fn strip_version(name: &str) -> &str {
    match name.rfind(';') {
        Some(i) if name[i + 1..].bytes().all(|b| b.is_ascii_digit()) => &name[..i],
        _ => name,
    }
}

/// Reads one file of an image.
#[derive(Debug)]
pub struct FileReader {
    file: Disc,
    len: u64,
    extents: Vec<(u64, u64)>,
    pos: u64,
}

impl FileReader {
    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Read for FileReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut start = 0;
        for &(offset, len) in &self.extents {
            if self.pos < start + len {
                let within = self.pos - start;
                let n = (buf.len() as u64).min(len - within) as usize;
                self.file.seek(SeekFrom::Start(offset + within))?;
                let got = self.file.read(&mut buf[..n])?;
                self.pos += got as u64;
                return Ok(got);
            }
            start += len;
        }
        Ok(0)
    }
}

impl Seek for FileReader {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = pos.ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before start")
        })?;
        Ok(self.pos)
    }
}

/// Builds small images for tests in this crate and in the tools.
#[doc(hidden)]
pub mod build {
    const SECTOR: usize = 2048;

    /// A file or directory to put on the image.
    pub enum Item<'a> {
        File(&'a str, &'a [u8]),
        Dir(&'a str, Vec<Item<'a>>),
    }

    /// Writes an image with a primary volume (upper-case 8.3 names made
    /// from the given ones) and, when `joliet` is set, a Joliet volume
    /// with the names as given. Files longer than `max_extent` bytes are
    /// split into several extents.
    pub fn image(items: &[Item], joliet: bool, max_extent: usize) -> Vec<u8> {
        let mut out = vec![0u8; SECTOR * 20];
        let pvd_root = write_tree(&mut out, items, false, max_extent);
        let svd_root = joliet.then(|| write_tree(&mut out, items, true, max_extent));
        let mut vd = |n: usize, kind: u8, root: Option<(usize, usize)>, esc: &[u8]| {
            let s = &mut out[n * SECTOR..(n + 1) * SECTOR];
            s[0] = kind;
            s[1..6].copy_from_slice(b"CD001");
            s[6] = 1;
            s[88..88 + esc.len()].copy_from_slice(esc);
            if let Some((lba, len)) = root {
                s[156..190].copy_from_slice(&record(lba, len, true, false, &[0]));
            }
        };
        vd(16, 1, Some(pvd_root), b"");
        let mut next = 17;
        if let Some(root) = svd_root {
            vd(17, 2, Some(root), b"%/E");
            next = 18;
        }
        vd(next, 255, None, b"");
        out
    }

    fn record(lba: usize, len: usize, dir: bool, more: bool, name: &[u8]) -> Vec<u8> {
        let mut size = 33 + name.len();
        size += size % 2;
        let mut r = vec![0u8; size];
        r[0] = size as u8;
        r[2..6].copy_from_slice(&(lba as u32).to_le_bytes());
        r[6..10].copy_from_slice(&(lba as u32).to_be_bytes());
        r[10..14].copy_from_slice(&(len as u32).to_le_bytes());
        r[14..18].copy_from_slice(&(len as u32).to_be_bytes());
        r[25] = ((dir as u8) * 2) | ((more as u8) * 0x80);
        r[28] = 1;
        r[32] = name.len() as u8;
        r[33..33 + name.len()].copy_from_slice(name);
        r
    }

    fn encode(name: &str, joliet: bool, dir: bool) -> Vec<u8> {
        if joliet {
            name.encode_utf16().flat_map(u16::to_be_bytes).collect()
        } else {
            let mut s: String = name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '.' {
                        c.to_ascii_uppercase()
                    } else {
                        '_'
                    }
                })
                .collect();
            if !dir {
                s.push_str(";1");
            }
            s.into_bytes()
        }
    }

    fn pad(out: &mut Vec<u8>) {
        out.resize(out.len().div_ceil(SECTOR) * SECTOR, 0);
    }

    /// Writes a directory and everything below it; returns (lba, length).
    fn write_tree(out: &mut Vec<u8>, items: &[Item], joliet: bool, max: usize) -> (usize, usize) {
        let mut recs: Vec<Vec<u8>> = Vec::new();
        for item in items {
            match item {
                Item::File(name, data) => {
                    let pieces: Vec<&[u8]> = if data.is_empty() {
                        vec![&[][..]]
                    } else {
                        data.chunks(max).collect()
                    };
                    for (i, piece) in pieces.iter().enumerate() {
                        pad(out);
                        let lba = out.len() / SECTOR;
                        out.extend_from_slice(piece);
                        let more = i + 1 < pieces.len();
                        let n = encode(name, joliet, false);
                        recs.push(record(lba, piece.len(), false, more, &n));
                    }
                }
                Item::Dir(name, sub) => {
                    let (lba, len) = write_tree(out, sub, joliet, max);
                    recs.push(record(lba, len, true, false, &encode(name, joliet, true)));
                }
            }
        }
        // Lay records out so none crosses a sector, after `.` and `..`.
        let mut body = record(0, 0, true, false, &[0]);
        body.extend(record(0, 0, true, false, &[1]));
        for r in recs {
            if body.len() / SECTOR != (body.len() + r.len() - 1) / SECTOR {
                pad(&mut body);
            }
            body.extend(r);
        }
        pad(out);
        let lba = out.len() / SECTOR;
        let len = body.len().div_ceil(SECTOR) * SECTOR;
        body.resize(len, 0);
        // `.` points at itself.
        body[2..6].copy_from_slice(&(lba as u32).to_le_bytes());
        body[10..14].copy_from_slice(&(len as u32).to_le_bytes());
        out.extend(body);
        (lba, len)
    }
}

#[cfg(test)]
mod tests {
    use super::build::{image, Item};
    use super::*;
    use std::io::Write;

    fn write_temp(name: &str, data: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("bsxx-iso-{}-{name}", std::process::id()));
        File::create(&path).unwrap().write_all(data).unwrap();
        path
    }

    fn read_all(img: &Image, path: &str) -> Vec<u8> {
        let mut out = Vec::new();
        img.open_file(img.find(path).unwrap())
            .unwrap()
            .read_to_end(&mut out)
            .unwrap();
        out
    }

    #[test]
    fn joliet_names_and_nested_dirs() {
        let many: Vec<String> = (0..80).map(|i| format!("file{i:02}.txt")).collect();
        let mut sub: Vec<Item> = many.iter().map(|n| Item::File(n, b"x")).collect();
        sub.push(Item::File("背景.bsa", b"BSAr"));
        let data = image(
            &[
                Item::File("autorun.inf", b"[autorun]"),
                Item::Dir("Game Data", sub),
            ],
            true,
            1 << 20,
        );
        assert!(is_iso(&data));
        let path = write_temp("joliet.iso", &data);
        let img = Image::open(&path).unwrap();
        assert!(img.joliet);
        assert_eq!(read_all(&img, "AUTORUN.INF"), b"[autorun]");
        assert_eq!(read_all(&img, "game data\\背景.bsa"), b"BSAr");
        assert_eq!(read_all(&img, "Game Data/file79.txt"), b"x");
        let dir = img.find("Game Data").unwrap();
        assert_eq!(img.nodes[dir].children.len(), 81);
        assert!(img.find("Game Data/missing").is_none());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn primary_volume_only() {
        let data = image(
            &[Item::Dir("data", vec![Item::File("bsxx.dat", b"abc")])],
            false,
            1 << 20,
        );
        let path = write_temp("primary.iso", &data);
        let img = Image::open(&path).unwrap();
        assert!(!img.joliet);
        assert_eq!(img.nodes[img.find("data").unwrap()].children.len(), 1);
        assert_eq!(read_all(&img, "data/BSXX.DAT"), b"abc");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn multi_extent_file_reads_and_seeks() {
        let big: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let data = image(&[Item::File("big.bin", &big)], true, 3000);
        let path = write_temp("multi.iso", &data);
        let img = Image::open(&path).unwrap();
        let node = img.find("big.bin").unwrap();
        assert_eq!(img.nodes[node].extents.len(), 4);
        assert_eq!(read_all(&img, "big.bin"), big);
        let mut f = img.open_file(node).unwrap();
        assert_eq!(f.len(), 10_000);
        f.seek(SeekFrom::Start(2990)).unwrap();
        let mut buf = [0u8; 20];
        f.read_exact(&mut buf).unwrap();
        assert_eq!(&buf[..], &big[2990..3010]);
        f.seek(SeekFrom::End(-5)).unwrap();
        let mut tail = Vec::new();
        f.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, &big[9995..]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn raw_sectors() {
        let big: Vec<u8> = (0..9_000u32).map(|i| (i % 251) as u8).collect();
        let data = image(&[Item::File("bsxx.dat", &big)], true, 1 << 20);
        for (step, mode, head) in [(2352, 1u8, 16), (2448, 1, 16), (2352, 2, 24)] {
            let mut raw = Vec::new();
            for s in data.chunks(SECTOR as usize) {
                let at = raw.len();
                raw.resize(at + step, 0xAA);
                raw[at..at + 12].copy_from_slice(b"\0\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\0");
                raw[at + 15] = mode;
                raw[at + head..at + head + s.len()].copy_from_slice(s);
            }
            let path = write_temp(&format!("raw-{step}-{mode}.iso"), &raw);
            assert!(is_iso_file(&path));
            let img = Image::open(&path).unwrap();
            assert_eq!(read_all(&img, "bsxx.dat"), big);
            let mut f = img.open_file(img.find("bsxx.dat").unwrap()).unwrap();
            f.seek(SeekFrom::Start(4000)).unwrap();
            let mut part = [0u8; 200];
            f.read_exact(&mut part).unwrap();
            assert_eq!(&part[..], &big[4000..4200]);
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn rejects_non_images() {
        let path = write_temp("not.iso", &[0u8; 40000]);
        assert!(!is_iso_file(&path));
        assert!(matches!(Image::open(&path), Err(Error::Signature(_))));
        std::fs::remove_file(path).unwrap();
    }
}
