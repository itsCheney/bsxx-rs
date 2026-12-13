//! Named keyframe scripts: the text files that layer action type 6 and the
//! attach opcode play (`<layer ...>` with `<frame .../>` lines).
//!
//! The parser follows the engine's: a small tokenizer, no comments, case
//! insensitive names. A malformed file does not fail; parsing stops where it
//! went wrong and what was stored up to there is used.

use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};

/// Frames per second when the file gives none.
pub const DEFAULT_FPS: f64 = 29.97;

/// A sparse track: values by frame number.
type Track<T> = BTreeMap<i32, T>;

/// What a script gives for one frame; a track without keys gives `None`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub pos: Option<(i32, i32)>,
    pub delta_pos: Option<(i32, i32)>,
    /// Visible source rectangle: x0 y0 x1 y1.
    pub view: Option<[i32; 4]>,
    /// 0 to 1 (the file has percent).
    pub opacity: Option<f64>,
    /// 1 is normal size (the file has percent).
    pub scale: Option<f64>,
    pub angles: Option<(f64, f64, f64)>,
    pub layer: Option<i32>,
}

/// A parsed script.
#[derive(Debug, Clone, PartialEq)]
pub struct Keyframes {
    pub fps: f64,
    pub begin: i32,
    pub end: i32,
    pub anchor: (f64, f64),
    pub takeover: bool,
    pub continue_: bool,
    pub incremental: bool,
    pub surface: (i32, i32),
    pub count: i32,
    pos: Track<(i32, i32)>,
    delta_pos: Track<(i32, i32)>,
    view: Track<[i32; 4]>,
    opacity: Track<f64>,
    scale: Track<f64>,
    x_angle: Track<f64>,
    y_angle: Track<f64>,
    z_angle: Track<f64>,
    layer: Track<i32>,
}

impl Keyframes {
    fn new() -> Keyframes {
        Keyframes {
            fps: DEFAULT_FPS,
            begin: 0,
            end: 0,
            anchor: (0.5, 0.5),
            takeover: false,
            continue_: false,
            incremental: false,
            surface: (0, 0),
            count: 1,
            pos: Track::new(),
            delta_pos: Track::new(),
            view: Track::new(),
            opacity: Track::new(),
            scale: Track::new(),
            x_angle: Track::new(),
            y_angle: Track::new(),
            z_angle: Track::new(),
            layer: Track::new(),
        }
    }

    /// Whether any frame sets an opacity.
    pub fn has_opacity(&self) -> bool {
        !self.opacity.is_empty()
    }

    /// Whether any frame sets a rotation.
    pub fn has_angles(&self) -> bool {
        !(self.x_angle.is_empty() && self.y_angle.is_empty() && self.z_angle.is_empty())
    }

    /// Whether any frame sets a view rectangle.
    pub fn has_view(&self) -> bool {
        !self.view.is_empty()
    }

    /// Frame number at `elapsed_ms` after the start.
    pub fn frame_at(&self, elapsed_ms: u64) -> i32 {
        (elapsed_ms as f64 * self.fps / 1000.0).floor() as i32
    }

    /// Length of one pass in ms (the restart distance of a loop).
    pub fn loop_ms(&self) -> u64 {
        (999.0 / self.fps + 1000.0 / self.fps * self.end as f64)
            .ceil()
            .max(0.0) as u64
    }

    /// Time of the start of frame `n`, rounded up to a whole ms.
    pub fn frame_start_ms(&self, n: i32) -> u64 {
        (n.max(0) as f64 * 1000.0 / self.fps).ceil() as u64
    }

    /// The values at frame `f`; `None` outside begin..=end.
    pub fn sample(&self, f: i32) -> Option<State> {
        if f < self.begin || f > self.end {
            return None;
        }
        let angle = |t: &Track<f64>| interp_f(t, f);
        let angles = if self.has_angles() {
            Some((
                angle(&self.x_angle).unwrap_or(0.0),
                angle(&self.y_angle).unwrap_or(0.0),
                angle(&self.z_angle).unwrap_or(0.0),
            ))
        } else {
            None
        };
        Some(State {
            pos: interp_pair(&self.pos, f),
            delta_pos: interp_pair(&self.delta_pos, f),
            view: interp_view(&self.view, f),
            opacity: interp_f(&self.opacity, f),
            scale: interp_f(&self.scale, f),
            angles,
            layer: self.layer_at(f),
        })
    }

    /// The layer (sub-picture) track is a step track: the value of the first
    /// key at or after `f`, else the last key. (Read: the next key, not the
    /// previous one.)
    fn layer_at(&self, f: i32) -> Option<i32> {
        let (k, v) = self
            .layer
            .range(f..)
            .next()
            .or_else(|| self.layer.iter().next_back())?;
        Some(if self.incremental { v + (f - k) } else { *v })
    }
}

/// The two keys around `f`: the previous (if any) and the next one. With no
/// next key the last key is returned alone; before the first key, the first.
type Key<T> = Option<(i32, T)>;

fn around<T: Copy>(t: &Track<T>, f: i32) -> Option<(Key<T>, Key<T>)> {
    if t.is_empty() {
        return None;
    }
    let next = t
        .range((Excluded(f), Unbounded))
        .next()
        .map(|(k, v)| (*k, *v));
    let prev = t.range(..=f).next_back().map(|(k, v)| (*k, *v));
    Some((prev, next))
}

fn interp_f(t: &Track<f64>, f: i32) -> Option<f64> {
    match around(t, f)? {
        (Some((pk, p)), Some((nk, n))) => {
            let u = (f - pk) as f64 / (nk - pk) as f64;
            Some(p + (n - p) * u)
        }
        (Some((_, p)), None) => Some(p),
        (None, Some((_, n))) => Some(n),
        (None, None) => None,
    }
}

/// Integers interpolate as `P + floor((N - P) * t)`.
fn lerp_i(p: i32, n: i32, u: f64) -> i32 {
    p.wrapping_add(((n.wrapping_sub(p)) as f64 * u).floor() as i32)
}

fn interp_pair(t: &Track<(i32, i32)>, f: i32) -> Option<(i32, i32)> {
    match around(t, f)? {
        (Some((pk, p)), Some((nk, n))) => {
            let u = (f - pk) as f64 / (nk - pk) as f64;
            Some((lerp_i(p.0, n.0, u), lerp_i(p.1, n.1, u)))
        }
        (Some((_, p)), None) => Some(p),
        (None, Some((_, n))) => Some(n),
        (None, None) => None,
    }
}

fn interp_view(t: &Track<[i32; 4]>, f: i32) -> Option<[i32; 4]> {
    match around(t, f)? {
        (Some((pk, p)), Some((nk, n))) => {
            let u = (f - pk) as f64 / (nk - pk) as f64;
            Some([0, 1, 2, 3].map(|i| lerp_i(p[i], n[i], u)))
        }
        (Some((_, p)), None) => Some(p),
        (None, Some((_, n))) => Some(n),
        (None, None) => None,
    }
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

fn fl(x: f64) -> i32 {
    x.floor() as i32
}

#[derive(Default)]
struct Frame {
    no: Option<i32>,
    pos: Option<(i32, i32)>,
    delta_pos: Option<(i32, i32)>,
    opacity: Option<f64>,
    scale: Option<f64>,
    x_angle: Option<f64>,
    y_angle: Option<f64>,
    z_angle: Option<f64>,
    view: Option<[i32; 4]>,
    layer: Option<i32>,
}

/// Parses a script. `number` is added to `no`, `begin` and `end`.
pub fn parse(text: &[u8], number: i32) -> Keyframes {
    let mut k = Keyframes::new();
    let mut lx = Lexer { s: text, at: 0 };
    if lx.next() != Tok::Char(b'<') || !is_ident(&lx.next(), "layer") {
        return k;
    }
    // Header. An unknown attribute or a stray number ends the parse.
    loop {
        match lx.next() {
            Tok::Char(b'>') => break,
            Tok::Ident(name) => {
                let Some(v) = lx.value() else { return k };
                let n = nums(&v);
                let get = |i: usize| n.get(i).copied().unwrap_or(0.0);
                match name.to_ascii_lowercase().as_str() {
                    "fps" => k.fps = get(0),
                    "begin" => k.begin = fl(get(0)).wrapping_add(number),
                    "end" => k.end = fl(get(0)).wrapping_add(number),
                    "anchor" => k.anchor = (get(0), get(1)),
                    "takeover" => k.takeover = is_true(&v),
                    "continue" => k.continue_ = is_true(&v),
                    "layerincremental" => k.incremental = is_true(&v),
                    "surface" => k.surface = (fl(get(0)), fl(get(1))),
                    "count" => k.count = fl(get(0)),
                    _ => return k,
                }
            }
            _ => return k,
        }
    }
    if k.fps <= 0.0 {
        // Guess: a zero or negative rate would divide by zero; use the default.
        k.fps = DEFAULT_FPS;
    }
    // Frames, until the next `<` is not followed by `frame`.
    loop {
        if lx.next() != Tok::Char(b'<') || !is_ident(&lx.peek(), "frame") {
            break;
        }
        lx.next();
        let mut f = Frame::default();
        loop {
            match lx.next() {
                Tok::Char(b'/') => break,
                Tok::End => return k,
                Tok::Ident(name) => {
                    let known = [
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
                    let name = name.to_ascii_lowercase();
                    if !known.contains(&name.as_str()) {
                        // Unknown names are skipped, with their value.
                        let _ = lx.value();
                        continue;
                    }
                    let Some(v) = lx.value() else { return k };
                    let n = nums(&v);
                    let get = |i: usize| n.get(i).copied().unwrap_or(0.0);
                    match name.as_str() {
                        "no" => f.no = Some(fl(get(0)).wrapping_add(number)),
                        "pos" => f.pos = Some((fl(get(0)), fl(get(1)))),
                        "delta_pos" => f.delta_pos = Some((fl(get(0)), fl(get(1)))),
                        "opacity" => f.opacity = Some(get(0) / 100.0),
                        "scale" => f.scale = Some(get(0) / 100.0),
                        "x_angle" => f.x_angle = Some(get(0)),
                        "y_angle" => f.y_angle = Some(get(0)),
                        "z_angle" => f.z_angle = Some(get(0)),
                        "view" => f.view = Some([fl(get(0)), fl(get(1)), fl(get(2)), fl(get(3))]),
                        _ => f.layer = Some(fl(get(0))),
                    }
                }
                _ => {}
            }
        }
        // The closing `>`.
        lx.next();
        let key = f.no.unwrap_or(0);
        macro_rules! put {
            ($field:ident) => {
                if let Some(v) = f.$field {
                    k.$field.insert(key, v);
                }
            };
        }
        put!(pos);
        put!(delta_pos);
        put!(opacity);
        put!(scale);
        put!(x_angle);
        put!(y_angle);
        put!(z_angle);
        put!(view);
        put!(layer);
    }
    k
}

fn is_ident(t: &Tok, name: &str) -> bool {
    matches!(t, Tok::Ident(s) if s.eq_ignore_ascii_case(name))
}
