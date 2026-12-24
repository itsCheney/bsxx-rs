//! The expressions the engine reads as text: the conditions of the status
//! screen and the assignments a script gives as a system command.
//!
//! Values are 32-bit integers. Precedence from low to high: `||`; `&&`;
//! comparisons; `&` and `|`; `+` and `-`; `*`, `/` and `%`. An operand is a
//! number, `#name`, `@name`, a part in brackets, or a cell of a data table:
//! `$#TABLE[column,row]` or `$@TABLE[column,row]`, where a column or row is
//! a number counted from 0 or a name, in single quotes or not. With one
//! index it is the row, and the column is 0. (Read)

use bsxx_format::datadb::{DataDb, Key};
use bsxx_format::script::{GLOBAL_TABLE, VARIABLE_TABLE};
use bsxx_vm::Vm;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Var {
    /// `#name`: index into `Vm::variables`.
    Hash(usize),
    /// `@name`: index into `Vm::globals`.
    Global(usize),
    /// The script has no such variable.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
}

/// A cell of a data table, by the names in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cell {
    /// With its group sign.
    table: String,
    column: Key,
    row: Key,
}

impl Cell {
    fn read(&self, db: &DataDb) -> Option<f64> {
        db.table(&self.table)?.cell(&self.column, &self.row)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Expr {
    Num(i64),
    Var(Var),
    Cell(Cell),
    Bin(Op, Box<Expr>, Box<Expr>),
}

/// A condition of a status screen slot, with its variables looked up once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cond(Expr);

fn find_var(vm: &Vm, name: &str) -> Var {
    let (table, bare) = match (name.strip_prefix('#'), name.strip_prefix('@')) {
        (Some(n), _) => (VARIABLE_TABLE, n),
        (_, Some(n)) => (GLOBAL_TABLE, n),
        _ => return Var::Unknown,
    };
    let sc = vm.script();
    let found = (0..sc.string_count(table)).find(|&i| {
        sc.string(table, i)
            .is_ok_and(|s| s.trim_start_matches(['#', '@']) == bare)
    });
    match (found, table == GLOBAL_TABLE) {
        (Some(i), true) => Var::Global(i),
        (Some(i), false) => Var::Hash(i),
        (None, _) => Var::Unknown,
    }
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
    vm: &'a Vm,
    /// A `-` was read and no operand has taken it yet.
    neg: bool,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.s.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, tok: &str) -> bool {
        self.skip();
        if self.s[self.at..].starts_with(tok.as_bytes()) {
            self.at += tok.len();
            true
        } else {
            false
        }
    }

    /// An operator that must not be the start of a longer one.
    fn eat_op(&mut self, tok: &str, not_followed: &[u8]) -> bool {
        self.skip();
        let rest = &self.s[self.at..];
        if rest.starts_with(tok.as_bytes())
            && !rest
                .get(tok.len())
                .is_some_and(|c| not_followed.contains(c))
        {
            self.at += tok.len();
            true
        } else {
            false
        }
    }

    fn bin(&mut self, level: usize) -> Option<Expr> {
        let ops: &[&[(&str, Op)]] = &[
            &[("||", Op::Or)],
            &[("&&", Op::And)],
            &[
                ("==", Op::Eq),
                ("!=", Op::Ne),
                ("<=", Op::Le),
                (">=", Op::Ge),
                ("<", Op::Lt),
                (">", Op::Gt),
            ],
            &[("|", Op::BitOr), ("&", Op::BitAnd)],
            &[("+", Op::Add), ("-", Op::Sub)],
            &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
        ];
        let Some(here) = ops.get(level) else {
            return self.unary();
        };
        let mut left = self.bin(level + 1)?;
        'more: loop {
            for &(tok, op) in *here {
                // A single `|` or `&` must not be half of `||` or `&&`.
                let hit = match tok {
                    "|" => self.eat_op("|", b"|"),
                    "&" => self.eat_op("&", b"&"),
                    _ => self.eat(tok),
                };
                if hit {
                    let right = self.bin(level + 1)?;
                    left = Expr::Bin(op, Box::new(left), Box::new(right));
                    continue 'more;
                }
            }
            return Some(left);
        }
    }

    fn unary(&mut self) -> Option<Expr> {
        // A sign before an operand: `+` does nothing, `-` negates the next
        // integer literal and is lost before anything else (Read).
        loop {
            if self.eat("-") {
                self.neg = true;
            } else if !self.eat("+") {
                break;
            }
        }
        if self.eat("(") {
            let e = self.bin(0)?;
            return self.eat(")").then_some(e);
        }
        self.skip();
        let start = self.at;
        match *self.s.get(self.at)? {
            b'0'..=b'9' => {
                while self.s.get(self.at).is_some_and(u8::is_ascii_alphanumeric) {
                    self.at += 1;
                }
                let t = std::str::from_utf8(&self.s[start..self.at]).ok()?;
                let n = match t.strip_prefix("0x") {
                    Some(h) => i64::from_str_radix(h, 16).ok()?,
                    None => t.parse().ok()?,
                };
                Some(Expr::Num(if std::mem::take(&mut self.neg) {
                    -n
                } else {
                    n
                }))
            }
            b'#' | b'@' => {
                self.neg = false;
                Some(Expr::Var(self.var()?))
            }
            b'$' => {
                self.neg = false;
                Some(Expr::Cell(self.cell()?))
            }
            _ => None,
        }
    }

    fn var(&mut self) -> Option<Var> {
        let start = self.at;
        self.at += 1;
        while self
            .s
            .get(self.at)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'.' || *c >= 0x80)
        {
            self.at += 1;
        }
        let name = std::str::from_utf8(&self.s[start..self.at]).ok()?;
        Some(find_var(self.vm, name))
    }

    /// The text up to the first of `ends`, without the blanks around it.
    fn until(&mut self, ends: &[u8]) -> Option<&str> {
        let start = self.at;
        self.at += self.s[start..].iter().position(|c| ends.contains(c))?;
        Some(std::str::from_utf8(&self.s[start..self.at]).ok()?.trim())
    }

    fn cell(&mut self) -> Option<Cell> {
        self.at += 1;
        let table = self.until(b"[")?.to_string();
        if !table.starts_with(['#', '@']) {
            return None;
        }
        self.at += 1;
        let first = self.key()?;
        let (column, row) = if self.eat(",") {
            (first, self.key()?)
        } else {
            (Key::Index(0), first)
        };
        self.eat("]").then_some(Cell { table, column, row })
    }

    fn key(&mut self) -> Option<Key> {
        if self.eat("'") {
            let name = self.until(b"'")?.to_string();
            self.at += 1;
            return Some(Key::Name(name));
        }
        let t = self.until(b",]")?;
        Some(match t.parse() {
            Ok(n) => Key::Index(n),
            Err(_) => Key::Name(t.to_string()),
        })
    }
}

impl Expr {
    /// `None` when a table cell does not exist or something is divided by
    /// zero, which ends the evaluation (Read).
    fn value(&self, vm: &Vm, db: &DataDb) -> Option<i64> {
        Some(match self {
            Expr::Num(n) => *n,
            Expr::Var(Var::Hash(i)) => vm.variables.get(*i).copied().unwrap_or(0).into(),
            Expr::Var(Var::Global(i)) => vm.globals.get(*i).copied().unwrap_or(0).into(),
            Expr::Var(Var::Unknown) => 0,
            Expr::Cell(c) => i64::from(c.read(db)?.floor() as i32),
            Expr::Bin(op, a, b) => {
                let (x, y) = (a.value(vm, db)?, b.value(vm, db)?);
                let v = match op {
                    Op::Or => i64::from(x != 0 || y != 0),
                    Op::And => i64::from(x != 0 && y != 0),
                    Op::Eq => i64::from(x == y),
                    Op::Ne => i64::from(x != y),
                    Op::Lt => i64::from(x < y),
                    Op::Le => i64::from(x <= y),
                    Op::Gt => i64::from(x > y),
                    Op::Ge => i64::from(x >= y),
                    Op::Add => x + y,
                    Op::Sub => x - y,
                    Op::Mul => x.wrapping_mul(y),
                    Op::Div => x.checked_div(y)?,
                    Op::Rem => x.checked_rem(y)?,
                    Op::BitAnd => x & y,
                    Op::BitOr => x | y,
                };
                i64::from(v as i32)
            }
        })
    }

    /// Whether every variable and table cell in it exists.
    fn known(&self, db: &DataDb) -> bool {
        match self {
            Expr::Num(_) => true,
            Expr::Var(v) => *v != Var::Unknown,
            Expr::Cell(c) => c.read(db).is_some(),
            Expr::Bin(_, a, b) => a.known(db) && b.known(db),
        }
    }
}

/// The value of an expression, or None for text that is none.
pub fn value(vm: &Vm, db: &DataDb, text: &str) -> Option<i32> {
    let mut p = Parser {
        s: text.as_bytes(),
        at: 0,
        vm,
        neg: false,
    };
    let e = p.bin(0)?;
    p.skip();
    (p.at == p.s.len()).then_some(())?;
    e.value(vm, db).map(|v| v as i32)
}

/// Runs an assignment: `=`, `+=`, `-=`, `|=` or `&=` to a variable or a
/// table cell. `false` when the text is not one or names something that does
/// not exist; nothing is changed then.
pub fn assign(vm: &mut Vm, db: &mut DataDb, text: &str) -> bool {
    let read = |vm: &Vm| {
        let mut p = Parser {
            s: text.as_bytes(),
            at: 0,
            vm,
            neg: false,
        };
        p.skip();
        let target = match p.s.get(p.at)? {
            b'#' | b'@' => Expr::Var(p.var()?),
            b'$' => Expr::Cell(p.cell()?),
            _ => return None,
        };
        let op = if p.eat_op("=", b"=") {
            None
        } else {
            let ops = [
                ("+=", Op::Add),
                ("-=", Op::Sub),
                ("|=", Op::BitOr),
                ("&=", Op::BitAnd),
            ];
            Some(ops.into_iter().find(|(t, _)| p.eat(t))?.1)
        };
        let e = p.bin(0)?;
        p.skip();
        (p.at == p.s.len()).then_some((target, op, e))
    };
    let Some((target, op, e)) = read(vm) else {
        return false;
    };
    if !target.known(db) || !e.known(db) {
        return false;
    }
    let Some(v) = e.value(vm, db) else {
        // Divided by zero: understood, but nothing is stored.
        return true;
    };
    match target {
        Expr::Cell(c) => {
            let cell = db
                .table_mut(&c.table)
                .and_then(|t| t.cell_mut(&c.column, &c.row));
            if let Some(cell) = cell {
                let old = cell.floor() as i32;
                let v = v as i32;
                *cell = match op {
                    None => v.into(),
                    Some(Op::Add) => *cell + f64::from(v),
                    Some(Op::Sub) => *cell - f64::from(v),
                    // Bit results are stored without a sign (Read).
                    Some(Op::BitOr) => f64::from((old | v) as u32),
                    Some(_) => f64::from((old & v) as u32),
                };
            }
        }
        Expr::Var(var) => {
            let slot = match var {
                Var::Hash(i) => vm.variables.get_mut(i),
                Var::Global(i) => vm.globals.get_mut(i),
                Var::Unknown => None,
            };
            if let Some(slot) = slot {
                let v = v as i32;
                *slot = match op {
                    None => v,
                    Some(Op::Add) => slot.wrapping_add(v),
                    Some(Op::Sub) => slot.wrapping_sub(v),
                    Some(Op::BitOr) => *slot | v,
                    Some(_) => *slot & v,
                };
            }
        }
        _ => {}
    }
    true
}

impl Cond {
    /// Reads a condition; `None` when the text is not an expression.
    pub fn parse(vm: &Vm, text: &str) -> Option<Cond> {
        let mut p = Parser {
            s: text.as_bytes(),
            at: 0,
            vm,
            neg: false,
        };
        let e = p.bin(0)?;
        p.skip();
        (p.at == p.s.len()).then_some(Cond(e))
    }

    /// Whether the condition holds now.
    pub fn holds(&self, vm: &Vm) -> bool {
        self.0.value(vm, &DataDb::default()).unwrap_or(0) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, vm_after};

    fn setup() -> (Vm, DataDb) {
        let list = bsxx_format::layout::parse(
            b"{ \"private\": { \"T\": \"t\" } \"common\": { \"C\": \"t\" } }",
        )
        .unwrap();
        let db = DataDb::load(&list, |_| {
            Some("\"N\",\"a\",\"b c\"\nr0,10,-2.5\nr1,3,4\n".into())
        })
        .unwrap();
        (vm_after(&[msg("x")], &["@v", "@w"]), db)
    }

    #[test]
    fn assignments() {
        let (mut vm, mut db) = setup();
        let mut run = |t: &str| assign(&mut vm, &mut db, t).then(|| vm.globals[0]);
        assert_eq!(run("@v = $#T[0,'r0'] * 10 / 100 > $#T['a',0]"), Some(0));
        assert_eq!(run("@v = ( $#N[a,r1] == 3 ) && ( 6 & 0x4 ) == 4 "), Some(1));
        assert_eq!(run("@v = -5"), Some(-5));
        // Cells are rounded down before they are used.
        assert_eq!(run("@v += $@C[ b c , 0 ]"), Some(-8));
        assert_eq!(run("@v &= 0xF"), Some(8));
        assert_eq!(run("@v -= $@C['r1']"), Some(5));
        assert_eq!(run("@v = 1 / 0"), Some(5));
        for bad in [
            "@v = #none",
            "@none = 1",
            "@v = $#T[2,0]",
            "@v == 1",
            "@v",
            "title",
            "@v = 1 x",
            "$T[0,0] = 1",
        ] {
            assert_eq!(run(bad), None, "{bad}");
        }
    }

    #[test]
    fn cells_are_stored_as_doubles() {
        let (mut vm, mut db) = setup();
        let mut run = |t: &str| {
            assert!(assign(&mut vm, &mut db, t));
            db.table("#T").unwrap().data[1][0]
        };
        assert_eq!(run("$#T[1,0] += 1"), -1.5);
        assert_eq!(run("$#T['b c','r0'] |= 0"), 4294967294.0);
        assert_eq!(run("$#T[1,0] = 7"), 7.0);
        assert_eq!(run("$#T[1,0] &= 3"), 3.0);
    }
}
