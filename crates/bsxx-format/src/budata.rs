//! `buex_ds%02d.dat`: one stored arrangement of the museum's bu mode (the
//! data store screen).
//!
//! The file is a dump of the editor's state in fixed order, with the
//! section names written as plain ASCII between the parts (Read). All
//! numbers are little endian.
//!
//! | Part | Content |
//! | --- | --- |
//! | thumbnail | `w x h x 4` bytes; the size is not in the file (Read: the editor and the slot thumbnail both take it from the same two game-state fields), so the reader is told its length |
//! | backdrop | 4 bytes: a CG flag, then page, index, variant (Read: flag 1 asks the CG manager for page, index and variant; flag 0 is a plain picture, number page times the thumbnail count of a page plus index, in a name list of the game state, and the variant byte is cleared) |
//! | `--order--` | `u32 n`, then n characters: 3 words, `u32 m`, m words |
//! | `--mesgwnd--` | one word, then two text records |
//! | `--freemsg--` | `u32 n`, then n free messages: 2 words, 16 bytes, 2 words, a text record |
//! | `--buinfo--` | the option word, the three dress counters, `u32 g`, then g tables of `u32 n` and n bytes |
//!
//! A text record is seven words, then `u32 n` and n strings (each `u32`
//! length in UTF-16 units and the units).
//!
//! What the words stand for is mostly not known. The editor reads the first
//! one of each character entry as the kind of character and takes six words
//! per character as its switches (pose, view, undress level, outfit,
//! underwear, face; taken from the six switch rows of the layout, open:
//! docs/guesses.md), so the
//! types here keep the words as they are.

use crate::{Error, Result};

const ORDER: &[u8] = b"--order--";
const WINDOW: &[u8] = b"--mesgwnd--";
const FREE: &[u8] = b"--freemsg--";
const INFO: &[u8] = b"--buinfo--";

/// A character of the editor's order list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuCharacter {
    /// The words at offsets 0, 4 and 0xc of the character object.
    pub head: [u32; 3],
    /// One word per switch.
    pub switches: Vec<u32>,
}

/// A text object: seven words and a list of strings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuText {
    pub words: [u32; 7],
    pub lines: Vec<Vec<u16>>,
}

/// A free message: where it sits and its text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuFreeMessage {
    pub head: [u32; 2],
    pub rect: [u8; 16],
    pub tail: [u32; 2],
    pub text: BuText,
}

/// One stored arrangement.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuStore {
    pub thumbnail: Vec<u8>,
    pub backdrop: [u8; 4],
    pub characters: Vec<BuCharacter>,
    pub window_word: u32,
    pub window_text: [BuText; 2],
    pub free_messages: Vec<BuFreeMessage>,
    pub option_flags: u32,
    pub dress_counters: [u32; 3],
    pub dress_stage: Vec<Vec<u8>>,
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8]> {
        if n > self.data.len() - self.pos {
            return Err(Error::Truncated {
                what,
                offset: self.pos,
            });
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u32(&mut self, what: &'static str) -> Result<u32> {
        let b = self.take(4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A count of elements that each take at least `elem` bytes.
    fn count(&mut self, elem: usize, what: &'static str) -> Result<usize> {
        let at = self.pos;
        let n = self.u32(what)? as usize;
        if n.checked_mul(elem)
            .is_none_or(|b| b > self.data.len() - self.pos)
        {
            return Err(Error::Truncated { what, offset: at });
        }
        Ok(n)
    }

    fn words<const N: usize>(&mut self, what: &'static str) -> Result<[u32; N]> {
        let mut a = [0u32; N];
        for v in &mut a {
            *v = self.u32(what)?;
        }
        Ok(a)
    }

    fn mark(&mut self, name: &'static [u8], what: &'static str) -> Result<()> {
        if self.take(name.len(), what)? != name {
            return Err(Error::Invalid(format!("{what}: section name not found")));
        }
        Ok(())
    }

    fn text(&mut self) -> Result<BuText> {
        let words = self.words::<7>("text words")?;
        let n = self.count(4, "text lines")?;
        let lines = (0..n)
            .map(|_| {
                let len = self.count(2, "text line")?;
                Ok(self
                    .take(len * 2, "text line")?
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect())
            })
            .collect::<Result<_>>()?;
        Ok(BuText { words, lines })
    }
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn words(&mut self, w: &[u32]) {
        w.iter().for_each(|&v| self.u32(v));
    }

    fn text(&mut self, t: &BuText) {
        self.words(&t.words);
        self.u32(t.lines.len() as u32);
        for l in &t.lines {
            self.u32(l.len() as u32);
            l.iter()
                .for_each(|u| self.0.extend_from_slice(&u.to_le_bytes()));
        }
    }
}

impl BuStore {
    /// Reads a file whose thumbnail is `thumb_len` bytes long. The file must
    /// end where the last part ends.
    pub fn parse(data: &[u8], thumb_len: usize) -> Result<BuStore> {
        let mut r = Reader { data, pos: 0 };
        let thumbnail = r.take(thumb_len, "thumbnail")?.to_vec();
        let backdrop = <[u8; 4]>::try_from(r.take(4, "backdrop")?).unwrap_or_default();
        r.mark(ORDER, "order")?;
        let n = r.count(16, "characters")?;
        let characters = (0..n)
            .map(|_| {
                let head = r.words::<3>("character")?;
                let m = r.count(4, "switches")?;
                let switches = (0..m)
                    .map(|_| r.u32("switch"))
                    .collect::<Result<Vec<_>>>()?;
                Ok(BuCharacter { head, switches })
            })
            .collect::<Result<Vec<_>>>()?;
        r.mark(WINDOW, "message window")?;
        let window_word = r.u32("message window")?;
        let window_text = [r.text()?, r.text()?];
        r.mark(FREE, "free messages")?;
        let n = r.count(52, "free messages")?;
        let free_messages = (0..n)
            .map(|_| {
                let head = r.words::<2>("free message")?;
                let rect = <[u8; 16]>::try_from(r.take(16, "free message")?).unwrap_or_default();
                let tail = r.words::<2>("free message")?;
                let text = r.text()?;
                Ok(BuFreeMessage {
                    head,
                    rect,
                    tail,
                    text,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        r.mark(INFO, "dress state")?;
        let option_flags = r.u32("option word")?;
        let dress_counters = r.words::<3>("dress counters")?;
        let g = r.count(4, "dress tables")?;
        let dress_stage = (0..g)
            .map(|_| {
                let k = r.count(1, "dress table")?;
                Ok(r.take(k, "dress table")?.to_vec())
            })
            .collect::<Result<Vec<_>>>()?;
        if r.pos != data.len() {
            return Err(Error::Invalid(format!(
                "{} bytes after the dress state",
                data.len() - r.pos
            )));
        }
        Ok(BuStore {
            thumbnail,
            backdrop,
            characters,
            window_word,
            window_text,
            free_messages,
            option_flags,
            dress_counters,
            dress_stage,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.0.extend_from_slice(&self.thumbnail);
        w.0.extend_from_slice(&self.backdrop);
        w.0.extend_from_slice(ORDER);
        w.u32(self.characters.len() as u32);
        for c in &self.characters {
            w.words(&c.head);
            w.u32(c.switches.len() as u32);
            w.words(&c.switches);
        }
        w.0.extend_from_slice(WINDOW);
        w.u32(self.window_word);
        self.window_text.iter().for_each(|t| w.text(t));
        w.0.extend_from_slice(FREE);
        w.u32(self.free_messages.len() as u32);
        for m in &self.free_messages {
            w.words(&m.head);
            w.0.extend_from_slice(&m.rect);
            w.words(&m.tail);
            w.text(&m.text);
        }
        w.0.extend_from_slice(INFO);
        w.u32(self.option_flags);
        w.words(&self.dress_counters);
        w.u32(self.dress_stage.len() as u32);
        for t in &self.dress_stage {
            w.u32(t.len() as u32);
            w.0.extend_from_slice(t);
        }
        w.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> BuStore {
        BuStore {
            thumbnail: (0..2 * 2 * 4).map(|i| i as u8 * 7).collect(),
            backdrop: [1, 2, 3, 4],
            characters: vec![
                BuCharacter {
                    head: [1, 1, 0],
                    switches: vec![0, 1, 2, 3, 4, 5],
                },
                BuCharacter {
                    head: [2, 0, 9],
                    switches: vec![],
                },
            ],
            window_word: 3,
            window_text: [
                BuText::default(),
                BuText {
                    words: [1, 2, 3, 4, 5, 6, 7],
                    lines: vec![vec![0x41, 0x3042], vec![]],
                },
            ],
            free_messages: vec![BuFreeMessage {
                head: [10, 20],
                rect: [7; 16],
                tail: [1, 2],
                text: BuText {
                    words: [9; 7],
                    lines: vec![vec![0x42]],
                },
            }],
            option_flags: 0x8000_0001,
            dress_counters: [5, 6, 7],
            dress_stage: vec![vec![0, 1, 2], vec![], vec![3]],
        }
    }

    #[test]
    fn a_store_round_trips_byte_for_byte() {
        let s = sample();
        let bytes = s.to_bytes();
        let back = BuStore::parse(&bytes, 16).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.to_bytes(), bytes);
        // An empty arrangement too.
        let e = BuStore {
            thumbnail: vec![0; 16],
            ..Default::default()
        };
        let b = e.to_bytes();
        assert_eq!(BuStore::parse(&b, 16).unwrap().to_bytes(), b);
    }

    #[test]
    fn the_layout_is_the_documented_one() {
        let b = sample().to_bytes();
        assert_eq!(&b[16..20], &[1, 2, 3, 4]);
        assert_eq!(&b[20..29], b"--order--");
        assert_eq!(&b[29..33], &2u32.to_le_bytes());
        // The first character: three head words, six switches.
        assert_eq!(&b[33..37], &1u32.to_le_bytes());
        assert_eq!(&b[45..49], &6u32.to_le_bytes());
    }

    #[test]
    fn damaged_files_are_refused() {
        let b = sample().to_bytes();
        for cut in [0, 10, 25, b.len() - 1] {
            assert!(BuStore::parse(&b[..cut], 16).is_err(), "cut at {cut}");
        }
        let mut more = b.clone();
        more.push(0);
        assert!(BuStore::parse(&more, 16).is_err());
        let mut bad = b;
        bad[22] = b'x';
        assert!(BuStore::parse(&bad, 16).is_err());
    }
}
