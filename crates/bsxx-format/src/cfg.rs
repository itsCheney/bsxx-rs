//! `bsxx.cfg`: the game's settings, an INI style text file.
//!
//! Shift-JIS (CP932), CRLF. `[section]` lines, then `key = value` lines.
//! Keys may hold spaces (`line length`); keys and values are padded with
//! blanks or tabs. `;` starts a comment, also after a value. Section and key
//! names are compared exactly (the original's map compares wide characters
//! one by one), without the padding. A key given twice keeps its last value,
//! and a section named twice continues the first (Read).

use crate::expr::{self, Num};
use crate::Result;

/// A parsed `bsxx.cfg`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    sections: Vec<Section>,
}

/// One `[section]` with its entries in file order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Section {
    name: String,
    entries: Vec<(String, String)>,
}

impl Config {
    /// Parses the bytes of the file. Lines that are neither a section, a
    /// `key = value` line nor a comment are skipped, and so are entries
    /// before the first section (Read).
    pub fn parse(bytes: &[u8]) -> Result<Config> {
        let (text, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let mut sections: Vec<Section> = Vec::new();
        let mut cur: Option<usize> = None;
        for line in text.lines() {
            let line = line.split(';').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix('[') {
                let name = rest.split(']').next().unwrap_or("").trim();
                // Read: a section named twice continues the first one.
                let at = sections
                    .iter()
                    .position(|s| s.name == name)
                    .unwrap_or_else(|| {
                        sections.push(Section {
                            name: name.to_string(),
                            entries: Vec::new(),
                        });
                        sections.len() - 1
                    });
                cur = Some(at);
                continue;
            }
            let (Some(at), Some((k, v))) = (cur, line.split_once('=')) else {
                continue;
            };
            sections[at]
                .entries
                .push((k.trim().to_string(), v.trim().to_string()));
        }
        Ok(Config { sections })
    }

    /// The section of that name.
    pub fn section(&self, name: &str) -> Option<&Section> {
        let name = name.trim();
        self.sections.iter().find(|s| s.name == name)
    }

    /// The value of a key (the last when it repeats).
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.section(section)?.get(key)
    }

    /// All sections, in file order (a repeated section name comes once).
    pub fn sections(&self) -> impl Iterator<Item = &Section> {
        self.sections.iter()
    }
}

impl Section {
    /// The name as written.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Every `(key, value)` pair in file order, repeated keys included.
    pub fn entries(&self) -> &[(String, String)] {
        &self.entries
    }

    /// The value of a key. Read: when a key repeats, the last one counts
    /// (the original stores each line into a map, replacing the value).
    pub fn get(&self, key: &str) -> Option<&str> {
        let key = key.trim();
        self.entries
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// An integer value; sums and products (`182+68*9`), parentheses and
    /// `0x` numbers are evaluated. The engine's integer reader stops at the
    /// first thing it cannot take and keeps what it has read (Read), so
    /// `16.5` is 16. `None` when the key is missing or no integer starts the
    /// value.
    pub fn int(&self, key: &str) -> Option<i64> {
        int_of(self.get(key)?)
    }

    /// A number with a fraction allowed (`.125`).
    pub fn float(&self, key: &str) -> Option<f64> {
        match expr::eval(self.get(key)?)? {
            Num::Int(i) => Some(i as f64),
            Num::Float(f) => Some(f),
        }
    }

    /// A comma separated list, items trimmed. Empty when the key is missing
    /// or empty.
    pub fn list(&self, key: &str) -> Vec<&str> {
        match self.get(key) {
            Some(v) if !v.is_empty() => v.split(',').map(str::trim).collect(),
            _ => Vec::new(),
        }
    }

    /// The words of a value: runs of commas, spaces and tabs all divide it,
    /// so a list with a comma missing still gives its items. Empty when the
    /// key is missing or empty.
    pub fn words(&self, key: &str) -> Vec<&str> {
        self.get(key)
            .unwrap_or_default()
            .split([',', ' ', '\t'])
            .filter(|w| !w.is_empty())
            .collect()
    }

    /// A list whose items are integer expressions; an item that is not one
    /// is `None`.
    pub fn int_list(&self, key: &str) -> Vec<Option<i64>> {
        self.list(key).into_iter().map(int_of).collect()
    }
}

/// The integer a value text starts with, read as `Section::int` reads it:
/// sums, products, parentheses and `0x` numbers.
pub fn int_value(v: &str) -> Option<i64> {
    int_of(v)
}

fn int_of(v: &str) -> Option<i64> {
    if let Some(Num::Int(i)) = expr::eval(v) {
        return Some(i);
    }
    // The longest start of the value that is an integer expression.
    let ends: Vec<usize> = v.char_indices().map(|(i, _)| i).skip(1).collect();
    ends.into_iter()
        .rev()
        .find_map(|e| match expr::eval(&v[..e]) {
            Some(Num::Int(i)) => Some(i),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_keys_and_comments() {
        let c = Config::parse(
            b"; top\r\n[main window]\r\n\r\nwidth\t\t= 1024\r\nthumbnail ratio\t= .125\t; note\r\n\
              ;mask = 8\r\n[ other ]\r\nsum = 182+68*9\r\nlist = btn, 4, 25*3 ,x\r\nname = a\r\nName = b\r\n",
        )
        .unwrap();
        assert_eq!(c.get("main window", "width"), Some("1024"));
        let m = c.section("main window").unwrap();
        assert_eq!(m.int("width"), Some(1024));
        assert_eq!(int_of("16.5"), Some(16));
        assert_eq!(int_of("2+3.5"), Some(5));
        assert_eq!(int_of(".5"), None);
        assert_eq!(m.float("thumbnail ratio"), Some(0.125));
        assert_eq!(m.int("thumbnail ratio"), None);
        assert_eq!(m.entries().len(), 2);
        assert!(m.get("mask").is_none());
        let o = c.section("other").unwrap();
        assert_eq!(o.int("sum"), Some(794));
        assert_eq!(o.list("list"), ["btn", "4", "25*3", "x"]);
        assert_eq!(o.int_list("list"), [None, Some(4), Some(75), None]);
        assert!(o.list("none").is_empty());
        assert_eq!(o.words("list"), ["btn", "4", "25*3", "x"]);
        assert!(o.words("none").is_empty());
        // Repeated keys: all kept, the last is returned; names are exact.
        assert_eq!(o.entries().len(), 4);
        assert_eq!(o.get("name"), Some("a"));
        assert_eq!(o.get("Name"), Some("b"));
        assert!(c.section("MAIN WINDOW").is_none());
        assert!(m.get("WIDTH").is_none());
        let d = Config::parse(b"[a]\nk=1\nk=2\n").unwrap();
        assert_eq!(d.get("a", "k"), Some("2"));
        assert!(c.section("nope").is_none());
    }

    #[test]
    fn shift_jis_values() {
        // "[a]\nname = " then "ＭＳ" in Shift-JIS.
        let mut b = b"[a]\r\nname = ".to_vec();
        b.extend_from_slice(&[0x82, 0x6c, 0x82, 0x72]);
        let c = Config::parse(&b).unwrap();
        assert_eq!(c.get("a", "name"), Some("ＭＳ"));
    }

    #[test]
    fn repeated_section_continues() {
        let c = Config::parse(b"[a]\nx=1\n[b]\ny=2\n[a]\nz=3\n").unwrap();
        assert_eq!(c.section("a").unwrap().entries().len(), 2);
        assert_eq!(c.section("b").unwrap().entries().len(), 1);
    }
}
