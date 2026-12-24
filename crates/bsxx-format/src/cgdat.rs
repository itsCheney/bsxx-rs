//! `cg.dat`: the list of CG pictures of the gallery.
//!
//! All numbers are little-endian.
//!
//! | Part | Content |
//! | --- | --- |
//! | header | u32 mode (0 in the data checked: picture indices are u16), u8 page count |
//! | per page | u8 CG count, then the CGs |
//! | per CG | u16 reserved, u8 variant count, then the variants |
//! | per variant | u8 flag, u8 n and n u16 picture indices, u8 m and m groups of (u8 k, k u16 indices) |
//! | names | u16 count, then that many zero-terminated UTF-16LE names |
//!
//! The file of the 2012 engine has no mode and no reserved u16, and its
//! picture indices are u32.
//!
//! A variant is one finished picture of a CG: the pictures it lists are
//! drawn on top of each other in order. The indices point into the name
//! list. The seen flags of `common.dat` have one byte per name; a variant is
//! unlocked once all its names are seen, a CG once one of its variants is.
//! A name that starts with `*` counts as seen always.

use crate::bytes::{u16_at, u32_at, u8_at, Error};
use crate::Result;

/// One finished picture of a CG.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Variant {
    /// Byte before the picture list; its use is not known.
    pub flag: u8,
    /// Indices into [`CgDat::names`], in drawing order.
    pub images: Vec<u16>,
    /// The second picture groups (empty in the data checked).
    pub groups: Vec<Vec<u16>>,
}

/// A CG: its variants in order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cg {
    pub variants: Vec<Variant>,
}

/// The parsed file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CgDat {
    /// CGs by page.
    pub pages: Vec<Vec<Cg>>,
    pub names: Vec<String>,
}

impl CgDat {
    /// Parses the file; all of it must be used.
    pub fn parse(data: &[u8]) -> Result<CgDat> {
        // A file of 2012 starts with its page count.
        let old = u32_at(data, 0, "cg.dat mode")? != 0;
        let mut at = if old { 0 } else { 4 };
        let page_count = u8_at(data, at, "cg.dat page count")? as usize;
        at += 1;
        let list = |at: &mut usize| -> Result<Vec<u16>> {
            let n = u8_at(data, *at, "cg.dat list length")? as usize;
            *at += 1;
            let mut v = Vec::with_capacity(n);
            for _ in 0..n {
                if old {
                    let i = u32_at(data, *at, "cg.dat index")?;
                    v.push(u16::try_from(i).map_err(|_| {
                        Error::Invalid(format!("cg.dat: picture index {i} is too large"))
                    })?);
                    *at += 4;
                } else {
                    v.push(u16_at(data, *at, "cg.dat index")?);
                    *at += 2;
                }
            }
            Ok(v)
        };
        let mut pages = Vec::with_capacity(page_count);
        for _ in 0..page_count {
            let n = u8_at(data, at, "cg.dat CG count")? as usize;
            at += 1;
            let mut cgs = Vec::with_capacity(n);
            for _ in 0..n {
                if !old {
                    // Reserved u16.
                    u16_at(data, at, "cg.dat CG")?;
                    at += 2;
                }
                let nv = u8_at(data, at, "cg.dat variant count")? as usize;
                at += 1;
                let mut variants = Vec::with_capacity(nv);
                for _ in 0..nv {
                    let flag = u8_at(data, at, "cg.dat variant")?;
                    at += 1;
                    let images = list(&mut at)?;
                    let m = u8_at(data, at, "cg.dat group count")? as usize;
                    at += 1;
                    let mut groups = Vec::with_capacity(m);
                    for _ in 0..m {
                        groups.push(list(&mut at)?);
                    }
                    variants.push(Variant {
                        flag,
                        images,
                        groups,
                    });
                }
                cgs.push(Cg { variants });
            }
            pages.push(cgs);
        }
        let name_count = u16_at(data, at, "cg.dat name count")? as usize;
        at += 2;
        let mut names = Vec::with_capacity(name_count);
        for _ in 0..name_count {
            let rest = data.get(at..).ok_or(Error::Truncated {
                what: "cg.dat name",
                offset: at,
            })?;
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            let end = at + units.len() * 2 + 2;
            if end > data.len() {
                return Err(Error::Truncated {
                    what: "cg.dat name",
                    offset: at,
                });
            }
            names.push(String::from_utf16_lossy(&units));
            at = end;
        }
        if at != data.len() {
            return Err(Error::Invalid(format!(
                "cg.dat has {} bytes after the names",
                data.len() - at
            )));
        }
        Ok(CgDat { pages, names })
    }

    /// Number of CGs over all pages.
    pub fn total(&self) -> usize {
        self.pages.iter().map(Vec::len).sum()
    }

    fn name_seen(&self, index: u16, seen: &[u8]) -> bool {
        match self.names.get(index as usize) {
            Some(n) if n.starts_with('*') => true,
            Some(_) => seen.get(index as usize).is_some_and(|&b| b != 0),
            None => false,
        }
    }

    /// Whether every picture of the variant is seen. A variant without
    /// pictures is never unlocked.
    pub fn variant_unlocked(&self, v: &Variant, seen: &[u8]) -> bool {
        !v.images.is_empty() && v.images.iter().all(|&i| self.name_seen(i, seen))
    }

    /// The variants of a CG that are unlocked, by index.
    pub fn unlocked_variants(&self, cg: &Cg, seen: &[u8]) -> Vec<usize> {
        (0..cg.variants.len())
            .filter(|&i| self.variant_unlocked(&cg.variants[i], seen))
            .collect()
    }

    /// Whether a CG is seen: one variant at least is unlocked.
    pub fn cg_seen(&self, cg: &Cg, seen: &[u8]) -> bool {
        cg.variants.iter().any(|v| self.variant_unlocked(v, seen))
    }

    /// Unlocked variants in percent of all variants (Read): the engine
    /// divides the two counts as doubles, multiplies by 100.0 and cuts the
    /// fraction, so 29 of 100 gives 28.
    pub fn percent(&self, seen: &[u8]) -> u32 {
        let variants = || self.pages.iter().flatten().flat_map(|c| &c.variants);
        let total = variants().count();
        let n = variants()
            .filter(|v| self.variant_unlocked(v, seen))
            .count();
        if n == 0 || total == 0 {
            return 0;
        }
        (n as f64 / total as f64 * 100.0) as u32
    }

    /// The entry a loaded picture marks as seen: the first one that is the
    /// name itself, or the name followed by a tag (`:s`, `:c`...) (Read).
    pub fn name_index(&self, name: &str) -> Option<usize> {
        self.names
            .iter()
            .position(|n| n == name || n.split_once(':').is_some_and(|(stem, _)| stem == name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build() -> Vec<u8> {
        let mut d = vec![0, 0, 0, 0];
        // Two pages: 2 CGs and 1 CG.
        d.push(2);
        let cg = |d: &mut Vec<u8>, variants: &[&[u16]]| {
            d.extend([0xFF, 0xFF, variants.len() as u8]);
            for v in variants {
                d.push(0);
                d.push(v.len() as u8);
                for i in *v {
                    d.extend(i.to_le_bytes());
                }
                d.push(0);
            }
        };
        d.push(2);
        cg(&mut d, &[&[0, 1], &[0, 2]]);
        cg(&mut d, &[&[3]]);
        d.push(1);
        cg(&mut d, &[&[4, 5]]);
        let names = ["a_p00", "a_f100", "a_f200", "*b", "c_p00", "c_f1:s"];
        d.extend((names.len() as u16).to_le_bytes());
        for n in names {
            for u in n.encode_utf16() {
                d.extend(u.to_le_bytes());
            }
            d.extend([0, 0]);
        }
        d
    }

    #[test]
    fn parses_the_form_of_2012() {
        // One page, one CG, two variants of two pictures.
        let mut d = vec![1, 1, 2];
        for v in [[0u32, 1], [0, 2]] {
            d.extend([0, 2]);
            v.iter().for_each(|i| d.extend(i.to_le_bytes()));
            d.push(0);
        }
        d.extend([3, 0]);
        for n in ["a", "b", "c"] {
            d.extend([n.as_bytes()[0], 0, 0, 0]);
        }
        let cg = CgDat::parse(&d).unwrap();
        assert_eq!(cg.pages[0][0].variants[1].images, vec![0, 2]);
        assert_eq!(cg.names, ["a", "b", "c"]);
        d.push(0);
        assert!(CgDat::parse(&d).is_err());
    }

    #[test]
    fn parses_pages_variants_and_names() {
        let cg = CgDat::parse(&build()).unwrap();
        assert_eq!(cg.pages.len(), 2);
        assert_eq!(cg.pages[0].len(), 2);
        assert_eq!(cg.total(), 3);
        assert_eq!(cg.pages[0][0].variants.len(), 2);
        assert_eq!(cg.pages[0][0].variants[1].images, vec![0, 2]);
        assert_eq!(cg.names[5], "c_f1:s");
        assert_eq!(cg.name_index("a_f200"), Some(2));
        // A tag of the list entry does not matter.
        assert_eq!(cg.name_index("c_f1"), Some(5));
        assert_eq!(cg.name_index("c_f1:s"), Some(5));
        assert_eq!(cg.name_index("c_f"), None);
    }

    #[test]
    fn rejects_trailing_bytes_and_cut_files() {
        let mut d = build();
        d.push(0);
        assert!(CgDat::parse(&d).is_err());
        let d = build();
        assert!(CgDat::parse(&d[..d.len() - 3]).is_err());
        let mut d = build();
        d[0] = 1;
        assert!(CgDat::parse(&d).is_err());
    }

    #[test]
    fn unlock_needs_every_name_of_a_variant() {
        let cg = CgDat::parse(&build()).unwrap();
        let mut seen = vec![0u8; cg.names.len()];
        let first = &cg.pages[0][0];
        assert!(!cg.cg_seen(first, &seen));
        seen[0] = 1;
        assert!(!cg.cg_seen(first, &seen));
        seen[1] = 1;
        assert_eq!(cg.unlocked_variants(first, &seen), vec![0]);
        seen[2] = 1;
        assert_eq!(cg.unlocked_variants(first, &seen), vec![0, 1]);
    }

    #[test]
    fn star_names_are_always_seen_and_percent_counts_variants() {
        let cg = CgDat::parse(&build()).unwrap();
        let mut seen = vec![0u8; cg.names.len()];
        // Only the variant of the second CG ("*b") is unlocked: 1 of 4.
        assert_eq!(cg.percent(&seen), 25);
        seen[4] = 1;
        seen[5] = 1;
        assert_eq!(cg.percent(&seen), 50);
        // A short flag array reads as not seen.
        assert_eq!(cg.percent(&[]), 25);
    }

    #[test]
    fn percent_cuts_the_double_product() {
        let one = |i: u16| Cg {
            variants: vec![Variant {
                flag: 0,
                images: vec![i],
                groups: vec![],
            }],
        };
        // 29 of 100 is 28.999... as a double times 100, so it gives 28.
        let cgs = (0..100).map(|n| one(u16::from(n >= 29))).collect();
        let d = CgDat {
            pages: vec![cgs],
            names: vec!["*a".into(), "b".into()],
        };
        assert_eq!(d.percent(&[]), 28);
    }
}
