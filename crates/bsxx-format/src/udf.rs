//! UDF file trees (ECMA-167 / OSTA UDF), read through the 2048-byte
//! sectors of a disc image. Used by [`crate::iso`] for the long names that
//! package discs keep only in their UDF tree. Public.
//!
//! Supported: the anchor at sector 256, the main volume descriptor sequence
//! (falling back to the reserve one), plain partition maps (sparable maps
//! are read as plain ones), File Entries and Extended File Entries with
//! short, long and embedded data, names in 8-bit or UCS-2 form. Metadata
//! and virtual partitions are not read.

use crate::bytes::{slice, u16_at, u32_at};
use crate::iso::Node;
use crate::{Error, Result};
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const SECTOR: u64 = 2048;

const TAG_PD: u16 = 5;
const TAG_LVD: u16 = 6;
const TAG_TERMINATOR: u16 = 8;
const TAG_AED: u16 = 258;
const TAG_FSD: u16 = 256;
const TAG_FID: u16 = 257;
const TAG_FE: u16 = 261;
const TAG_EFE: u16 = 266;

/// Reads the whole tree. Node 0 is the root.
pub(crate) fn read_tree(file: &mut File) -> Result<Vec<Node>> {
    let mut udf = Udf {
        file,
        partitions: Vec::new(),
    };
    let root = udf.find_root()?;
    let mut nodes = vec![Node {
        name: String::new(),
        is_dir: true,
        extents: Vec::new(),
        children: Vec::new(),
    }];
    let mut seen = HashSet::new();
    udf.read_dir(&mut nodes, 0, root, &mut seen, 0)?;
    Ok(nodes)
}

/// Where an entry sits: partition map index and logical block.
#[derive(Clone, Copy)]
struct Icb {
    part: usize,
    block: u32,
}

struct Udf<'a> {
    file: &'a mut File,
    /// Byte offset of the start of each partition map entry.
    partitions: Vec<u64>,
}

struct Entry {
    extents: Vec<(u64, u64)>,
}

fn tag_of(sector: &[u8]) -> u16 {
    u16::from_le_bytes([sector[0], sector[1]])
}

impl Udf<'_> {
    fn sector(&mut self, offset: u64) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; SECTOR as usize];
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(&mut buf)?;
        Ok(buf)
    }

    fn offset(&self, part: usize, block: u32) -> Result<u64> {
        let start = self
            .partitions
            .get(part)
            .ok_or_else(|| Error::Invalid(format!("UDF partition reference {part} unknown")))?;
        Ok(start + block as u64 * SECTOR)
    }

    /// Reads the volume descriptors and returns the root directory.
    fn find_root(&mut self) -> Result<Icb> {
        let avdp = self.sector(256 * SECTOR)?;
        if tag_of(&avdp) != 2 {
            return Err(Error::Invalid("UDF anchor descriptor missing".into()));
        }
        let mut last = None;
        for at in [16, 24] {
            let len = u32_at(&avdp, at, "UDF sequence length")? as u64;
            let loc = u32_at(&avdp, at + 4, "UDF sequence location")? as u64;
            match self.read_sequence(loc, len) {
                Ok(root) => return Ok(root),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap())
    }

    fn read_sequence(&mut self, loc: u64, len: u64) -> Result<Icb> {
        // (partition number, start byte) of each descriptor, in order.
        let mut pds: Vec<(u16, u64)> = Vec::new();
        let mut lvd = None;
        for i in 0..(len / SECTOR).min(256) {
            let s = self.sector((loc + i) * SECTOR)?;
            match tag_of(&s) {
                TAG_PD => {
                    let number = u16_at(&s, 22, "UDF partition number")?;
                    let start = u32_at(&s, 188, "UDF partition start")? as u64 * SECTOR;
                    pds.push((number, start));
                }
                TAG_LVD if lvd.is_none() => lvd = Some(s),
                TAG_TERMINATOR => break,
                0 => break,
                _ => {}
            }
        }
        let lvd = lvd.ok_or_else(|| Error::Invalid("UDF has no logical volume".into()))?;
        let block = u32_at(&lvd, 212, "UDF block size")?;
        if block as u64 != SECTOR {
            return Err(Error::Unsupported {
                what: "UDF block size",
                value: block,
            });
        }
        let maps_len = u32_at(&lvd, 264, "UDF map table length")? as usize;
        let count = u32_at(&lvd, 268, "UDF map count")?;
        let maps = slice(&lvd, 440, maps_len, "UDF partition maps")?;
        self.partitions.clear();
        let mut at = 0;
        for _ in 0..count {
            let kind = *maps.get(at).ok_or(Error::Truncated {
                what: "UDF partition map",
                offset: at,
            })?;
            let size = *maps.get(at + 1).ok_or(Error::Truncated {
                what: "UDF partition map",
                offset: at,
            })? as usize;
            let (number, ok) = match kind {
                1 => (u16_at(maps, at + 4, "UDF partition map")?, true),
                2 => {
                    let id = slice(maps, at + 4, 32, "UDF partition map")?;
                    let number = u16_at(maps, at + 38, "UDF partition map")?;
                    (number, id.starts_with(b"*UDF Sparable"))
                }
                _ => (0, false),
            };
            if !ok {
                // Metadata and virtual partitions stay unreadable; an
                // entry that points into one fails when it is used.
                self.partitions.push(u64::MAX / 2);
            } else {
                let start = pds
                    .iter()
                    .rev()
                    .find(|p| p.0 == number)
                    .ok_or_else(|| Error::Invalid(format!("UDF partition {number} missing")))?
                    .1;
                self.partitions.push(start);
            }
            if size == 0 {
                return Err(Error::Invalid("UDF partition map of size 0".into()));
            }
            at += size;
        }
        // The File Set Descriptor is a long_ad at 248.
        let fsd_part = u16_at(&lvd, 252 + 4, "UDF file set")? as usize;
        let fsd_block = u32_at(&lvd, 252, "UDF file set")?;
        let fsd = self.sector(self.offset(fsd_part, fsd_block)?)?;
        if tag_of(&fsd) != TAG_FSD {
            return Err(Error::Invalid("UDF file set descriptor missing".into()));
        }
        Ok(Icb {
            part: u16_at(&fsd, 400 + 8, "UDF root")? as usize,
            block: u32_at(&fsd, 400 + 4, "UDF root")?,
        })
    }

    /// Reads a File Entry or Extended File Entry and works out where its
    /// data lies.
    fn entry(&mut self, icb: Icb) -> Result<Entry> {
        let at = self.offset(icb.part, icb.block)?;
        let s = self.sector(at)?;
        let (ea_at, info_at) = match tag_of(&s) {
            TAG_FE => (168, 176),
            TAG_EFE => (208, 216),
            other => {
                return Err(Error::Invalid(format!(
                    "UDF entry at {at:#x} has tag {other}"
                )))
            }
        };
        let flags = u16_at(&s, 34, "UDF ICB flags")?;
        let info_len = u64::from_le_bytes(s[56..64].try_into().unwrap());
        let ea_len = u32_at(&s, ea_at, "UDF attribute length")? as usize;
        let ad_len = u32_at(&s, ea_at + 4, "UDF descriptor length")? as usize;
        let ads_at = info_at + ea_len;
        let ads = slice(&s, ads_at, ad_len, "UDF allocation descriptors")?;
        let mut extents = Vec::new();
        match flags & 7 {
            3 => extents.push((at + ads_at as u64, ad_len as u64)),
            0 | 1 => self.collect(icb.part, flags & 7 == 1, ads, &mut extents)?,
            n => {
                return Err(Error::Unsupported {
                    what: "UDF allocation type",
                    value: n as u32,
                })
            }
        }
        // The last block is padded; the file ends at the information length.
        let mut left = info_len;
        for e in &mut extents {
            e.1 = e.1.min(left);
            left -= e.1;
        }
        extents.retain(|e| e.1 > 0);
        Ok(Entry { extents })
    }

    /// Turns allocation descriptors into byte extents, following
    /// continuation blocks.
    fn collect(
        &mut self,
        part: usize,
        long: bool,
        ads: &[u8],
        out: &mut Vec<(u64, u64)>,
    ) -> Result<()> {
        let step = if long { 16 } else { 8 };
        let mut part = part;
        for ad in ads.chunks_exact(step) {
            let word = u32_at(ad, 0, "UDF extent length")?;
            let len = (word & 0x3FFF_FFFF) as u64;
            let block = u32_at(ad, 4, "UDF extent location")?;
            if long {
                part = u16_at(ad, 8, "UDF extent partition")? as usize;
            }
            if len == 0 {
                break;
            }
            match word >> 30 {
                0 => out.push((self.offset(part, block)?, len)),
                3 => {
                    let at = self.offset(part, block)?;
                    let s = self.sector(at)?;
                    if tag_of(&s) != TAG_AED {
                        return Err(Error::Invalid("UDF continuation block missing".into()));
                    }
                    let n = u32_at(&s, 20, "UDF continuation length")? as usize;
                    let more = slice(&s, 24, n, "UDF continuation")?.to_vec();
                    self.collect(part, long, &more, out)?;
                }
                kind => {
                    return Err(Error::Unsupported {
                        what: "UDF extent type",
                        value: kind,
                    })
                }
            }
        }
        Ok(())
    }

    fn read_dir(
        &mut self,
        nodes: &mut Vec<Node>,
        node: usize,
        icb: Icb,
        seen: &mut HashSet<u64>,
        depth: usize,
    ) -> Result<()> {
        let at = self.offset(icb.part, icb.block)?;
        if depth > 64 || !seen.insert(at) {
            return Err(Error::Invalid(format!(
                "UDF directory at {at:#x} loops back"
            )));
        }
        let entry = self.entry(icb)?;
        nodes[node].extents = entry.extents.clone();
        let size: u64 = entry.extents.iter().map(|e| e.1).sum();
        if size > 64 << 20 {
            return Err(Error::Invalid(format!(
                "UDF directory at {at:#x} is {size} bytes"
            )));
        }
        let mut data = Vec::with_capacity(size as usize);
        for &(offset, len) in &entry.extents {
            let start = data.len();
            data.resize(start + len as usize, 0);
            self.file.seek(SeekFrom::Start(offset))?;
            self.file.read_exact(&mut data[start..])?;
        }
        let mut children = Vec::new();
        let mut pos = 0;
        while pos + 38 <= data.len() {
            if u16::from_le_bytes([data[pos], data[pos + 1]]) != TAG_FID {
                break;
            }
            let flags = data[pos + 18];
            let name_len = data[pos + 19] as usize;
            let part = u16_at(&data, pos + 20 + 8, "UDF entry")? as usize;
            let block = u32_at(&data, pos + 20 + 4, "UDF entry")?;
            let impl_len = u16_at(&data, pos + 36, "UDF entry")? as usize;
            let raw = slice(&data, pos + 38 + impl_len, name_len, "UDF name")?;
            pos += (38 + impl_len + name_len + 3) & !3;
            if flags & 0x0C != 0 {
                continue; // deleted or parent
            }
            let child = Icb { part, block };
            let name = decode_name(raw);
            if flags & 2 != 0 {
                nodes.push(Node {
                    name,
                    is_dir: true,
                    extents: Vec::new(),
                    children: Vec::new(),
                });
                let index = nodes.len() - 1;
                children.push(index);
                self.read_dir(nodes, index, child, seen, depth + 1)?;
            } else {
                let e = self.entry(child)?;
                nodes.push(Node {
                    name,
                    is_dir: false,
                    extents: e.extents,
                    children: Vec::new(),
                });
                children.push(nodes.len() - 1);
            }
        }
        nodes[node].children = children;
        Ok(())
    }
}

/// An OSTA compressed Unicode name: the first byte is 8 (one byte per
/// character) or 16 (UCS-2, big endian).
fn decode_name(raw: &[u8]) -> String {
    match raw.split_first() {
        Some((8 | 254, rest)) => rest.iter().map(|&b| b as char).collect(),
        Some((16 | 255, rest)) => {
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use crate::iso::{is_iso, is_iso_file, Image};
    use std::io::{Read, Write};

    const S: usize = 2048;

    fn tag(buf: &mut [u8], id: u16) {
        buf[..2].copy_from_slice(&id.to_le_bytes());
    }

    fn put_u32(buf: &mut [u8], at: usize, v: u32) {
        buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn fid(flags: u8, name: &[u8], block: u32) -> Vec<u8> {
        let mut r = vec![0u8; (38 + name.len() + 3) & !3];
        tag(&mut r, TAG_FID);
        r[18] = flags;
        r[19] = name.len() as u8;
        put_u32(&mut r, 24, block);
        r[38..38 + name.len()].copy_from_slice(name);
        r
    }

    /// File entry at `block` (partition relative) with the given type,
    /// flags and descriptors.
    fn entry(img: &mut [u8], block: usize, kind: u8, flags: u16, info: u64, ads: &[u8]) {
        let s = &mut img[(block + 100) * S..(block + 101) * S];
        tag(s, TAG_FE);
        s[27] = kind;
        s[34..36].copy_from_slice(&flags.to_le_bytes());
        s[56..64].copy_from_slice(&info.to_le_bytes());
        put_u32(s, 172, ads.len() as u32);
        s[176..176 + ads.len()].copy_from_slice(ads);
    }

    fn short_ad(len: u32, block: u32) -> Vec<u8> {
        let mut v = len.to_le_bytes().to_vec();
        v.extend(block.to_le_bytes());
        v
    }

    /// Partition starts at sector 100. Blocks: 0 FSD, 1 root entry, 2 root
    /// data, 3 "Long Name.bsa" entry, 4 its data (two extents, 5 too),
    /// 6 "tiny.txt" entry (embedded), 7 "Sub" entry, 8 Sub data.
    fn udf_image() -> Vec<u8> {
        let mut img = vec![0u8; 120 * S];
        img[17 * S + 1..17 * S + 6].copy_from_slice(b"BEA01");
        img[18 * S + 1..18 * S + 6].copy_from_slice(b"NSR02");
        img[19 * S + 1..19 * S + 6].copy_from_slice(b"TEA01");
        img.resize(260 * S, 0);
        // AVDP: main sequence at sector 30, 4 sectors.
        {
            let s = &mut img[256 * S..257 * S];
            tag(s, 2);
            put_u32(s, 16, 4 * S as u32);
            put_u32(s, 20, 30);
        }
        {
            let s = &mut img[30 * S..31 * S];
            tag(s, TAG_PD);
            s[22..24].copy_from_slice(&7u16.to_le_bytes());
            put_u32(s, 188, 100);
        }
        {
            let s = &mut img[31 * S..32 * S];
            tag(s, TAG_LVD);
            put_u32(s, 212, S as u32);
            put_u32(s, 264, 6);
            put_u32(s, 268, 1);
            // FSD at partition 0, block 0 (long_ad at 248).
            s[440..446].copy_from_slice(&[1, 6, 1, 0, 7, 0]);
        }
        tag(&mut img[32 * S..33 * S], TAG_TERMINATOR);
        tag(&mut img[(100) * S..101 * S], TAG_FSD);
        // Root directory ICB: long_ad at 400 -> block 1.
        put_u32(&mut img[100 * S..101 * S], 404, 1);
        // Root data: parent, a deleted entry, three files and a dir.
        let mut dir = fid(8 | 2, b"", 1);
        dir.extend(fid(4, &[8, b'x'], 3));
        let mut ucs = vec![16u8];
        for u in "Long Name.bsa".encode_utf16() {
            ucs.extend(u.to_be_bytes());
        }
        dir.extend(fid(0, &ucs, 3));
        let mut tiny = vec![8u8];
        tiny.extend(b"tiny.txt");
        dir.extend(fid(0, &tiny, 6));
        dir.extend(fid(2, &[8, b'S', b'u', b'b'], 7));
        entry(
            &mut img,
            1,
            4,
            0,
            dir.len() as u64,
            &short_ad(dir.len() as u32, 2),
        );
        img[102 * S..102 * S + dir.len()].copy_from_slice(&dir);
        // Sub holds one file that shares the long file's entry.
        let mut sub = fid(8 | 2, b"", 1);
        let mut inner = vec![8u8];
        inner.extend(b"again.bin");
        sub.extend(fid(0, &inner, 3));
        entry(
            &mut img,
            7,
            4,
            0,
            sub.len() as u64,
            &short_ad(sub.len() as u32, 8),
        );
        img[108 * S..108 * S + sub.len()].copy_from_slice(&sub);
        // The long file: 3000 bytes in two extents (blocks 4 and 5).
        let mut ads = short_ad(2048, 4);
        ads.extend(short_ad(2048, 5));
        entry(&mut img, 3, 5, 0, 3000, &ads);
        for i in 0..3000usize {
            img[104 * S + i] = (i % 251) as u8;
        }
        // Embedded file.
        entry(&mut img, 6, 5, 3, 5, b"hello");
        img
    }

    const TAG_PD: u16 = super::TAG_PD;
    const TAG_LVD: u16 = super::TAG_LVD;
    const TAG_TERMINATOR: u16 = super::TAG_TERMINATOR;
    const TAG_FSD: u16 = super::TAG_FSD;
    const TAG_FID: u16 = super::TAG_FID;
    const TAG_FE: u16 = super::TAG_FE;

    fn write_temp(name: &str, data: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("bsxx-udf-{}-{name}", std::process::id()));
        std::fs::File::create(&path)
            .unwrap()
            .write_all(data)
            .unwrap();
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
    fn udf_only_image() {
        let data = udf_image();
        assert!(is_iso(&data));
        let path = write_temp("only.iso", &data);
        assert!(is_iso_file(&path));
        let img = Image::open(&path).unwrap();
        assert!(img.udf && !img.joliet);
        assert_eq!(img.nodes[0].children.len(), 3); // no parent, no deleted
        let long = read_all(&img, "long name.BSA");
        let want: Vec<u8> = (0..3000usize).map(|i| (i % 251) as u8).collect();
        assert_eq!(long, want);
        assert_eq!(
            img.nodes[img.find("Long Name.bsa").unwrap()].extents.len(),
            2
        );
        assert_eq!(read_all(&img, "tiny.txt"), b"hello");
        assert_eq!(read_all(&img, "sub\\again.bin"), want);
        assert!(img.find("x").is_none());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn udf_preferred_over_primary_volume() {
        use crate::iso::build::{image, Item};
        let mut data = image(&[Item::File("short.bin", b"abc")], false, 1 << 20);
        // Bridge: the extra descriptors follow the ISO terminator at 17.
        let udf = udf_image();
        data.resize(260 * S, 0);
        data[18 * S..19 * S].copy_from_slice(&udf[17 * S..18 * S]);
        data[19 * S..20 * S].copy_from_slice(&udf[18 * S..19 * S]);
        data[256 * S..257 * S].copy_from_slice(&udf[256 * S..257 * S]);
        data[30 * S..33 * S].copy_from_slice(&udf[30 * S..33 * S]);
        data[100 * S..].copy_from_slice(&udf[100 * S..260 * S]);
        let path = write_temp("bridge.iso", &data);
        let img = Image::open(&path).unwrap();
        assert!(img.udf);
        assert!(img.find("Long Name.bsa").is_some());
        assert!(img.find("short.bin").is_none());
        std::fs::remove_file(path).unwrap();
    }
}
