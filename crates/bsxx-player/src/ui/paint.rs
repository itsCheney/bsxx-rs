//! A small painter for the app's own screens: flat shapes, text and icons in
//! an RGBA buffer (premultiplied alpha). Positions are logical pixels, scaled
//! by `s` to the buffer's.

use crate::font::{self, Style};
use ab_glyph::{Font, FontVec, Glyph, GlyphId, PxScale, ScaleFont};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A colour as 0xRRGGBB.
pub type Rgb = u32;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn has(&self, p: (f64, f64)) -> bool {
        p.0 >= self.x && p.1 >= self.y && p.0 < self.x + self.w && p.1 < self.y + self.h
    }

    pub fn centre(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Sans,
    Bold,
    Serif,
}

/// A face, and whether it has to be thickened to look bold.
struct Loaded {
    font: FontVec,
    thicken: bool,
}

/// The faces of the app's own text: the system's Japanese faces, with the
/// user's font and a Chinese face for what they lack.
pub struct Fonts {
    faces: Vec<Loaded>,
    sans: Vec<usize>,
    bold: Vec<usize>,
    serif: Vec<usize>,
    chinese: OnceCell<Option<FontVec>>,
}

fn load_face(path: &Path) -> Option<FontVec> {
    let data = std::fs::read(path).ok()?;
    if !font::usable(&data) {
        return None;
    }
    FontVec::try_from_vec_and_index(data, 0).ok()
}

/// The bold file beside a regular one, by the names the systems use.
fn bold_sibling(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy();
    [("Regular", "Bold"), ("W3", "W6"), ("W4", "W7")]
        .iter()
        .filter(|(a, _)| name.contains(a))
        .map(|(a, b)| path.with_file_name(name.replace(a, b)))
        .find(|p| p.is_file())
}

impl Fonts {
    pub fn load(user: Option<&Path>) -> Fonts {
        let mut f = Fonts {
            faces: Vec::new(),
            sans: Vec::new(),
            bold: Vec::new(),
            serif: Vec::new(),
            chinese: OnceCell::new(),
        };
        let first = |style| {
            font::japanese_candidates(style)
                .into_iter()
                .find_map(|p| load_face(&p).map(|f| (p, f)))
        };
        let mut add = |font: Option<FontVec>, thicken: bool| {
            font.map(|font| {
                f.faces.push(Loaded { font, thicken });
                f.faces.len() - 1
            })
        };
        let bold_of = |p: &Path| bold_sibling(p).and_then(|p| load_face(&p));
        let (mut sans, mut bold, mut serif) = (None, None, None);
        if let Some((p, font)) = first(Style::Sans) {
            sans = add(Some(font), false);
            bold = add(bold_of(&p), false);
        }
        if let Some((p, font)) = first(Style::Serif) {
            serif = match bold_of(&p) {
                Some(b) => add(Some(b), false),
                None => add(Some(font), true),
            };
        }
        let user = add(user.and_then(load_face), false);
        let chain = |v: [Option<usize>; 4]| {
            let mut out: Vec<usize> = Vec::new();
            for i in v.into_iter().flatten() {
                if !out.contains(&i) {
                    out.push(i);
                }
            }
            out
        };
        f.sans = chain([sans, user, serif, None]);
        f.bold = chain([bold, sans, user, serif]);
        f.serif = chain([serif, bold, sans, user]);
        f
    }

    /// The face that draws `c`: its index (`usize::MAX` for the Chinese
    /// one), its glyph and whether to thicken it.
    fn pick(&self, face: Face, c: char) -> Option<(usize, GlyphId, bool)> {
        let chain = match face {
            Face::Sans => &self.sans,
            Face::Bold => &self.bold,
            Face::Serif => &self.serif,
        };
        for &i in chain {
            let l = &self.faces[i];
            let g = l.font.glyph_id(c);
            if g.0 != 0 {
                let plain = face == Face::Bold && !self.is_bold(i);
                return Some((i, g, l.thicken || plain));
            }
        }
        let g = self.chinese()?.glyph_id(c);
        (g.0 != 0).then_some((usize::MAX, g, face != Face::Sans))
    }

    /// The bold face is the first of its chain only when the system has one.
    fn is_bold(&self, i: usize) -> bool {
        self.bold.first() == Some(&i) && self.sans.first() != Some(&i)
    }

    fn chinese(&self) -> Option<&FontVec> {
        self.chinese
            .get_or_init(|| {
                font::chinese_candidates(Style::Sans)
                    .iter()
                    .find_map(|p| FontVec::try_from_vec_and_index(std::fs::read(p).ok()?, 0).ok())
            })
            .as_ref()
    }

    fn font(&self, i: usize) -> Option<&FontVec> {
        if i == usize::MAX {
            self.chinese()
        } else {
            self.faces.get(i).map(|l| &l.font)
        }
    }
}

/// The em size `ab_glyph` wants for a text size in pixels.
fn em(font: &FontVec, px: f32) -> PxScale {
    let upm = font.units_per_em().unwrap_or(1000.0);
    PxScale::from(px * font.height_unscaled() / upm)
}

/// A drawn glyph: coverage and its place from the pen position.
struct Mask {
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    data: Vec<u8>,
}

type GlyphKey = (usize, u16, u32, bool, bool);

pub struct Painter {
    pub px: Vec<u8>,
    pub w: usize,
    pub h: usize,
    pub s: f64,
    /// What may be drawn on, in buffer pixels.
    clip: (i32, i32, i32, i32),
    fonts: Fonts,
    glyphs: HashMap<GlyphKey, Mask>,
}

fn parts(c: Rgb) -> [u32; 3] {
    [(c >> 16) & 255, (c >> 8) & 255, c & 255]
}

impl Painter {
    pub fn new(fonts: Fonts) -> Painter {
        Painter {
            px: Vec::new(),
            w: 0,
            h: 0,
            s: 1.0,
            clip: (0, 0, 0, 0),
            fonts,
            glyphs: HashMap::new(),
        }
    }

    /// Starts a picture of `size` pixels in one colour, or see-through.
    pub fn begin(&mut self, size: (u32, u32), scale: f64, back: Option<Rgb>) {
        (self.w, self.h) = (size.0 as usize, size.1 as usize);
        self.s = scale;
        self.px.clear();
        self.px.resize(self.w * self.h * 4, 0);
        self.no_clip();
        if let Some(c) = back {
            let [r, g, b] = parts(c).map(|v| v as u8);
            for p in self.px.chunks_exact_mut(4) {
                p.copy_from_slice(&[r, g, b, 255]);
            }
        }
    }

    pub fn no_clip(&mut self) {
        self.clip = (0, 0, self.w as i32, self.h as i32);
    }

    /// Keeps the next drawing inside `r`.
    pub fn clip(&mut self, r: Rect) {
        let e = self.edges(r);
        self.clip = (
            e.0.max(0),
            e.1.max(0),
            e.2.min(self.w as i32),
            e.3.min(self.h as i32),
        );
    }

    /// Whether any of `r` can be seen.
    pub fn visible(&self, r: Rect) -> bool {
        let e = self.edges(r);
        e.0 < self.clip.2 && e.2 > self.clip.0 && e.1 < self.clip.3 && e.3 > self.clip.1
    }

    /// A rectangle's edges on whole buffer pixels.
    fn edges(&self, r: Rect) -> (i32, i32, i32, i32) {
        let p = |v: f64| (v * self.s).round() as i32;
        (p(r.x), p(r.y), p(r.x + r.w), p(r.y + r.h))
    }

    fn blend(&mut self, x: i32, y: i32, c: [u32; 3], a: u32) {
        if a == 0 || x < self.clip.0 || y < self.clip.1 || x >= self.clip.2 || y >= self.clip.3 {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 4;
        let p = &mut self.px[i..i + 4];
        for k in 0..3 {
            p[k] = ((c[k] * a + u32::from(p[k]) * (255 - a) + 127) / 255) as u8;
        }
        p[3] = (a + (u32::from(p[3]) * (255 - a) + 127) / 255) as u8;
    }

    fn span(&mut self, x0: i32, x1: i32, y: i32, c: [u32; 3], a: u32) {
        let (x0, x1) = (x0.max(self.clip.0), x1.min(self.clip.2));
        if y < self.clip.1 || y >= self.clip.3 || x0 >= x1 {
            return;
        }
        if a < 255 {
            for x in x0..x1 {
                self.blend(x, y, c, a);
            }
            return;
        }
        let at = y as usize * self.w;
        let v = [c[0] as u8, c[1] as u8, c[2] as u8, 255];
        for p in self.px[(at + x0 as usize) * 4..(at + x1 as usize) * 4].chunks_exact_mut(4) {
            p.copy_from_slice(&v);
        }
    }

    pub fn rect(&mut self, r: Rect, c: Rgb) {
        self.shape(r, [0.0; 4], c, 255);
    }

    /// A rectangle that darkens what is under it.
    pub fn shade(&mut self, r: Rect, c: Rgb, alpha: u8) {
        self.shape(r, [0.0; 4], c, u32::from(alpha));
    }

    pub fn round(&mut self, r: Rect, radius: f64, c: Rgb) {
        self.shape(r, [radius; 4], c, 255);
    }

    pub fn disc(&mut self, centre: (f64, f64), radius: f64, c: Rgb) {
        let r = Rect::new(
            centre.0 - radius,
            centre.1 - radius,
            radius * 2.0,
            radius * 2.0,
        );
        self.round(r, radius, c);
    }

    /// A rectangle with its corners rounded (top left, top right, bottom
    /// right, bottom left).
    pub fn shape(&mut self, r: Rect, radii: [f64; 4], c: Rgb, alpha: u32) {
        let (x0, y0, x1, y1) = self.edges(r);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let c = parts(c);
        let most = f64::from((x1 - x0).min(y1 - y0)) / 2.0;
        let [tl, tr, br, bl] = radii.map(|v| (v * self.s).min(most));
        for y in y0.max(self.clip.1)..y1.min(self.clip.3) {
            let cy = f64::from(y) + 0.5;
            // The corner this row goes through on each side, and how far
            // its centre is above or below.
            let side = |top: f64, bottom: f64| {
                let (t, b) = (f64::from(y0) + top - cy, cy - (f64::from(y1) - bottom));
                if t > 0.0 {
                    (top, t)
                } else if b > 0.0 {
                    (bottom, b)
                } else {
                    (0.0, 0.0)
                }
            };
            let ((lr, ld), (rr, rd)) = (side(tl, bl), side(tr, br));
            let (l, rt) = (x0 + lr.ceil() as i32, x1 - rr.ceil() as i32);
            let cover = |rad: f64, dx: f64, dy: f64| {
                ((rad - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) * f64::from(alpha)).round() as u32
            };
            for x in x0..l {
                let dx = (f64::from(x0) + lr - f64::from(x) - 0.5).max(0.0);
                self.blend(x, y, c, cover(lr, dx, ld));
            }
            self.span(l, rt, y, c, alpha);
            for x in rt.max(l)..x1 {
                let dx = (f64::from(x) + 0.5 - f64::from(x1) + rr).max(0.0);
                self.blend(x, y, c, cover(rr, dx, rd));
            }
        }
    }

    /// An RGB picture, cut to the shape of `r` and scaled to fill it.
    pub fn picture(&mut self, r: Rect, rgb: &[u8], size: (usize, usize)) {
        let (x0, y0, x1, y1) = self.edges(r);
        let (w, h) = (f64::from(x1 - x0), f64::from(y1 - y0));
        if w < 1.0 || h < 1.0 || size.0 == 0 || size.1 == 0 || rgb.len() < size.0 * size.1 * 3 {
            return;
        }
        let (sw, sh) = (size.0 as f64, size.1 as f64);
        let k = (sw / w).min(sh / h);
        let (ox, oy) = ((sw - w * k) / 2.0, (sh - h * k) / 2.0);
        let tap = |i: i32, o: f64, n: usize| {
            let u = (o + (f64::from(i) + 0.5) * k - 0.5).clamp(0.0, n as f64 - 1.0);
            let a = u as usize;
            (a, (a + 1).min(n - 1), ((u - a as f64) * 256.0) as u32)
        };
        for y in y0.max(self.clip.1)..y1.min(self.clip.3) {
            let (ya, yb, fy) = tap(y - y0, oy, size.1);
            for x in x0.max(self.clip.0)..x1.min(self.clip.2) {
                let (xa, xb, fx) = tap(x - x0, ox, size.0);
                let at = |x: usize, y: usize, k: usize| u32::from(rgb[(y * size.0 + x) * 3 + k]);
                let mut c = [0u32; 3];
                for (k, v) in c.iter_mut().enumerate() {
                    let top = at(xa, ya, k) * (256 - fx) + at(xb, ya, k) * fx;
                    let low = at(xa, yb, k) * (256 - fx) + at(xb, yb, k) * fx;
                    *v = (top * (256 - fy) + low * fy) >> 16;
                }
                self.blend(x, y, c, 255);
            }
        }
    }

    fn advance(&self, c: char, px: f32, face: Face) -> f32 {
        self.fonts
            .pick(face, c)
            .and_then(|(i, g, _)| self.fonts.font(i).map(|f| (f, g)))
            .map_or(px * 0.5, |(f, g)| f.as_scaled(em(f, px)).h_advance(g))
    }

    /// The width of a line of text.
    pub fn measure(&self, text: &str, size: f64, face: Face) -> f64 {
        let px = (size * self.s) as f32;
        let w: f32 = text.chars().map(|c| self.advance(c, px, face)).sum();
        f64::from(w) / self.s
    }

    /// Draws one character with its pen at buffer pixel (`x`, `y`); `turn`
    /// lays it on its side for vertical text.
    #[allow(clippy::too_many_arguments)]
    fn glyph(&mut self, c: char, x: f64, y: f64, px: f32, face: Face, rgb: Rgb, turn: bool) {
        let Some((i, g, thick)) = self.fonts.pick(face, c) else {
            return;
        };
        let key = (i, g.0, px.to_bits(), thick, turn);
        if !self.glyphs.contains_key(&key) {
            if self.glyphs.len() > 4000 {
                self.glyphs.clear();
            }
            let Some(f) = self.fonts.font(i) else { return };
            let mask = draw_glyph(f, g, px, thick, turn);
            self.glyphs.insert(key, mask);
        }
        let Some(m) = self.glyphs.remove(&key) else {
            return;
        };
        let (gx, gy) = (x.round() as i32 + m.x, y.round() as i32 + m.y);
        let c = parts(rgb);
        for row in 0..m.h {
            for col in 0..m.w {
                let a = u32::from(m.data[row * m.w + col]);
                self.blend(gx + col as i32, gy + row as i32, c, a);
            }
        }
        self.glyphs.insert(key, m);
    }

    /// Draws a line of text with its baseline at `y`; returns its width.
    pub fn text(&mut self, text: &str, x: f64, y: f64, size: f64, face: Face, c: Rgb) -> f64 {
        let px = (size * self.s) as f32;
        let mut at = x * self.s;
        for ch in text.chars() {
            self.glyph(ch, at, y * self.s, px, face, c, false);
            at += f64::from(self.advance(ch, px, face));
        }
        at / self.s - x
    }

    /// Text centred on `x`.
    pub fn text_mid(&mut self, text: &str, x: f64, y: f64, size: f64, face: Face, c: Rgb) {
        let w = self.measure(text, size, face);
        self.text(text, x - w / 2.0, y, size, face, c);
    }

    /// `text`, cut with an ellipsis to fit `width`.
    pub fn fit(&self, text: &str, width: f64, size: f64, face: Face) -> String {
        if self.measure(text, size, face) <= width {
            return text.to_string();
        }
        let room = width - self.measure("…", size, face);
        let (mut out, mut w) = (String::new(), 0.0);
        let px = (size * self.s) as f32;
        for c in text.chars() {
            w += f64::from(self.advance(c, px, face)) / self.s;
            if w > room {
                break;
            }
            out.push(c);
        }
        out.push('…');
        out
    }

    /// Breaks text into lines of at most `width`: at spaces, and between
    /// any two characters of a script without them.
    pub fn wrap(&self, text: &str, width: f64, size: f64, face: Face) -> Vec<String> {
        let mut lines = Vec::new();
        for para in text.lines() {
            let mut line = String::new();
            let mut word = String::new();
            let mut flush = |line: &mut String, word: &mut String| {
                if self.measure(format!("{line}{word}").trim_end(), size, face) > width
                    && !line.trim().is_empty()
                {
                    lines.push(line.trim_end().to_string());
                    line.clear();
                }
                // A word longer than a line is cut where it has to be.
                for c in word.drain(..) {
                    line.push(c);
                    if c != ' ' && line.len() > 1 && self.measure(line, size, face) > width {
                        line.pop();
                        lines.push(std::mem::take(line));
                        line.push(c);
                    }
                }
            };
            for c in para.chars() {
                word.push(c);
                if c == ' ' || c as u32 > 0x2E7F {
                    flush(&mut line, &mut word);
                }
            }
            flush(&mut line, &mut word);
            lines.push(line.trim_end().to_string());
        }
        lines
    }

    /// Draws wrapped text from the top `y`; returns the y below it.
    #[allow(clippy::too_many_arguments)]
    pub fn para(
        &mut self,
        text: &str,
        x: f64,
        y: f64,
        width: f64,
        size: f64,
        face: Face,
        c: Rgb,
    ) -> f64 {
        let step = (size * 1.42).round();
        let mut y = y;
        for l in self.wrap(text, width, size, face) {
            self.text(&l, x, y + size * 1.05, size, face, c);
            y += step;
        }
        y
    }

    /// Vertical text in columns from right to left; `right` and `top` are
    /// its corner.
    pub fn vertical(&mut self, cols: &[String], right: f64, top: f64, size: f64, c: Rgb) {
        let px = (size * self.s) as f32;
        for (n, col) in cols.iter().enumerate() {
            let left = right - size - n as f64 * size * 1.2;
            for (k, ch) in col.chars().enumerate() {
                let y = top + k as f64 * size * 1.06;
                let turn = "ー～〜-—―…‥（）()「」『』【】＝=:：".contains(ch);
                let w = f64::from(self.advance(ch, px, Face::Serif)) / self.s;
                let (dx, dy) = if "、。".contains(ch) {
                    (size * 0.55, -size * 0.55)
                } else {
                    (0.0, 0.0)
                };
                let x = left + (size - w) / 2.0 + dx;
                let base = y + size * 0.88 + dy;
                self.glyph(ch, x * self.s, base * self.s, px, Face::Serif, c, turn);
            }
        }
    }

    /// An icon in a square of `size` around `centre`.
    pub fn icon(&mut self, icon: super::icons::Icon, centre: (f64, f64), size: f64, c: Rgb) {
        let k = size * self.s / 24.0;
        let (ox, oy) = (centre.0 * self.s - 12.0 * k, centre.1 * self.s - 12.0 * k);
        let parts_ = icon.parts();
        let rgb = parts(c);
        let n = (24.0 * k).ceil() as i32 + 1;
        for j in 0..n {
            for i in 0..n {
                let (bx, by) = (ox.floor() as i32 + i, oy.floor() as i32 + j);
                let p = (
                    (f64::from(bx) + 0.5 - ox) / k,
                    (f64::from(by) + 0.5 - oy) / k,
                );
                let d = parts_
                    .iter()
                    .map(|q| q.distance(p))
                    .fold(f64::MAX, f64::min);
                let a = ((0.5 - d * k).clamp(0.0, 1.0) * 255.0) as u32;
                self.blend(bx, by, rgb, a);
            }
        }
    }
}

fn draw_glyph(font: &FontVec, id: GlyphId, px: f32, thick: bool, turn: bool) -> Mask {
    let none = Mask {
        w: 0,
        h: 0,
        x: 0,
        y: 0,
        data: Vec::new(),
    };
    let glyph: Glyph = id.with_scale(em(font, px));
    let Some(o) = font.outline_glyph(glyph) else {
        return none;
    };
    let b = o.px_bounds();
    // A missing bold face is made by drawing the glyph twice, a little apart.
    let extra = if thick {
        (px * 0.035).round().max(1.0) as usize
    } else {
        0
    };
    let (w, h) = (b.width() as usize + extra, b.height() as usize);
    let mut data = vec![0u8; w * h];
    o.draw(|x, y, v| {
        let v = (v.clamp(0.0, 1.0) * 255.0) as u8;
        for e in 0..=extra {
            let (x, y) = (x as usize + e, y as usize);
            if x < w && y < h {
                let p = &mut data[y * w + x];
                *p = (*p).max(v);
            }
        }
    });
    let m = Mask {
        w,
        h,
        x: b.min.x as i32 - (extra / 2) as i32,
        y: b.min.y as i32,
        data,
    };
    if !turn {
        return m;
    }
    // Turned a quarter to the right about the middle of the em square.
    let (cx, cy) = (px / 2.0, -px * 0.38);
    let mut data = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            data[x * h + (h - 1 - y)] = m.data[y * w + x];
        }
    }
    Mask {
        w: h,
        h: w,
        x: (cx - (m.y as f32 + h as f32 - cy)).round() as i32,
        y: (cy + (m.x as f32 - cx)).round() as i32,
        data,
    }
}
