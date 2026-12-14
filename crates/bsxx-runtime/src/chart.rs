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
        let blocks = chart
            .pages
            .iter()
            .map(|p| vec![0; p.blocks.len()])
            .collect();
        let lines = chart.pages.iter().map(|p| vec![0; p.lines.len()]).collect();
        ChartState {
            chart,
            blocks,
            lines,
            page: 0,
            id: FIRST_ID,
        }
    }

    /// What the engine's reset does to the chart: the current bits go and
    /// the seen bits stay (Read: they live in `common.dat`); the page and
    /// the id stay as they are.
    pub fn reset(&mut self) {
        for f in self.blocks.iter_mut().chain(&mut self.lines).flatten() {
            *f &= !CURRENT;
        }
    }

    /// `set scene`. Read: the block gets both bits and every line that
    /// starts in it and ends in a block of the same page gets the seen bit
    /// (the engine keeps those lines in the block's list when it loads the
    /// chart). Other blocks keep their current bit. A page past the end
    /// marks nothing, and the current page is the given one kept inside the
    /// chart.
    pub fn set_scene(&mut self, page: u32, id: u32) {
        let n = page as usize;
        if let Some(p) = self.chart.pages.get(n) {
            if let Some(i) = p.blocks.iter().position(|b| b.id == id) {
                self.blocks[n][i] |= CURRENT | SEEN;
                for (k, l) in p.lines.iter().enumerate() {
                    let ends_here = p.blocks.iter().any(|b| b.id == block_of(l.destination));
                    if block_of(l.source) == id && ends_here {
                        self.lines[n][k] |= SEEN;
                    }
                }
            }
        }
        self.page = page.min(self.chart.pages.len().saturating_sub(1) as u32);
        self.id = id;
    }

    /// The flag bytes behind a mask: per page the blocks, then the lines.
    fn table(&self, mask: u8) -> (u32, Vec<u8>) {
        let mut bytes = Vec::new();
        for (b, l) in self.blocks.iter().zip(&self.lines) {
            bytes.extend(b.iter().map(|f| f & mask));
            bytes.extend(l.iter().map(|f| f & mask));
        }
        let count = self.blocks.iter().map(Vec::len).sum::<usize>();
        (count as u32, bytes)
    }

    /// Takes the bytes of `table`; false (and nothing changes) when the
    /// count or the length is not the chart's.
    fn load_table(&mut self, mask: u8, count: u32, bytes: &[u8]) -> bool {
        let (want, have) = self.table(mask);
        if want != count || have.len() != bytes.len() {
            return false;
        }
        let mut it = bytes.iter();
        for f in self.blocks.iter_mut().chain(&mut self.lines).flatten() {
            *f = (*f & !mask) | (it.next().copied().unwrap_or(0) & mask);
        }
        true
    }

    /// The slot's part of the chart (Read: the slot keeps the current bits
    /// only, `common.dat` the seen bits): current page, current id, block
    /// count and the bytes.
    pub fn slot_table(&self) -> (u32, u32, u32, Vec<u8>) {
        let (count, bytes) = self.table(CURRENT);
        (self.page, self.id, count, bytes)
    }

    /// Applies a slot's chart part; false when it does not fit the chart.
    pub fn load_slot_table(&mut self, page: u32, id: u32, count: u32, bytes: &[u8]) -> bool {
        let ok = self.load_table(CURRENT, count, bytes);
        if ok {
            self.page = page;
            self.id = id;
        }
        ok
    }

    /// The seen bits for `common.dat`: block count and bytes.
    pub fn seen_table(&self) -> (u32, Vec<u8>) {
        self.table(SEEN)
    }

    /// Applies the seen bits of `common.dat`.
    pub fn load_seen_table(&mut self, count: u32, bytes: &[u8]) -> bool {
        self.load_table(SEEN, count, bytes)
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
        // A line is marked from the block it starts in, not the one it ends in.
        c.set_scene(0, 0x0100_0300);
        assert_eq!(c.flag(0, 0x0100_0300), CURRENT | SEEN);
        assert_eq!(c.lines[0][0], 0);
        c.set_scene(0, 0x0100_0000);
        assert_eq!(c.lines[0][0], SEEN);
        // Other blocks keep their current bit.
        assert_eq!(c.flag(0, 0x0100_0300), CURRENT | SEEN);
        assert_eq!(c.flag(0, 0x0100_0000), CURRENT | SEEN);
        assert_eq!(c.flag(1, 0x0100_0300), 0);
        assert_eq!(c.flag(9, 0x0100_0300), 0);
        assert_eq!(c.flag(0, 0x0100_0900), 0);
        // A page past the end marks nothing but is the current page, kept
        // inside the chart.
        c.set_scene(9, 0x0100_0300);
        assert_eq!((c.page, c.id), (1, 0x0100_0300));
        assert_eq!(c.flag(1, 0x0100_0300), 0);
        // Reset drops the current bits and keeps the seen ones.
        c.reset();
        assert_eq!(c.flag(0, 0x0100_0000), SEEN);
        assert_eq!(c.lines[0][0], SEEN);
    }

    #[test]
    fn tables_keep_current_bits_in_slots_and_seen_bits_in_common() {
        let mut c = ChartState::new(chart());
        c.set_scene(0, 0x0100_0000);
        let (page, id, count, bytes) = c.slot_table();
        assert_eq!((page, id, count), (0, 0x0100_0000, 3));
        // Page 0: two blocks, one line; page 1: one block, no line.
        assert_eq!(bytes, [1, 0, 0, 0]);
        let (seen_count, seen) = c.seen_table();
        assert_eq!((seen_count, seen), (3, vec![2, 0, 2, 0]));
        let mut d = ChartState::new(chart());
        assert!(d.load_slot_table(0, 0x0100_0000, 3, &bytes));
        assert!(d.load_seen_table(3, &[2, 0, 2, 0]));
        assert_eq!(d.flag(0, 0x0100_0000), CURRENT | SEEN);
        assert!(!d.load_slot_table(0, 0, 2, &bytes));
    }
}
