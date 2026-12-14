//! `bsxx.ini`: the small binary settings file in the game folder.
//!
//! Four zero-terminated UTF-16LE strings, then four bytes and two u16
//! (their meaning is not known; see `docs/saves.md`). The strings are the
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
}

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
        Ok(Ini {
            id: next("ini game id")?,
            title: next("ini title")?,
            given_name: next("ini given name")?,
            family_name: next("ini family name")?,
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
    }

    #[test]
    fn a_short_file_is_an_error() {
        let mut d = utf16z("a");
        d.extend(utf16z("b"));
        assert!(Ini::parse(&d).is_err());
    }
}
