//! Brace text files: `*_layout`, `*.layout`, `*.db`, `bgm_select`.
//!
//! UTF-8, CRLF. A file is one value, normally an object:
//!
//! - Objects `{ key: value ... }`; keys are bare names or quoted strings
//!   (`"` or `'`); the first of two equal keys is the one found.
//! - Arrays `[ ... ]`.
//! - Commas between members and items are optional.
//! - Values: quoted strings, integers, floats (`.5`), and arithmetic with
//!   `+ - * ( )` (`1024-(80+128)`).
//! - `;` starts a comment to the end of the line.

use crate::expr::{self, Num};
use crate::{Error, Result};

/// A value of a brace file.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    /// Members in file order.
    Map(Vec<(String, Value)>),
}

impl Value {
    /// Looks a member up by a dotted path (`main_menu.setting_bgv.pos`). A
    /// segment of digits indexes a list. Names are matched exactly.
    pub fn get(&self, path: &str) -> Option<&Value> {
        let mut v = self;
        for seg in path.split('.') {
            v = match v {
                Value::Map(m) => m.iter().find(|(k, _)| k == seg).map(|(_, v)| v)?,
                Value::List(l) => l.get(seg.parse::<usize>().ok()?)?,
                _ => return None,
            };
        }
        Some(v)
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// An integer or a float as a float.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&[(String, Value)]> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }

    /// A list of two integers as `(x, y)`.
    pub fn as_point(&self) -> Option<(i64, i64)> {
        match self.as_list()? {
            [a, b] => Some((a.as_i64()?, b.as_i64()?)),
            _ => None,
        }
    }

    /// A list of four integers as `(x, y, w, h)`.
    pub fn as_rect(&self) -> Option<(i64, i64, i64, i64)> {
        match self.as_list()? {
            [a, b, c, d] => Some((a.as_i64()?, b.as_i64()?, c.as_i64()?, d.as_i64()?)),
            _ => None,
        }
    }
}

/// Parses a brace file.
pub fn parse(bytes: &[u8]) -> Result<Value> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    let text =
        std::str::from_utf8(bytes).map_err(|_| Error::Invalid("brace file is not UTF-8".into()))?;
    let mut p = Parser {
        s: text.as_bytes(),
        at: 0,
    };
    let v = p.value()?;
    p.skip();
    if p.at != p.s.len() {
        return Err(p.err("text after the value"));
    }
    Ok(v)
}

/// The display names of `scene_name.db`: script label name to the title
/// shown under a save preview.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SceneNames {
    entries: Vec<(String, String)>,
}

impl SceneNames {
    /// Reads the file. Members whose value is not a string are skipped.
    pub fn parse(bytes: &[u8]) -> Result<SceneNames> {
        let v = parse(bytes)?;
        let map = v
            .as_map()
            .ok_or_else(|| Error::Invalid("scene name db is not an object".into()))?;
        let entries = map
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect();
        Ok(SceneNames { entries })
    }

    /// The name of a label; the whole label name is compared, case
    /// included.
    pub fn get(&self, label: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == label)
            .map(|(_, v)| v.as_str())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
}

fn skip(s: &[u8], at: &mut usize) {
    while let Some(&c) = s.get(*at) {
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => *at += 1,
            b';' => {
                while s.get(*at).is_some_and(|&c| c != b'\n') {
                    *at += 1;
                }
            }
            _ => break,
        }
    }
}

impl Parser<'_> {
    fn skip(&mut self) {
        skip(self.s, &mut self.at);
    }

    fn err(&self, what: &str) -> Error {
        let line = self.s[..self.at.min(self.s.len())]
            .iter()
            .filter(|&&c| c == b'\n')
            .count()
            + 1;
        Error::Invalid(format!("brace file: {what} (line {line})"))
    }

    fn value(&mut self) -> Result<Value> {
        self.skip();
        match self.s.get(self.at) {
            Some(b'{') => {
                self.at += 1;
                self.map()
            }
            Some(b'[') => {
                self.at += 1;
                self.list()
            }
            Some(b'"' | b'\'') => Ok(Value::Str(self.string()?)),
            Some(_) => match expr::parse(self.s, &mut self.at, skip) {
                Some(Num::Int(i)) => Ok(Value::Int(i)),
                Some(Num::Float(f)) => Ok(Value::Float(f)),
                None => Err(self.err("a value was expected")),
            },
            None => Err(self.err("the file ends where a value was expected")),
        }
    }

    fn comma(&mut self) {
        self.skip();
        if self.s.get(self.at) == Some(&b',') {
            self.at += 1;
        }
    }

    fn map(&mut self) -> Result<Value> {
        let mut out = Vec::new();
        loop {
            self.skip();
            match self.s.get(self.at) {
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Value::Map(out));
                }
                None => return Err(self.err("missing }")),
                _ => {}
            }
            let key =
                if matches!(self.s[self.at], b'"' | b'\'') {
                    self.string()?
                } else {
                    let start = self.at;
                    while self.s.get(self.at).is_some_and(|c| {
                        !c.is_ascii_whitespace() && !matches!(c, b':' | b'{' | b'}')
                    }) {
                        self.at += 1;
                    }
                    if start == self.at {
                        return Err(self.err("a key was expected"));
                    }
                    String::from_utf8_lossy(&self.s[start..self.at]).into_owned()
                };
            self.skip();
            if self.s.get(self.at) != Some(&b':') {
                return Err(self.err("missing : after a key"));
            }
            self.at += 1;
            let v = self.value()?;
            out.push((key, v));
            self.comma();
        }
    }

    fn list(&mut self) -> Result<Value> {
        let mut out = Vec::new();
        loop {
            self.skip();
            match self.s.get(self.at) {
                Some(b']') => {
                    self.at += 1;
                    return Ok(Value::List(out));
                }
                None => return Err(self.err("missing ]")),
                _ => {}
            }
            out.push(self.value()?);
            self.comma();
        }
    }

    /// A quoted string, in `"` or `'`. Read: the text between the quotes is
    /// kept as written; a backslash only keeps the next character (or the
    /// four after `\u`) from ending the string, and nothing is unescaped.
    fn string(&mut self) -> Result<String> {
        let quote = self.s[self.at];
        self.at += 1;
        let start = self.at;
        loop {
            let Some(&c) = self.s.get(self.at) else {
                return Err(self.err("a string is not closed"));
            };
            if c == quote {
                break;
            }
            if c == b'\\' {
                self.at += if self.s.get(self.at + 1) == Some(&b'u') {
                    5
                } else {
                    1
                };
            }
            self.at += 1;
        }
        let out = &self.s[start..self.at.min(self.s.len())];
        self.at += 1;
        String::from_utf8(out.to_vec()).map_err(|_| self.err("string is not UTF-8"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_objects_lists_and_arithmetic() {
        let v = parse(
            "\u{feff}{\r\n\tmenu: {\r\n\t\tbgv: { name:\"a_b\", max:4, pos:[424,  5] }\r\n\t\tback: { pos:[1024-(80+128), 2*3] ; c\r\n\t\t}\r\n\t}\r\n\
             \t; comment\r\n\tset: [\r\n\t\t[\"x\", \"y\"]\r\n\t\t[\"z\" \"w\"]\r\n\t]\r\n\
             \t\"L00_001\": \"あ\"\r\n\tratio: [.5 0.094, -3]\r\n}"
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(v.get("menu.bgv.name").and_then(Value::as_str), Some("a_b"));
        assert_eq!(v.get("menu.bgv.max").and_then(Value::as_i64), Some(4));
        assert_eq!(
            v.get("menu.bgv.pos").and_then(Value::as_point),
            Some((424, 5))
        );
        assert_eq!(v.get("menu.back.pos").unwrap().as_point(), Some((816, 6)));
        assert_eq!(v.get("set.1.0").and_then(Value::as_str), Some("z"));
        assert_eq!(v.get("set").unwrap().as_list().unwrap().len(), 2);
        assert_eq!(v.get("L00_001").and_then(Value::as_str), Some("あ"));
        let r = v.get("ratio").unwrap().as_list().unwrap();
        assert_eq!(r[0], Value::Float(0.5));
        assert_eq!(r[1].as_f64(), Some(0.094));
        assert_eq!(r[2], Value::Int(-3));
        assert!(v.get("menu.nope").is_none());
        assert_eq!(v.get("menu").unwrap().as_map().unwrap().len(), 2);
    }

    #[test]
    fn scene_names_by_label() {
        let db = "{\r\n\"L01_003\": \"A name\"\r\n\"L01_004\": \"Another\",\r\n}\r\n";
        let n = SceneNames::parse(db.as_bytes()).unwrap();
        assert_eq!(n.len(), 2);
        assert_eq!(n.get("L01_003"), Some("A name"));
        assert_eq!(n.get("L01_004"), Some("Another"));
        assert_eq!(n.get("l01_003"), None);
        assert_eq!(n.get("map_main"), None);
        assert!(SceneNames::parse(b"[1]").is_err());
    }

    #[test]
    fn strings_and_errors() {
        let v = parse(br#"{ a: "q\"x\\y\z" }"#).unwrap();
        // Escapes stay as written; they only keep the quote from ending it.
        assert_eq!(v.get("a").and_then(Value::as_str), Some(r#"q\"x\\y\z"#));
        let v = parse(br#"{ 'k': 'a"b\'c\u0041' }"#).unwrap();
        assert_eq!(v.get("k").and_then(Value::as_str), Some(r#"a"b\'c\u0041"#));
        assert!(parse(b"{ a: 1").is_err());
        assert!(parse(b"{ a 1 }").is_err());
        assert!(parse(b"{ a: bare }").is_err());
        assert!(parse(b"{ a: \"x }").is_err());
        assert!(parse(b"{} x").is_err());
        assert_eq!(parse(b"5").unwrap(), Value::Int(5));
        assert_eq!(parse(b"{}").unwrap(), Value::Map(vec![]));
    }
}
