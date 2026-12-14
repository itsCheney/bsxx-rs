//! `chart.db`: the scene chart of 館, in `define.bsa`.
//!
//! A brace file (see [`layout`](crate::layout)) holding `page`, a list of
//! pages. A page has `block`, the scenes (`id`, `pos`, `label`, and
//! `property.thumb`, one picture name or a list of them), and `line`, the
//! connections (`id`, `source` and `destination`, each with the `id` of a
//! block plus a connector number in its low byte, and a `pos`).
//!
//! Block ids look like `0x0100NN00`, line ids like `0x0200NN00`.

use crate::layout::{self, Value};
use crate::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: u32,
    pub pos: (i32, i32),
    /// The script label of the scene.
    pub label: String,
    pub thumbs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub id: u32,
    /// Ids of the two ends, connector number included.
    pub source: u32,
    pub destination: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub blocks: Vec<Block>,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chart {
    pub pages: Vec<Page>,
}

/// The id of a block without the connector number of a line end.
pub fn block_of(end: u32) -> u32 {
    end & !0xff
}

fn int(v: &Value, key: &str) -> Option<i64> {
    v.get(key)?.as_i64()
}

impl Chart {
    pub fn parse(bytes: &[u8]) -> Result<Chart> {
        let v = layout::parse(bytes)?;
        let pages = v
            .get("page")
            .and_then(Value::as_list)
            .ok_or_else(|| Error::Invalid("chart db has no page list".into()))?;
        let mut out = Chart::default();
        for p in pages {
            let mut page = Page::default();
            for b in p.get("block").and_then(Value::as_list).unwrap_or(&[]) {
                let Some(id) = int(b, "id") else { continue };
                let (x, y) = b.get("pos").and_then(Value::as_point).unwrap_or((0, 0));
                let thumbs = match b.get("property.thumb") {
                    Some(Value::List(l)) => l
                        .iter()
                        .filter_map(|t| t.as_str().map(str::to_string))
                        .collect(),
                    Some(t) => t.as_str().map(str::to_string).into_iter().collect(),
                    None => Vec::new(),
                };
                page.blocks.push(Block {
                    id: id as u32,
                    pos: (x as i32, y as i32),
                    label: b
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    thumbs,
                });
            }
            for l in p.get("line").and_then(Value::as_list).unwrap_or(&[]) {
                let (Some(id), Some(s), Some(d)) =
                    (int(l, "id"), int(l, "source.id"), int(l, "destination.id"))
                else {
                    continue;
                };
                page.lines.push(Line {
                    id: id as u32,
                    source: s as u32,
                    destination: d as u32,
                });
            }
            out.pages.push(page);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_blocks_and_lines() {
        let text = "{\r\n page: [\r\n  {\r\n   block: [\r\n\
            { id:0x01000000, pos:[ 800,  66], label:\"L00_001\", property:{ \"thumb\":[\"a\",\"b,1\"] } },\r\n\
            { id:0x01000100, pos:[ 800, 173], label:\"L00_002\", property:{ \"thumb\":\"c\" } }\r\n   ]\r\n\
            line: [\r\n { id:0x02000000, source:{ id:0x01000005, pos:[ 1, 2] }, destination:{ id:0x01000101, pos:[ 3, 4] } }\r\n ]\r\n  }\r\n  { block: [] }\r\n ]\r\n}";
        let c = Chart::parse(text.as_bytes()).unwrap();
        assert_eq!(c.pages.len(), 2);
        let p = &c.pages[0];
        assert_eq!(p.blocks.len(), 2);
        assert_eq!(p.blocks[0].id, 0x0100_0000);
        assert_eq!(p.blocks[0].pos, (800, 66));
        assert_eq!(p.blocks[0].label, "L00_001");
        assert_eq!(p.blocks[0].thumbs, ["a", "b,1"]);
        assert_eq!(p.blocks[1].thumbs, ["c"]);
        assert_eq!(p.lines[0].source, 0x0100_0005);
        assert_eq!(block_of(p.lines[0].destination), 0x0100_0100);
        assert!(c.pages[1].blocks.is_empty());
    }

    #[test]
    fn a_file_without_pages_is_an_error() {
        assert!(Chart::parse(b"{ x: 1 }").is_err());
    }
}
