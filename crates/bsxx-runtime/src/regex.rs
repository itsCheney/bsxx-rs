//! A small regular expression matcher for the patterns of `bsxx.cfg`
//! (`bg signature = bg[0-9]{4}[a-z]`). It covers what the cfg files use:
//! literals, `.`, classes with ranges and negation, the escapes `\d \w \s`,
//! groups, alternation and the repeats `* + ? {n} {n,} {n,m}`. The whole
//! text has to match.

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Char(char),
    Any,
    Class(Vec<(char, char)>, bool),
    Group(Vec<Vec<(Node, Repeat)>>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Repeat {
    min: usize,
    max: usize,
}

const ONCE: Repeat = Repeat { min: 1, max: 1 };

/// A compiled pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct Regex {
    alts: Vec<Vec<(Node, Repeat)>>,
}

impl Regex {
    /// Compiles a pattern; `None` when it is malformed.
    pub fn new(pattern: &str) -> Option<Regex> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut pos = 0;
        let alts = parse_alts(&chars, &mut pos, false)?;
        (pos == chars.len()).then_some(Regex { alts })
    }

    /// Whether the whole text matches.
    pub fn is_match(&self, text: &str) -> bool {
        let t: Vec<char> = text.chars().collect();
        match_alts(&self.alts, &t, 0, &mut |end| end == t.len())
    }

    /// When the whole text matches, `to` with `$1` to `$9` replaced by what
    /// the groups of the pattern's top level matched.
    pub fn rewrite(&self, text: &str, to: &str) -> Option<String> {
        let [seq] = self.alts.as_slice() else {
            return None;
        };
        let t: Vec<char> = text.chars().collect();
        let mut groups = Vec::new();
        if !capture(seq, &t, 0, &mut groups) {
            return None;
        }
        let mut out = String::new();
        let mut cs = to.chars().peekable();
        while let Some(c) = cs.next() {
            match cs.peek().and_then(|d| d.to_digit(10)) {
                Some(n) if c == '$' && n > 0 => {
                    cs.next();
                    let g = groups.get(n as usize - 1).copied().unwrap_or((0, 0));
                    out.extend(&t[g.0..g.1]);
                }
                _ => out.push(c),
            }
        }
        Some(out)
    }
}

/// [`match_seq`] to the end of the text, noting the span of each group.
fn capture(seq: &[(Node, Repeat)], t: &[char], i: usize, groups: &mut Vec<(usize, usize)>) -> bool {
    let Some(((node, rep), rest)) = seq.split_first() else {
        return i == t.len();
    };
    repeat(node, *rep, 0, t, i, &mut |j| {
        let group = matches!(node, Node::Group(_));
        if group {
            groups.push((i, j));
        }
        let found = capture(rest, t, j, groups);
        if group && !found {
            groups.pop();
        }
        found
    })
}

fn parse_alts(c: &[char], pos: &mut usize, nested: bool) -> Option<Vec<Vec<(Node, Repeat)>>> {
    let mut alts = vec![Vec::new()];
    while *pos < c.len() {
        let ch = c[*pos];
        let node = match ch {
            ')' if nested => break,
            ')' => return None,
            '|' => {
                *pos += 1;
                alts.push(Vec::new());
                continue;
            }
            '(' => {
                *pos += 1;
                // A group that does not capture is read the same.
                if c.get(*pos) == Some(&'?') && c.get(*pos + 1) == Some(&':') {
                    *pos += 2;
                }
                let inner = parse_alts(c, pos, true)?;
                if c.get(*pos) != Some(&')') {
                    return None;
                }
                *pos += 1;
                Node::Group(inner)
            }
            '[' => {
                *pos += 1;
                parse_class(c, pos)?
            }
            '.' => {
                *pos += 1;
                Node::Any
            }
            '\\' => {
                *pos += 1;
                let e = *c.get(*pos)?;
                *pos += 1;
                match e {
                    'd' => Node::Class(vec![('0', '9')], false),
                    'w' => Node::Class(vec![('0', '9'), ('a', 'z'), ('A', 'Z'), ('_', '_')], false),
                    's' => Node::Class(vec![(' ', ' '), ('\t', '\r')], false),
                    other => Node::Char(other),
                }
            }
            '*' | '+' | '?' | '{' => return None,
            other => {
                *pos += 1;
                Node::Char(other)
            }
        };
        let rep = parse_repeat(c, pos)?;
        alts.last_mut()?.push((node, rep));
    }
    Some(alts)
}

fn parse_repeat(c: &[char], pos: &mut usize) -> Option<Repeat> {
    let rep = match c.get(*pos) {
        Some('*') => Repeat {
            min: 0,
            max: usize::MAX,
        },
        Some('+') => Repeat {
            min: 1,
            max: usize::MAX,
        },
        Some('?') => Repeat { min: 0, max: 1 },
        Some('{') => {
            let close = c[*pos..].iter().position(|&x| x == '}')? + *pos;
            let body: String = c[*pos + 1..close].iter().collect();
            *pos = close;
            match body.split_once(',') {
                None => {
                    let n = body.trim().parse().ok()?;
                    Repeat { min: n, max: n }
                }
                Some((a, b)) => Repeat {
                    min: a.trim().parse().ok()?,
                    max: if b.trim().is_empty() {
                        usize::MAX
                    } else {
                        b.trim().parse().ok()?
                    },
                },
            }
        }
        _ => return Some(ONCE),
    };
    *pos += 1;
    Some(rep)
}

fn parse_class(c: &[char], pos: &mut usize) -> Option<Node> {
    let negate = c.get(*pos) == Some(&'^');
    if negate {
        *pos += 1;
    }
    let mut ranges = Vec::new();
    let mut first = true;
    loop {
        let ch = *c.get(*pos)?;
        *pos += 1;
        if ch == ']' && !first {
            break;
        }
        first = false;
        let lo = if ch == '\\' {
            let e = *c.get(*pos)?;
            *pos += 1;
            match e {
                'd' => {
                    ranges.push(('0', '9'));
                    continue;
                }
                'w' => {
                    ranges.extend([('0', '9'), ('a', 'z'), ('A', 'Z'), ('_', '_')]);
                    continue;
                }
                other => other,
            }
        } else {
            ch
        };
        if c.get(*pos) == Some(&'-') && c.get(*pos + 1).is_some_and(|&x| x != ']') {
            let hi = c[*pos + 1];
            *pos += 2;
            ranges.push((lo, hi));
        } else {
            ranges.push((lo, lo));
        }
    }
    Some(Node::Class(ranges, negate))
}

fn one(node: &Node, t: &[char], i: usize, k: &mut dyn FnMut(usize) -> bool) -> bool {
    match node {
        Node::Char(ch) => t.get(i) == Some(ch) && k(i + 1),
        Node::Any => i < t.len() && k(i + 1),
        Node::Class(r, neg) => {
            t.get(i)
                .is_some_and(|ch| r.iter().any(|&(a, b)| a <= *ch && *ch <= b) != *neg)
                && k(i + 1)
        }
        Node::Group(alts) => match_alts(alts, t, i, k),
    }
}

fn match_alts(
    alts: &[Vec<(Node, Repeat)>],
    t: &[char],
    i: usize,
    k: &mut dyn FnMut(usize) -> bool,
) -> bool {
    alts.iter().any(|seq| match_seq(seq, t, i, k))
}

fn match_seq(
    seq: &[(Node, Repeat)],
    t: &[char],
    i: usize,
    k: &mut dyn FnMut(usize) -> bool,
) -> bool {
    let Some(((node, rep), rest)) = seq.split_first() else {
        return k(i);
    };
    repeat(node, *rep, 0, t, i, &mut |j| match_seq(rest, t, j, k))
}

/// Greedy repeat with backtracking; `n` is how many copies are matched.
fn repeat(
    node: &Node,
    rep: Repeat,
    n: usize,
    t: &[char],
    i: usize,
    k: &mut dyn FnMut(usize) -> bool,
) -> bool {
    if n < rep.max {
        let more = one(node, t, i, &mut |j| {
            // A copy that matches nothing would loop for ever.
            j > i && repeat(node, rep, n + 1, t, j, k)
        });
        if more {
            return true;
        }
    }
    n >= rep.min && k(i)
}

#[cfg(test)]
mod tests {
    use super::Regex;

    fn m(p: &str, t: &str) -> bool {
        Regex::new(p).unwrap().is_match(t)
    }

    #[test]
    fn cfg_signatures() {
        assert!(m("bg[0-9]{4}[a-z]", "bg0100b"));
        assert!(!m("bg[0-9]{4}[a-z]", "bg0100"));
        assert!(!m("bg[0-9]{4}[a-z]", "bg0100bb"));
        assert!(!m("bg[0-9]{4}[a-z]", "bg010b"));
        assert!(m("bg0[0-9][0-9]{3}a[a-z]", "bg01234ab"));
        assert!(!m("bg0[0-9][0-9]{3}a[a-z]", "bg11234ab"));
        assert!(m("bg0[0-9][0-9]{3}a[a-z][0-9]", "bg01234ab9"));
    }

    #[test]
    fn rewrites_with_groups() {
        let r = Regex::new("(bg[0-9]{5})a([a-z])").unwrap();
        assert_eq!(r.rewrite("bg01001ac", "$1b$2"), Some("bg01001bc".into()));
        assert_eq!(r.rewrite("bg01001bc", "$1b$2"), None);
    }

    #[test]
    fn operators() {
        assert!(m("a(b|c)+d?", "abcb"));
        assert!(m("a(b|c)+d?", "acd"));
        assert!(!m("a(b|c)+d?", "ad"));
        assert!(m("x.*y", "xaaay"));
        assert!(m("[^0-9]{2,3}", "abc"));
        assert!(!m("[^0-9]{2,3}", "abcd"));
        assert!(m("\\d{2}\\.", "12."));
        assert!(m("(a*)*b", "aab"));
        assert!(Regex::new("(a").is_none());
        assert!(Regex::new("a)").is_none());
        assert!(Regex::new("*a").is_none());
    }
}
