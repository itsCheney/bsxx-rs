//! The text object of the editor: lines of characters on a fixed grid with a
//! cursor, and the edits and wrapping it takes.

use bsxx_format::budata::BuText;

/// Cell size and line height of the three size indexes -1, 0 and 1.
pub(super) fn cell(size: i32) -> i32 {
    match size {
        s if s < 0 => 19,
        0 => 26,
        _ => 39,
    }
}

/// Glyph scale of a size index.
pub(super) fn scale(size: i32) -> f32 {
    match size {
        s if s < 0 => 0.75,
        0 => 1.0,
        _ => 1.5,
    }
}

/// Characters per line and lines of the window body at a size index.
pub(super) fn body_limits(size: i32) -> (usize, usize) {
    match size {
        s if s < 0 => (33, 4),
        0 => (25, 3),
        _ => (16, 2),
    }
}

/// Characters the name line keeps.
pub(super) const NAME_LIMIT: usize = 25;

/// An editing key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    Backspace,
    Delete,
    Enter,
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Text {
    pub cw: i32,
    pub lh: i32,
    pub x: i32,
    pub y: i32,
    pub col: usize,
    pub row: usize,
    pub vertical: bool,
    pub lines: Vec<Vec<char>>,
}

impl Text {
    pub fn new(size: i32, x: i32, y: i32) -> Text {
        Text {
            cw: cell(size),
            lh: cell(size),
            x,
            y,
            ..Default::default()
        }
    }

    /// Whether no line holds a character.
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(Vec::is_empty)
    }

    fn line_len(&self, row: usize) -> usize {
        self.lines.get(row).map_or(0, Vec::len)
    }

    /// Keeps the cursor inside the text.
    pub fn clamp_cursor(&mut self) {
        self.row = self.row.min(self.lines.len().saturating_sub(1));
        self.col = self.col.min(self.line_len(self.row));
    }

    /// Puts the characters above U+00FF of `s` at the cursor, as the
    /// original takes only those from the input method.
    pub fn insert(&mut self, s: &str) {
        for c in s.chars().filter(|&c| c as u32 > 0xff) {
            if self.lines.is_empty() {
                self.lines.push(Vec::new());
            }
            self.clamp_cursor();
            self.lines[self.row].insert(self.col, c);
            self.col += 1;
        }
    }

    pub fn edit(&mut self, e: Edit) {
        self.clamp_cursor();
        // In vertical writing the characters run down and the next line is
        // to the left.
        let e = match (self.vertical, e) {
            (true, Edit::Up) => Edit::Left,
            (true, Edit::Down) => Edit::Right,
            (true, Edit::Left) => Edit::Down,
            (true, Edit::Right) => Edit::Up,
            (_, e) => e,
        };
        let len = self.line_len(self.row);
        match e {
            Edit::Backspace => {
                if self.col > 0 {
                    self.col -= 1;
                    self.lines[self.row].remove(self.col);
                } else if self.row > 0 {
                    let tail = self.lines.remove(self.row);
                    self.row -= 1;
                    self.col = self.lines[self.row].len();
                    self.lines[self.row].extend(tail);
                }
            }
            Edit::Delete => {
                if self.col < len {
                    self.lines[self.row].remove(self.col);
                } else if self.row + 1 < self.lines.len() {
                    let tail = self.lines.remove(self.row + 1);
                    self.lines[self.row].extend(tail);
                }
            }
            Edit::Enter => {
                if self.lines.is_empty() {
                    self.lines.push(Vec::new());
                }
                let tail = self.lines[self.row].split_off(self.col);
                self.row += 1;
                self.col = 0;
                self.lines.insert(self.row, tail);
            }
            Edit::Left => self.col = self.col.saturating_sub(1),
            Edit::Right => self.col = (self.col + 1).min(len),
            Edit::Up => self.row = self.row.saturating_sub(1),
            Edit::Down => self.row += 1,
        }
        self.clamp_cursor();
    }

    /// Cuts lines at `limit` characters (one more when the character at the
    /// limit is a prohibited one), carries the rest to a new line and drops
    /// the lines past `max`.
    pub fn wrap(&mut self, limit: usize, max: usize, prohibited: &[char]) {
        let mut i = 0;
        while i < self.lines.len() {
            let line = &self.lines[i];
            let mut keep = limit;
            if line.get(limit).is_some_and(|c| prohibited.contains(c)) {
                keep += 1;
            }
            if line.len() > keep {
                let tail = self.lines[i].split_off(keep);
                self.lines.insert(i + 1, tail);
                if self.row > i {
                    self.row += 1;
                } else if self.row == i && self.col > keep {
                    self.row += 1;
                    self.col -= keep;
                }
            }
            i += 1;
        }
        self.lines.truncate(max);
        self.clamp_cursor();
    }

    /// The name keeps its first line only.
    pub fn cut_name(&mut self) {
        self.lines.truncate(1);
        if let Some(l) = self.lines.first_mut() {
            l.truncate(NAME_LIMIT);
        }
        self.clamp_cursor();
    }

    /// The cell of a column of a line: its top left corner.
    pub fn cell_at(&self, col: usize, row: usize) -> (i32, i32) {
        let (c, r) = (col as i32, row as i32);
        if self.vertical {
            (self.x - r * self.cw, self.y + c * self.lh)
        } else {
            (self.x + c * self.cw, self.y + r * self.lh)
        }
    }

    /// The box of the whole text: x, y, width, height.
    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        let longest = self.lines.iter().map(Vec::len).max().unwrap_or(0) as i32;
        if longest == 0 {
            return (self.x, self.y, 0, 0);
        }
        let n = self.lines.len() as i32;
        if self.vertical {
            (
                self.x + self.cw - n * self.lh,
                self.y,
                n * self.lh,
                longest * self.cw,
            )
        } else {
            (self.x, self.y, longest * self.cw, n * self.lh)
        }
    }

    pub fn to_file(&self) -> BuText {
        BuText {
            words: [
                self.cw as u32,
                self.lh as u32,
                self.x as u32,
                self.y as u32,
                self.col as u32,
                self.row as u32,
                u32::from(self.vertical),
            ],
            lines: self
                .lines
                .iter()
                .map(|l| l.iter().collect::<String>().encode_utf16().collect())
                .collect(),
        }
    }

    pub fn from_file(t: &BuText) -> Text {
        let w = t.words;
        let mut out = Text {
            cw: w[0] as i32,
            lh: w[1] as i32,
            x: w[2] as i32,
            y: w[3] as i32,
            col: w[4] as usize,
            row: w[5] as usize,
            vertical: w[6] & 1 != 0,
            lines: t
                .lines
                .iter()
                .map(|l| String::from_utf16_lossy(l).chars().collect())
                .collect(),
        };
        out.clamp_cursor();
        out
    }
}
