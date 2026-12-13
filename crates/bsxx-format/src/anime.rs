//! Keyframe animation files (`eyecatch*.txt` and the like): XML-like text,
//! one or more `<layer ...>` elements holding `<frame .../>` keyframes.
//!
//! The reader is lenient. Names are case insensitive; a malformed file does
//! not fail, parsing stops where it went wrong and what was read up to there
//! is kept. Numbers are kept as written (percent stays percent); how the
//! frames are tweened is the player's business.

use crate::Result;

/// One `<layer>` element. A field is `None` when the file does not name it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layer {
    pub fps: Option<f64>,
    pub begin: Option<f64>,
    pub end: Option<f64>,
    pub continue_: bool,
    pub takeover: bool,
    pub incremental: bool,
    pub anchor: Option<(f64, f64)>,
    pub surface: Option<(f64, f64)>,
    pub count: Option<f64>,
    pub frames: Vec<Frame>,
}

/// One `<frame/>`: only the attributes it names are `Some`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub no: Option<f64>,
    pub pos: Option<(f64, f64)>,
    pub delta_pos: Option<(f64, f64)>,
    /// Percent, 0 to 100.
    pub opacity: Option<f64>,
    /// Percent, 100 is normal size.
    pub scale: Option<f64>,
    pub x_angle: Option<f64>,
    pub y_angle: Option<f64>,
    pub z_angle: Option<f64>,
    /// Visible source rectangle: x0 y0 x1 y1.
    pub view: Option<[f64; 4]>,
    pub layer: Option<f64>,
}

/// A parsed file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Anime {
    pub layers: Vec<Layer>,
}

/// Parses an animation file. Never fails on bad content (see the module
/// notes); a file that does not start with `<layer` has no layers.
pub fn parse(text: &[u8]) -> Result<Anime> {
    let mut lx = Lexer { s: text, at: 0 };
    let mut out = Anime::default();
    loop {
        if lx.next() != Tok::Char(b'<') || !is_ident(&lx.next(), "layer") {
            break;
        }
        let (layer, ok) = layer(&mut lx);
        out.layers.push(layer);
        if !ok {
            break;
        }
    }
    Ok(out)
}

/// Reads one layer after `<layer`; `false` when the text went wrong.
fn layer(lx: &mut Lexer) -> (Layer, bool) {
    let mut k = Layer::default();
    // Header. An unknown attribute or a stray number ends the parse.
    loop {
        match lx.next() {
            Tok::Char(b'>') => break,
            Tok::Ident(name) => {
                let Some(v) = lx.value() else {
                    return (k, false);
                };
                let n = nums(&v);
                let get = |i: usize| n.get(i).copied().unwrap_or(0.0);
                match name.to_ascii_lowercase().as_str() {
                    "fps" => k.fps = Some(get(0)),
                    "begin" => k.begin = Some(get(0)),
                    "end" => k.end = Some(get(0)),
                    "anchor" => k.anchor = Some((get(0), get(1))),
                    "takeover" => k.takeover = is_true(&v),
                    "continue" => k.continue_ = is_true(&v),
                    "layerincremental" => k.incremental = is_true(&v),
                    "surface" => k.surface = Some((get(0), get(1))),
                    "count" => k.count = Some(get(0)),
                    _ => return (k, false),
                }
            }
            _ => return (k, false),
        }
    }
    // Frames, until the next `<` is not followed by `frame`.
    loop {
        let at = lx.at;
        if lx.next() != Tok::Char(b'<') || !is_ident(&lx.peek(), "frame") {
            // Probably `</layer>`: leave it for the end of the element.
            lx.at = at;
            break;
        }
        lx.next();
        let mut f = Frame::default();
        loop {
            match lx.next() {
                Tok::Char(b'/') => break,
                Tok::End => return (k, false),
                Tok::Ident(name) => {
                    let name = name.to_ascii_lowercase();
                    if !FRAME_ATTRS.contains(&name.as_str()) {
                        // Unknown names are skipped, with their value.
                        let _ = lx.value();
                        continue;
                    }
                    let Some(v) = lx.value() else {
                        return (k, false);
                    };
                    let n = nums(&v);
                    let get = |i: usize| n.get(i).copied().unwrap_or(0.0);
                    match name.as_str() {
                        "no" => f.no = Some(get(0)),
                        "pos" => f.pos = Some((get(0), get(1))),
                        "delta_pos" => f.delta_pos = Some((get(0), get(1))),
                        "opacity" => f.opacity = Some(get(0)),
                        "scale" => f.scale = Some(get(0)),
                        "x_angle" => f.x_angle = Some(get(0)),
                        "y_angle" => f.y_angle = Some(get(0)),
                        "z_angle" => f.z_angle = Some(get(0)),
                        "view" => f.view = Some([get(0), get(1), get(2), get(3)]),
                        _ => f.layer = Some(get(0)),
                    }
                }
                _ => {}
            }
        }
        // The closing `>`.
        lx.next();
        k.frames.push(f);
    }
    // `</layer>` when present.
    let at = lx.at;
    if lx.next() == Tok::Char(b'<')
        && lx.next() == Tok::Char(b'/')
        && is_ident(&lx.next(), "layer")
        && lx.next() == Tok::Char(b'>')
    {
        return (k, true);
    }
    lx.at = at;
    (k, true)
}

const FRAME_ATTRS: [&str; 10] = [
    "no",
    "pos",
    "delta_pos",
    "opacity",
    "scale",
    "x_angle",
    "y_angle",
    "z_angle",
    "view",
    "layer",
];

fn is_ident(t: &Tok, name: &str) -> bool {
    matches!(t, Tok::Ident(s) if s.eq_ignore_ascii_case(name))
}

// ---- the tokenizer ----

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    End,
    Num(f64),
    Ident(String),
    Char(u8),
}

struct Lexer<'a> {
    s: &'a [u8],
    at: usize,
}

impl Lexer<'_> {
    fn next(&mut self) -> Tok {
        while self.at < self.s.len() && matches!(self.s[self.at], b' ' | b'\t' | b'\r' | b'\n') {
            self.at += 1;
        }
        let Some(&c) = self.s.get(self.at) else {
            return Tok::End;
        };
        if c == 0 {
            return Tok::End;
        }
        if c.is_ascii_digit() || matches!(c, b'.' | b'+' | b'-') {
            return Tok::Num(self.number());
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = self.at;
            // At most 31 characters; the rest starts a new token.
            while self.at < self.s.len()
                && self.at - start < 31
                && (self.s[self.at].is_ascii_alphanumeric() || self.s[self.at] == b'_')
            {
                self.at += 1;
            }
            return Tok::Ident(String::from_utf8_lossy(&self.s[start..self.at]).into_owned());
        }
        self.at += 1;
        Tok::Char(c)
    }

    /// Like the C library's `strtod` on a decimal prefix; a sign or dot with
    /// no digits gives 0.
    fn number(&mut self) -> f64 {
        let s = self.s;
        let start = self.at;
        let mut i = start;
        if matches!(s.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let digits = |i: &mut usize| {
            let from = *i;
            while s.get(*i).is_some_and(u8::is_ascii_digit) {
                *i += 1;
            }
            *i - from
        };
        let mut n = digits(&mut i);
        if s.get(i) == Some(&b'.') {
            i += 1;
            n += digits(&mut i);
        }
        if n == 0 {
            self.at = i.max(start + 1);
            return 0.0;
        }
        let mantissa_end = i;
        if matches!(s.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(s.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if digits(&mut j) > 0 {
                i = j;
            } else {
                i = mantissa_end;
            }
        }
        self.at = i;
        std::str::from_utf8(&s[start..i])
            .ok()
            .and_then(|t| t.parse().ok())
            .unwrap_or(0.0)
    }

    fn peek(&mut self) -> Tok {
        let at = self.at;
        let t = self.next();
        self.at = at;
        t
    }

    /// Reads `= " values "` and returns the values; `None` when the shape
    /// is wrong.
    fn value(&mut self) -> Option<Vec<Tok>> {
        if self.next() != Tok::Char(b'=') || self.next() != Tok::Char(b'"') {
            return None;
        }
        let mut out = Vec::new();
        loop {
            match self.next() {
                Tok::Char(b'"') => return Some(out),
                Tok::End => return None,
                t => out.push(t),
            }
        }
    }
}

fn nums(v: &[Tok]) -> Vec<f64> {
    v.iter()
        .filter_map(|t| match t {
            Tok::Num(n) => Some(*n),
            _ => None,
        })
        .collect()
}

fn is_true(v: &[Tok]) -> bool {
    matches!(v.first(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case("true"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_layer_and_frame_attributes() {
        let a = parse(
            b"<layer fps=\"60\" begin=\"2\" end=\"9\" continue=\"TRUE\" anchor=\"0 1\" \
              surface=\"4.5 6\" count=\"3\">\n\
              <frame no=\"4.5\" pos=\"10.9 -3.5\" opacity=\"50\" scale=\"150\" x_angle=\"-20\" colour=\"x y\"/>\n\
              <frame no=\"6\" delta_pos=\"1 2\" view=\"0 0 8 9\" layer=\"1\"/>\n</layer>",
        )
        .unwrap();
        assert_eq!(a.layers.len(), 1);
        let l = &a.layers[0];
        assert_eq!((l.fps, l.begin, l.end), (Some(60.0), Some(2.0), Some(9.0)));
        assert!(l.continue_ && !l.takeover);
        assert_eq!((l.anchor, l.surface), (Some((0.0, 1.0)), Some((4.5, 6.0))));
        assert_eq!(l.frames.len(), 2);
        let f = &l.frames[0];
        assert_eq!(f.no, Some(4.5));
        assert_eq!(f.pos, Some((10.9, -3.5)));
        assert_eq!(
            (f.opacity, f.scale, f.x_angle),
            (Some(50.0), Some(150.0), Some(-20.0))
        );
        assert_eq!(f.view, None);
        assert_eq!(l.frames[1].view, Some([0.0, 0.0, 8.0, 9.0]));
        assert_eq!(l.frames[1].delta_pos, Some((1.0, 2.0)));
    }

    #[test]
    fn missing_values_and_bad_text() {
        let a = parse(b"<layer></layer>").unwrap();
        assert_eq!(a.layers, vec![Layer::default()]);
        assert!(parse(b"hello").unwrap().layers.is_empty());
        // An unknown layer attribute stops the parse; the layer stays.
        let a =
            parse(b"<layer fps=\"30\" bogus=\"1\" end=\"5\"><frame no=\"1\"/></layer>").unwrap();
        assert_eq!(a.layers[0].fps, Some(30.0));
        assert_eq!(a.layers[0].end, None);
        assert!(a.layers[0].frames.is_empty());
    }

    #[test]
    fn two_layers() {
        let a = parse(b"<layer end=\"1\"><frame no=\"0\"/></layer>\r\n<layer end=\"2\"></layer>")
            .unwrap();
        assert_eq!(a.layers.len(), 2);
        assert_eq!(a.layers[1].end, Some(2.0));
    }
}
