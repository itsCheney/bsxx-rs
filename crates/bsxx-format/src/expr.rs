//! Small arithmetic shared by the text readers: numbers joined with
//! `+ - * ( )`, hex numbers (`0xff`), a leading minus, `.5` style floats.

/// A number: integer while every part was an integer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    fn f(self) -> f64 {
        match self {
            Num::Int(i) => i as f64,
            Num::Float(f) => f,
        }
    }

    fn apply(self, o: Num, int: fn(i64, i64) -> i64, float: fn(f64, f64) -> f64) -> Num {
        match (self, o) {
            (Num::Int(a), Num::Int(b)) => Num::Int(int(a, b)),
            (a, b) => Num::Float(float(a.f(), b.f())),
        }
    }
}

/// Reads an expression at `*at`, skipping blanks (and what `skip` skips)
/// before each token. Stops before the first byte that cannot continue it.
pub(crate) fn parse(s: &[u8], at: &mut usize, skip: fn(&[u8], &mut usize)) -> Option<Num> {
    let mut v = term(s, at, skip)?;
    loop {
        skip(s, at);
        let op = match s.get(*at) {
            Some(&c @ (b'+' | b'-')) => c,
            _ => return Some(v),
        };
        *at += 1;
        let r = term(s, at, skip)?;
        v = if op == b'+' {
            v.apply(r, i64::wrapping_add, |a, b| a + b)
        } else {
            v.apply(r, i64::wrapping_sub, |a, b| a - b)
        };
    }
}

fn term(s: &[u8], at: &mut usize, skip: fn(&[u8], &mut usize)) -> Option<Num> {
    let mut v = atom(s, at, skip)?;
    loop {
        skip(s, at);
        if s.get(*at) != Some(&b'*') {
            return Some(v);
        }
        *at += 1;
        let r = atom(s, at, skip)?;
        v = v.apply(r, i64::wrapping_mul, |a, b| a * b);
    }
}

fn atom(s: &[u8], at: &mut usize, skip: fn(&[u8], &mut usize)) -> Option<Num> {
    skip(s, at);
    match *s.get(*at)? {
        b'-' => {
            *at += 1;
            Some(match atom(s, at, skip)? {
                Num::Int(i) => Num::Int(i.wrapping_neg()),
                Num::Float(f) => Num::Float(-f),
            })
        }
        b'+' => {
            *at += 1;
            atom(s, at, skip)
        }
        b'(' => {
            *at += 1;
            let v = parse(s, at, skip)?;
            skip(s, at);
            if s.get(*at) != Some(&b')') {
                return None;
            }
            *at += 1;
            Some(v)
        }
        c if c.is_ascii_digit() || c == b'.' => literal(s, at),
        _ => None,
    }
}

fn literal(s: &[u8], at: &mut usize) -> Option<Num> {
    let start = *at;
    if s[start] == b'0' && matches!(s.get(start + 1), Some(b'x' | b'X')) {
        let mut i = start + 2;
        while s.get(i).is_some_and(u8::is_ascii_hexdigit) {
            i += 1;
        }
        let text = std::str::from_utf8(&s[start + 2..i]).ok()?;
        let v = i64::from_str_radix(text, 16).ok()?;
        *at = i;
        return Some(Num::Int(v));
    }
    let mut i = start;
    while s.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let mut float = false;
    if s.get(i) == Some(&b'.') {
        float = true;
        i += 1;
        while s.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    let text = std::str::from_utf8(&s[start..i]).ok()?;
    *at = i;
    if float {
        text.parse().ok().map(Num::Float)
    } else {
        text.parse().ok().map(Num::Int)
    }
}

fn skip_blank(s: &[u8], at: &mut usize) {
    while matches!(s.get(*at), Some(b' ' | b'\t')) {
        *at += 1;
    }
}

/// Evaluates a whole string; `None` when anything is left over or wrong.
pub(crate) fn eval(text: &str) -> Option<Num> {
    let s = text.as_bytes();
    let mut at = 0;
    let v = parse(s, &mut at, skip_blank)?;
    skip_blank(s, &mut at);
    (at == s.len()).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates() {
        assert_eq!(eval("182+68*9"), Some(Num::Int(794)));
        assert_eq!(eval(" 1024-(80+128) "), Some(Num::Int(816)));
        assert_eq!(eval("-3*-2"), Some(Num::Int(6)));
        assert_eq!(eval("0xff"), Some(Num::Int(255)));
        assert_eq!(eval(".125"), Some(Num::Float(0.125)));
        assert_eq!(eval("1+.5"), Some(Num::Float(1.5)));
        assert_eq!(eval("abc"), None);
        assert_eq!(eval("1 2"), None);
        assert_eq!(eval("(1"), None);
        assert_eq!(eval(""), None);
    }
}
