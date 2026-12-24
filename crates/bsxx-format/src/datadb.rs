//! The game's data tables (`[main window] db name`), used by the 2012
//! engine.
//!
//! The file named there is a brace file with two groups, `common` (kept in
//! `common.dat`) and `private` (kept in each slot). Every text value names a
//! CSV file that holds one table:
//!
//! - the first line: the table's name, then the names of the columns;
//! - every other line: the name of the row, then one number per column.
//!
//! Cells are split at commas, there is no escape inside quotes, blank lines
//! are skipped and an empty or missing cell is 0. (Read)
//!
//! Scripts and Lua name a table by its id with a group sign in front, `#ID`
//! for private and `@ID` for common; the table's own name works too.

use crate::layout::Value;
use crate::save::TableCells;
use crate::{Error, Result};

/// One table. Values are kept as the engine does, as doubles.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub id: String,
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<String>,
    /// `data[column][row]`.
    pub data: Vec<Vec<f64>>,
}

/// A column or row of a table: by position or by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Index(i64),
    Name(String),
}

impl Key {
    fn find(&self, names: &[String]) -> Option<usize> {
        match self {
            Key::Index(i) => usize::try_from(*i).ok().filter(|&i| i < names.len()),
            Key::Name(n) => names.iter().position(|x| x == n),
        }
    }
}

/// One cell of a CSV line.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Number(f64),
    Bool(bool),
}

/// The lines of a CSV file, blank ones left out. A cell in quotes is text;
/// one that is a number or `true` / `false` in any case is that; anything
/// else is text as it stands. (Read)
pub fn csv_lines(bytes: &[u8]) -> Vec<Vec<Cell>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    String::from_utf8_lossy(bytes)
        .split(['\r', '\n'])
        .filter(|l| !l.is_empty())
        .map(|line| {
            let mut cells = Vec::new();
            let mut rest = line;
            loop {
                let quoted = rest
                    .strip_prefix('"')
                    .and_then(|r| r.split_once('"'))
                    .map(|(text, after)| (Cell::Text(text.to_string()), after));
                let (cell, after) = quoted.unwrap_or_else(|| {
                    let end = rest.find(',').unwrap_or(rest.len());
                    (bare_cell(&rest[..end]), &rest[end..])
                });
                cells.push(cell);
                match after.split_once(',') {
                    Some((_, r)) => rest = r,
                    None => break,
                }
            }
            cells
        })
        .collect()
}

fn bare_cell(s: &str) -> Cell {
    if s.is_empty() {
        Cell::Empty
    } else if s.eq_ignore_ascii_case("true") {
        Cell::Bool(true)
    } else if s.eq_ignore_ascii_case("false") {
        Cell::Bool(false)
    } else {
        match s.parse::<f64>() {
            Ok(v) if v.is_finite() => Cell::Number(v),
            _ => Cell::Text(s.to_string()),
        }
    }
}

fn cell_name(c: Option<&Cell>) -> String {
    match c {
        Some(Cell::Text(s)) => s.clone(),
        Some(Cell::Number(n)) => format!("{}", *n as i64),
        _ => String::new(),
    }
}

impl Table {
    /// Reads a table from its CSV file.
    pub fn parse(id: &str, bytes: &[u8]) -> Result<Table> {
        let lines = csv_lines(bytes);
        let (head, body) = lines
            .split_first()
            .ok_or_else(|| Error::Invalid(format!("data table {id}: empty file")))?;
        let columns: Vec<String> = head[1..].iter().map(|c| cell_name(Some(c))).collect();
        let cell = |line: &[Cell], x: usize| match line.get(x + 1) {
            Some(Cell::Number(n)) => *n,
            _ => 0.0,
        };
        Ok(Table {
            id: id.to_string(),
            name: cell_name(head.first()),
            rows: body.iter().map(|l| cell_name(l.first())).collect(),
            data: (0..columns.len())
                .map(|x| body.iter().map(|l| cell(l, x)).collect())
                .collect(),
            columns,
        })
    }

    pub fn cell(&self, column: &Key, row: &Key) -> Option<f64> {
        let (x, y) = (column.find(&self.columns)?, row.find(&self.rows)?);
        Some(self.data[x][y])
    }

    pub fn cell_mut(&mut self, column: &Key, row: &Key) -> Option<&mut f64> {
        let (x, y) = (column.find(&self.columns)?, row.find(&self.rows)?);
        Some(&mut self.data[x][y])
    }
}

/// All tables of a game, in the order of the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DataDb {
    pub common: Vec<Table>,
    pub private: Vec<Table>,
    /// The private tables as the files have them, for a new game.
    fresh: Vec<Table>,
}

impl DataDb {
    /// Reads the tables listed in `list`; `file` gives a CSV file by name.
    pub fn load(list: &Value, mut file: impl FnMut(&str) -> Option<Vec<u8>>) -> Result<DataDb> {
        let mut group = |key: &str| -> Result<Vec<Table>> {
            let entries = list.get(key).and_then(Value::as_map).unwrap_or(&[]);
            entries
                .iter()
                .filter_map(|(id, v)| Some((id, v.as_str()?)))
                .map(|(id, name)| {
                    let bytes = file(name)
                        .ok_or_else(|| Error::Invalid(format!("data table {id}: no {name}.csv")))?;
                    Table::parse(id, &bytes)
                })
                .collect()
        };
        let (common, private) = (group("common")?, group("private")?);
        Ok(DataDb {
            common,
            fresh: private.clone(),
            private,
        })
    }

    /// Sets the private tables back to what the files have.
    pub fn reset_private(&mut self) {
        self.private.clone_from(&self.fresh);
    }

    /// The cells of a group for a save file.
    pub fn cells(list: &[Table]) -> Vec<TableCells> {
        list.iter()
            .map(|t| TableCells {
                columns: t.data.len() as u32,
                rows: t.rows.len() as u32,
                values: t.data.concat(),
            })
            .collect()
    }

    /// Whether the cells of a save file have the sizes of this group (Read:
    /// the loader stops when they differ).
    pub fn cells_fit(list: &[Table], cells: &[TableCells]) -> bool {
        list.len() == cells.len()
            && list.iter().zip(cells).all(|(t, c)| {
                c.columns as usize == t.data.len()
                    && c.rows as usize == t.rows.len()
                    && c.values.len() == t.data.len() * t.rows.len()
            })
    }

    /// Takes the cells of a save file; false, with nothing changed, when
    /// they do not fit.
    pub fn set_cells(list: &mut [Table], cells: &[TableCells]) -> bool {
        if !DataDb::cells_fit(list, cells) {
            return false;
        }
        for (t, c) in list.iter_mut().zip(cells) {
            let mut from = c.values.iter();
            for (cell, v) in t.data.iter_mut().flatten().zip(&mut from) {
                *cell = *v;
            }
        }
        true
    }

    /// The table called `name`, with its group sign: `@` is common, any
    /// other first character private (Read).
    pub fn table(&self, name: &str) -> Option<&Table> {
        let (common, id) = split_name(name)?;
        find(if common { &self.common } else { &self.private }, id).map(|(_, t)| t)
    }

    pub fn table_mut(&mut self, name: &str) -> Option<&mut Table> {
        let (common, id) = split_name(name)?;
        let list = if common {
            &mut self.common
        } else {
            &mut self.private
        };
        let i = find(list, id)?.0;
        Some(&mut list[i])
    }
}

fn split_name(name: &str) -> Option<(bool, &str)> {
    let first = name.chars().next()?;
    Some((first == '@', &name[first.len_utf8()..]))
}

fn find<'a>(list: &'a [Table], id: &str) -> Option<(usize, &'a Table)> {
    let by = |f: fn(&Table) -> &str| list.iter().enumerate().find(|(_, t)| f(t) == id);
    by(|t| &t.id).or_else(|| by(|t| &t.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "\"表\",\"一\",\"二\"\r\n\"力\",1,2\r\n\r\n\"気, 力\",-3,\r\n";

    fn db() -> DataDb {
        let list = crate::layout::parse(
            b"{ \"common\": { \"C\": \"c\" }, \"private\": { \"P\": \"p\" \"Q\": \"p\" } }",
        )
        .unwrap();
        DataDb::load(&list, |n| {
            ["c", "p"].contains(&n).then(|| CSV.as_bytes().to_vec())
        })
        .unwrap()
    }

    #[test]
    fn table_from_csv() {
        let t = Table::parse("P", CSV.as_bytes()).unwrap();
        assert_eq!(t.name, "表");
        assert_eq!(t.columns, ["一", "二"]);
        assert_eq!(t.rows, ["力", "気, 力"]);
        assert_eq!(t.data, [[1.0, -3.0], [2.0, 0.0]]);
        let name = |s: &str| Key::Name(s.into());
        assert_eq!(t.cell(&name("一"), &name("気, 力")), Some(-3.0));
        assert_eq!(t.cell(&Key::Index(1), &Key::Index(0)), Some(2.0));
        assert_eq!(t.cell(&Key::Index(2), &Key::Index(0)), None);
        assert_eq!(t.cell(&name("三"), &Key::Index(0)), None);
        assert!(Table::parse("P", b"").is_err());
    }

    #[test]
    fn groups_and_names() {
        let mut d = db();
        assert_eq!((d.common.len(), d.private.len()), (1, 2));
        assert!(d.table("@C").is_some() && d.table("#C").is_none());
        assert_eq!(d.table("#表").unwrap().id, "P");
        let k = Key::Index(0);
        *d.table_mut("#Q").unwrap().cell_mut(&k, &k).unwrap() = 9.0;
        *d.table_mut("@C").unwrap().cell_mut(&k, &k).unwrap() = 8.0;
        d.reset_private();
        assert_eq!(d.table("#Q").unwrap().data[0][0], 1.0);
        assert_eq!(d.table("@C").unwrap().data[0][0], 8.0);
    }

    #[test]
    fn cells() {
        assert_eq!(
            csv_lines("a,\"b\",TRUE,1.5,,\"\"".as_bytes()),
            [[
                Cell::Text("a".into()),
                Cell::Text("b".into()),
                Cell::Bool(true),
                Cell::Number(1.5),
                Cell::Empty,
                Cell::Text(String::new())
            ]]
        );
    }
}
