//! The scene chart of 館 (`chart.db`, see docs/formats.md): which scenes
//! the player has been to. The script marks them with `set scene` and asks
//! with `get scene`.

use bsxx_format::chart::{block_of, Chart};

/// Bit of a flag byte: this is the scene the player is in.
pub const CURRENT: u8 = 1;
/// Bit of a flag byte: the scene was reached.
pub const SEEN: u8 = 2;

/// The chart and one flag byte per block and per line.
#[derive(Debug, Clone)]
pub struct ChartState {
    chart: Chart,
    blocks: Vec<Vec<u8>>,
    lines: Vec<Vec<u8>>,
    /// The page and id of the current scene.
    pub page: u32,
    pub id: u32,
}

/// The id a new game starts on.
const FIRST_ID: u32 = 0x0100_0000;

impl ChartState {
    pub fn new(chart: Chart) -> ChartState {
        let mut s = ChartState {
            chart,
            blocks: Vec::new(),
            lines: Vec::new(),
            page: 0,
            id: FIRST_ID,
        };
        s.reset();
        s
    }

    /// All flags cleared, the current scene back at the start.
    pub fn reset(&mut self) {
        self.blocks = self
            .chart
            .pages
            .iter()
            .map(|p| vec![0; p.blocks.len()])
            .collect();
        self.lines = self
            .chart
            .pages
            .iter()
            .map(|p| vec![0; p.lines.len()])
            .collect();
        self.page = 0;
        self.id = FIRST_ID;
    }

    /// `set scene`: the block becomes current and seen, and so do the lines
    /// that end in it (Guess: the original marks "connected" lines; the
    /// ones that lead to the block are taken). The current page is the
    /// given one, kept inside the chart.
    pub fn set_scene(&mut self, page: u32, id: u32) {
        let Some(p) = self.chart.pages.get(page as usize) else {
            return;
        };
        for flags in &mut self.blocks {
            flags.iter_mut().for_each(|f| *f &= !CURRENT);
        }
        let n = page as usize;
        if let Some(i) = p.blocks.iter().position(|b| b.id == id) {
            self.blocks[n][i] |= CURRENT | SEEN;
            for (k, l) in p.lines.iter().enumerate() {
                if block_of(l.destination) == id {
                    self.lines[n][k] |= SEEN;
                }
            }
        }
        self.page = page.min(self.chart.pages.len().saturating_sub(1) as u32);
        self.id = id;
    }

    /// `get scene`: the flag byte of a block; 0 when the page or the id is
    /// not in the chart.
    pub fn flag(&self, page: u32, id: u32) -> u8 {
        let n = page as usize;
        self.chart
            .pages
            .get(n)
            .and_then(|p| p.blocks.iter().position(|b| b.id == id))
            .map_or(0, |i| self.blocks[n][i])
    }
}

/// A scene reference of a command: letters (a base 26 page number, the
/// case does not matter) and a hex number, the block. Returns the page, the
/// block id (`0x0100NN00`) and what follows.
pub fn parse_ref(s: &str) -> (u32, u32, &str) {
    let letters = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    let page = s.as_bytes()[..letters].iter().fold(0u32, |a, c| {
        a.saturating_mul(26)
            .saturating_add(u32::from(c.to_ascii_lowercase() - b'a'))
    });
    let rest = &s[letters..];
    let digits = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
    let n = u32::from_str_radix(&rest[..digits], 16).unwrap_or(0);
    (page, (n | 0x10000) << 8, &rest[digits..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart() -> Chart {
        let text = "{ page: [ { block: [ { id:0x01000000, pos:[0,0], label:\"a\" }, \
            { id:0x01000300, pos:[0,0], label:\"b\" } ], \
            line: [ { id:0x02000000, source:{ id:0x01000005, pos:[0,0] }, destination:{ id:0x01000301, pos:[0,0] } } ] }, \
            { block: [ { id:0x01000300, pos:[0,0], label:\"c\" } ] } ] }";
        Chart::parse(text.as_bytes()).unwrap()
    }

    #[test]
    fn references() {
        assert_eq!(parse_ref("A3"), (0, 0x0100_0300, ""));
        assert_eq!(parse_ref("b1f ,#w"), (1, 0x0100_1f00, " ,#w"));
        assert_eq!(parse_ref("Eb"), (105, 0x0100_0000, ""));
        assert_eq!(parse_ref("A0,#x"), (0, 0x0100_0000, ",#x"));
    }

    #[test]
    fn set_and_get() {
        let mut c = ChartState::new(chart());
        assert_eq!((c.page, c.id), (0, 0x0100_0000));
        c.set_scene(0, 0x0100_0300);
        assert_eq!(c.flag(0, 0x0100_0300), CURRENT | SEEN);
        assert_eq!(c.lines[0][0], SEEN);
        c.set_scene(0, 0x0100_0000);
        assert_eq!(c.flag(0, 0x0100_0300), SEEN);
        assert_eq!(c.flag(0, 0x0100_0000), CURRENT | SEEN);
        assert_eq!(c.flag(1, 0x0100_0300), 0);
        assert_eq!(c.flag(9, 0x0100_0300), 0);
        assert_eq!(c.flag(0, 0x0100_0900), 0);
        c.reset();
        assert_eq!(c.flag(0, 0x0100_0000), 0);
    }
}
