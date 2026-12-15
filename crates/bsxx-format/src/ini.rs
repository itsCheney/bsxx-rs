//! `bsxx.ini`: the small binary settings file in the game folder.
//!
//! Four zero-terminated UTF-16LE strings, then four bytes and two u16
//! (see `docs/saves.md`; the first byte is the step of the log screen's wheel,
//! the others are not known). The strings are the
//! game id, the registry title, the hero's given name and the hero's family
//! name. The last two are what the message macros `\B` and `\A` stand for.
//! (Read: the engine reads the strings in this order; its defaults for the
//! last two are the words for "name" and "family name".)

use crate::{Error, Result};

/// The strings of a `bsxx.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ini {
    pub id: String,
    pub title: String,
    /// The text of `\B`.
    pub given_name: String,
    /// The text of `\A`.
    pub family_name: String,
    /// The four bytes after the strings (the engine keeps them in its
    /// system object; its defaults are 1, 3, 1, 0). The first is the number
    /// of entries the log screen scrolls on a wheel notch or a page key.
    pub bytes: [u8; 4],
}

/// The bytes the engine starts with when the file has none.
pub const DEFAULT_BYTES: [u8; 4] = [1, 3, 1, 0];

impl Ini {
    /// Reads the four strings. The bytes after them are ignored.
    pub fn parse(data: &[u8]) -> Result<Ini> {
        let mut at = 0usize;
        let mut next = |what: &'static str| -> Result<String> {
            let mut units = Vec::new();
            loop {
                let b = data
                    .get(at..at + 2)
                    .ok_or(Error::Truncated { what, offset: at })?;
                at += 2;
                let u = u16::from_le_bytes([b[0], b[1]]);
                if u == 0 {
                    break;
                }
                units.push(u);
            }
            Ok(String::from_utf16_lossy(&units))
        };
        let id = next("ini game id")?;
        let title = next("ini title")?;
        let given_name = next("ini given name")?;
        let family_name = next("ini family name")?;
        let mut bytes = DEFAULT_BYTES;
        if let Some(b) = data.get(at..at + 4) {
            bytes.copy_from_slice(b);
        }
        Ok(Ini {
            id,
            title,
            given_name,
            family_name,
            bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16z(s: &str) -> Vec<u8> {
        let mut v: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        v.extend([0, 0]);
        v
    }

    #[test]
    fn reads_four_strings_and_ignores_the_tail() {
        let mut d = Vec::new();
        for s in ["ID@X", "title", "Taro", "Yamada"] {
            d.extend(utf16z(s));
        }
        d.extend([1, 3, 1, 0, 0xD0, 0x07, 0, 0]);
        let i = Ini::parse(&d).unwrap();
        assert_eq!(i.id, "ID@X");
        assert_eq!(i.given_name, "Taro");
        assert_eq!(i.family_name, "Yamada");
        assert_eq!(i.bytes, [1, 3, 1, 0]);
    }

    #[test]
    fn the_four_bytes_follow_the_strings() {
        let mut d = Vec::new();
        for s in ["a", "b", "c", "d"] {
            d.extend(utf16z(s));
        }
        // Without them the engine's own defaults stand.
        assert_eq!(Ini::parse(&d).unwrap().bytes, DEFAULT_BYTES);
        d.extend([5, 6, 7, 8, 0, 0, 0, 0]);
        assert_eq!(Ini::parse(&d).unwrap().bytes, [5, 6, 7, 8]);
    }

    #[test]
    fn a_short_file_is_an_error() {
        let mut d = utf16z("a");
        d.extend(utf16z("b"));
        assert!(Ini::parse(&d).is_err());
    }
}
