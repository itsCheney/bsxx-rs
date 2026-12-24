//! Message text: layout, glyph rasterising and the text bitmap.
//!
//! Layout follows the original's fixed grid: every character advances by the
//! font's `width`, lines are `height` apart, a line holds `line length` cells
//! plus at most one hanging character from the `prohibited` set. Glyphs are
//! made the way the original makes them: a one-bit picture at four times the
//! size, box-filtered down by 4 x 4 into 17 alpha levels.

use ab_glyph::{point, Font, FontVec, PxScale};

/// How text is laid out.
#[derive(Debug, Clone)]
pub struct Style {
    pub width: i32,
    pub height: i32,
    pub line_length: i32,
    pub prohibited: Vec<char>,
}

/// The characters of the `prohibited` setting; `$` and a digit stand for a
/// private-use character.
pub fn prohibited_set(s: &str) -> Vec<char> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '$' && i + 1 < cs.len() && cs[i + 1].is_ascii_digit() {
            let d = cs[i + 1] as u32 - '0' as u32;
            out.push(char::from_u32(0xE000 | d).unwrap_or('$'));
            i += 2;
        } else {
            out.push(cs[i]);
            i += 1;
        }
    }
    out
}

/// One character with its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub ch: char,
    /// Pen position in pixels, relative to the text origin.
    pub x: i32,
    pub y: i32,
    pub scale: f32,
    pub color: [u8; 3],
}

/// Laid-out text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub glyphs: Vec<Placed>,
    /// Height of all lines in pixels.
    pub height: i32,
    /// Constructs that were parsed and ignored, once each.
    pub reports: Vec<String>,
}

fn hex_pair(s: &[char], at: usize) -> u8 {
    let d = |i: usize| s.get(i).and_then(|c| c.to_digit(16)).unwrap_or(0) as u8;
    d(at) * 16 + d(at + 1)
}

/// Lays text out. `base` is the colour the text starts with.
pub fn layout(text: &str, style: &Style, base: [u8; 3]) -> Layout {
    let cs: Vec<char> = text.chars().collect();
    let mut out = Layout::default();
    let (mut pen_x, mut pen_y, mut col) = (0.0f64, 0.0f64, 0.0f64);
    let mut scale = 1.0f64;
    let mut color = base;
    let mut stack: Vec<[u8; 3]> = Vec::new();
    let line_break = |pen_x: &mut f64, pen_y: &mut f64, col: &mut f64, scale: f64| {
        *pen_y += style.height as f64 * scale;
        *pen_x = 0.0;
        *col = 0.0;
    };
    let note = |out: &mut Layout, s: String| {
        if !out.reports.contains(&s) {
            out.reports.push(s);
        }
    };
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c == '\\' {
            match cs.get(i + 1) {
                Some('n') => line_break(&mut pen_x, &mut pen_y, &mut col, scale),
                Some('b') => scale = 1.5,
                Some('s') => scale = 0.75,
                Some('m') => scale = 1.0,
                Some('r') => color = base,
                // Any other escape is consumed and ignored.
                _ => {}
            }
            i += 2;
            continue;
        }
        if c == '<' {
            if let Some(len) = cs[i + 1..].iter().position(|&x| x == '>') {
                let inner = &cs[i + 1..i + 1 + len];
                i += len + 2;
                let s: String = inner.iter().collect();
                let s = s.trim_start_matches([' ', '\t']);
                let closing = s.starts_with('/');
                let s = s.trim_start_matches('/').trim_start_matches([' ', '\t']);
                let mut toks = s.split([' ', '\t', ',']).filter(|t| !t.is_empty());
                let name = toks.next().unwrap_or("");
                match (name, closing) {
                    ("color", true) => color = stack.pop().unwrap_or(base),
                    ("color", false) => {
                        stack.push(color);
                        let hex: Vec<char> = toks.next().unwrap_or("").chars().collect();
                        color = [hex_pair(&hex, 0), hex_pair(&hex, 2), hex_pair(&hex, 4)];
                    }
                    ("flash" | "img", _) => {
                        note(&mut out, format!("text tag <{name}> is not done"))
                    }
                    _ => note(&mut out, format!("text tag <{name}> ignored")),
                }
                continue;
            }
        }
        out.glyphs.push(Placed {
            ch: c,
            x: pen_x as i32,
            y: pen_y as i32,
            scale: scale as f32,
            color,
        });
        pen_x += style.width as f64 * scale;
        col += scale;
        i += 1;
        let cells = col as i32;
        if cells >= style.line_length {
            let hangs = cells < style.line_length + 1
                && cs.get(i).is_some_and(|n| style.prohibited.contains(n));
            if !hangs {
                line_break(&mut pen_x, &mut pen_y, &mut col, scale);
            }
        }
    }
    out.height = (pen_y + style.height as f64 * scale) as i32;
    out
}

/// Moves each line so that its anchor (x = 0) is at the left, centre or
/// right of the line (0, 1, 2).
pub fn align_lines(l: &mut Layout, style: &Style, align: i32) {
    if align == 0 {
        return;
    }
    let mut start = 0;
    while start < l.glyphs.len() {
        let y = l.glyphs[start].y;
        let end = l.glyphs[start..]
            .iter()
            .position(|g| g.y != y)
            .map_or(l.glyphs.len(), |p| start + p);
        let last = &l.glyphs[end - 1];
        let w = last.x + (style.width as f32 * last.scale) as i32 - l.glyphs[start].x;
        let shift = if align == 1 { w / 2 } else { w };
        for g in &mut l.glyphs[start..end] {
            g.x -= shift;
        }
        start = end;
    }
}

/// An RGBA bitmap with straight alpha, rows top-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub w: i32,
    pub h: i32,
    pub rgba: Vec<u8>,
}

impl Bitmap {
    pub fn new(w: i32, h: i32) -> Bitmap {
        let (w, h) = (w.max(0), h.max(0));
        Bitmap {
            w,
            h,
            rgba: vec![0; w as usize * h as usize * 4],
        }
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        ((0..self.w).contains(&x) && (0..self.h).contains(&y))
            .then(|| (y as usize * self.w as usize + x as usize) * 4)
    }

    pub fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        match self.at(x, y) {
            Some(o) => [
                self.rgba[o],
                self.rgba[o + 1],
                self.rgba[o + 2],
                self.rgba[o + 3],
            ],
            None => [0; 4],
        }
    }

    fn or_alpha(&mut self, x: i32, y: i32, a: u8) {
        if let Some(o) = self.at(x, y) {
            self.rgba[o + 3] |= a;
        }
    }

    /// Tints with an `0xAARRGGBB` colour: the colour of every pixel is
    /// multiplied by it and the alpha by its alpha byte over 256.
    pub fn tint_argb(&mut self, argb: u32) {
        let a = argb >> 24;
        self.tint([(argb >> 16) as u8, (argb >> 8) as u8, argb as u8]);
        for p in self.rgba.chunks_exact_mut(4) {
            p[3] = (p[3] as u32 * a >> 8) as u8;
        }
    }

    /// Multiplies the colour of every pixel by `tint`; alpha is kept.
    pub fn tint(&mut self, tint: [u8; 3]) {
        for p in self.rgba.chunks_exact_mut(4) {
            for c in 0..3 {
                p[c] = (p[c] as u32 * tint[c] as u32 / 255) as u8;
            }
        }
    }
}

/// The alpha picture of one glyph and where it goes relative to the pen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphAlpha {
    pub dx: i32,
    pub dy: i32,
    pub w: usize,
    pub h: usize,
    pub a: Vec<u8>,
}

/// Box filter from a one-bit picture at four times the size: each output
/// pixel counts the set bits n of its 4 x 4 block and gets `n * 255 >> 4`.
pub fn box_filter(mask: &[bool], w: usize, h: usize) -> (usize, usize, Vec<u8>) {
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    let mut out = vec![0u8; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            let mut n = 0u32;
            for y in by * 4..(by * 4 + 4).min(h) {
                for x in bx * 4..(bx * 4 + 4).min(w) {
                    n += mask[y * w + x] as u32;
                }
            }
            out[by * bw + bx] = ((n * 255) >> 4) as u8;
        }
    }
    (bw, bh, out)
}

/// One face for the text: the bytes of a font file and the face's number
/// in it (0 unless it is a collection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFile {
    pub data: Vec<u8>,
    pub index: u32,
}

/// Weights above this one ask for a bold face.
const BOLD_FROM: i32 = 550;

/// Whether the font file says that the face is a bold one (the style bits of
/// its `head` table).
fn is_bold(f: &FontFile) -> bool {
    let d = &f.data;
    let u16_at = |o: usize| Some(u16::from_be_bytes(d.get(o..o + 2)?.try_into().ok()?));
    let u32_at = |o: usize| Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?) as usize);
    let find = || {
        let at = if d.get(..4)? == b"ttcf" {
            u32_at(12 + f.index as usize * 4)?
        } else {
            0
        };
        let head = (0..u16_at(at + 4)? as usize)
            .map(|i| at + 12 + i * 16)
            .find(|&r| d.get(r..r + 4) == Some(b"head"))?;
        Some(u16_at(u32_at(head + 8)? + 44)? & 1 != 0)
    };
    find().unwrap_or(false)
}

/// Thickens a one-bit picture the way a bold weight is made up for a face
/// that has none: every set bit also sets the `right` bits after it and the
/// `up` bits above. The picture grows by as much.
pub fn embolden(mask: &[bool], w: usize, h: usize, right: usize, up: usize) -> Vec<bool> {
    let (nw, nh) = (w + right, h + up);
    let mut out = vec![false; nw * nh];
    for y in 0..h {
        for x in (0..w).filter(|x| mask[y * w + x]) {
            for row in y..=y + up {
                out[row * nw + x..=row * nw + x + right].fill(true);
            }
        }
    }
    out
}

/// The fonts: the faces for the main text, first choice first (each
/// character comes from the first that has it), and the game's own font
/// file with the private-use characters.
#[derive(Default)]
pub struct Fonts {
    main: Vec<FontVec>,
    /// Which of `main` are bold faces by themselves.
    bold: Vec<bool>,
    eudc: Option<FontVec>,
}

impl std::fmt::Debug for Fonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Fonts {{ main: {}, eudc: {} }}",
            self.main.len(),
            self.eudc.is_some()
        )
    }
}

fn has(f: &FontVec, ch: char) -> bool {
    f.glyph_id(ch).0 != 0
}

/// Ascent of the font at its normal size, in whole pixels.
fn ascent(font: &FontVec, px: i32) -> f32 {
    let upem = font.units_per_em().unwrap_or(1000.0);
    (font.ascent_unscaled() * px as f32 / upem).round()
}

impl Fonts {
    /// `main` holds the faces for the text, first choice first; faces that
    /// do not load are left out.
    pub fn new(main: Vec<FontFile>, eudc: Option<Vec<u8>>) -> Fonts {
        let (main, bold) = main
            .into_iter()
            .filter_map(|f| {
                let bold = is_bold(&f);
                Some((FontVec::try_from_vec_and_index(f.data, f.index).ok()?, bold))
            })
            .unzip();
        Fonts {
            main,
            bold,
            eudc: eudc.and_then(|d| FontVec::try_from_vec_and_index(d, 0).ok()),
        }
    }

    pub fn has_main(&self) -> bool {
        !self.main.is_empty()
    }

    /// The face that draws a whole text: the first face that has every
    /// character that comes from the main faces (private-use and control
    /// characters are skipped), so one message is drawn in one style. `None`
    /// when no face has them all; the characters are then taken one by one.
    pub fn face_for(&self, chars: impl IntoIterator<Item = char>) -> Option<usize> {
        let need: Vec<char> = chars
            .into_iter()
            .filter(|c| !c.is_control() && !(0xE000..=0xF8FF).contains(&(*c as u32)))
            .collect();
        self.main
            .iter()
            .position(|f| need.iter().all(|&c| has(f, c)))
    }

    /// The font and character to draw for `ch`, and whether a bold weight has
    /// to be made up for it; none when it is not drawn.
    /// `face` is a face chosen by [`Fonts::face_for`], used when it has `ch`.
    fn pick(&self, ch: char, face: Option<usize>) -> Option<(&FontVec, char, bool)> {
        let c = ch as u32;
        let eudc = self.eudc.as_ref();
        // The private-use codes are drawn with the font file the cfg names
        // (Read; one font context for all builds checked). 0xE040 to 0xE0FF
        // are looked up 0x5000 higher, with no other try; 0xE000 to
        // 0xE004 go through a table of five codes (hiragana a, i, u, e and
        // none) when that font is set.
        if (0xE040..=0xE0FF).contains(&c) {
            let shifted = char::from_u32(c + 0x5000)?;
            let f = eudc?;
            return has(f, shifted).then_some((f, shifted, false));
        }
        if (0xE000..=0xE004).contains(&c) {
            const TABLE: [u32; 5] = [0x3042, 0x3044, 0x3046, 0x3048, 0];
            let mapped = char::from_u32(TABLE[(c - 0xE000) as usize]).filter(|m| *m != '\0')?;
            let f = eudc?;
            return has(f, mapped).then_some((f, mapped, false));
        }
        if (0xE000..=0xF8FF).contains(&c) {
            return None;
        }
        // Read: any other character is asked of the main font alone (the
        // engine only calls GetGlyphOutline on it, with no font linking and
        // no try of the eudc font). The faces after the first stand in for
        // what a Windows system would hold in that one face.
        let i = face
            .filter(|&i| self.main.get(i).is_some_and(|f| has(f, ch)))
            .or_else(|| self.main.iter().position(|f| has(f, ch)))?;
        Some((&self.main[i], ch, !self.bold[i]))
    }

    /// Rasterises one character for a font of `px` pixels at `scale`.
    pub fn glyph(&self, ch: char, px: i32, scale: f32) -> Option<GlyphAlpha> {
        self.glyph_in(None, ch, px, scale)
    }

    /// Like [`Fonts::glyph`], preferring the face `face` (see
    /// [`Fonts::face_for`]).
    ///
    /// Every face is scaled by its own units per em, so the same nominal
    /// size gives the same em square in all of them.
    pub fn glyph_in(
        &self,
        face: Option<usize>,
        ch: char,
        px: i32,
        scale: f32,
    ) -> Option<GlyphAlpha> {
        self.glyph_weight(face, ch, px, scale, 0)
    }

    /// Like [`Fonts::glyph_in`] in the weight `weight` (400 is normal, 700
    /// bold; 0 leaves it to the face). The game's own font file is always
    /// drawn as it is (Read).
    pub fn glyph_weight(
        &self,
        face: Option<usize>,
        ch: char,
        px: i32,
        scale: f32,
        weight: i32,
    ) -> Option<GlyphAlpha> {
        let em = px as f32 * 4.0 * scale;
        let (font, r) = self.raster(face, ch, em, weight)?;
        let (w, h, a) = box_filter(&r.bits, r.w, r.bits.len() / r.w);
        // The grid is anchored at the top-left of the glyph's own bitmap.
        let dx = 2 + r.dx.div_euclid(4);
        let dy = 2 + (ascent(font, px) * scale + r.dy as f32 / 4.0).floor() as i32;
        Some(GlyphAlpha { dx, dy, w, h, a })
    }

    /// One character as a one-bit picture at its real size, placed relative
    /// to the pen at the top of the line.
    pub fn bits(&self, face: Option<usize>, ch: char, px: i32, weight: i32) -> Option<GlyphBits> {
        let (font, r) = self.raster(face, ch, px as f32, weight)?;
        let dy = r.dy + ascent(font, px) as i32;
        Some(GlyphBits { dy, ..r })
    }

    /// How far the pen moves for a character of a font of `px` pixels.
    pub fn advance(&self, face: Option<usize>, ch: char, px: i32) -> i32 {
        self.pick(ch, face).map_or(0, |(f, ch, _)| {
            let upem = f.units_per_em().unwrap_or(1000.0);
            (f.h_advance_unscaled(f.glyph_id(ch)) * px as f32 / upem).round() as i32
        })
    }

    /// A one-bit picture of a character whose em square is `em` pixels, with
    /// its top left relative to the pen on the base line.
    fn raster(
        &self,
        face: Option<usize>,
        ch: char,
        em: f32,
        weight: i32,
    ) -> Option<(&FontVec, GlyphBits)> {
        let (font, ch, thin) = self.pick(ch, face)?;
        let upem = font.units_per_em().unwrap_or(1000.0);
        let s = PxScale::from(em * font.height_unscaled() / upem);
        let g = font
            .glyph_id(ch)
            .with_scale_and_position(s, point(0.0, 0.0));
        let og = font.outline_glyph(g)?;
        let b = og.px_bounds();
        let (bx, mut top) = (b.min.x.floor() as i32, b.min.y.floor() as i32);
        let (mut mw, mh) = (
            (b.max.x - b.min.x).ceil() as usize,
            (b.max.y - b.min.y).ceil() as usize,
        );
        if mw == 0 || mh == 0 {
            return None;
        }
        let mut mask = vec![false; mw * mh];
        og.draw(|x, y, c| {
            if c >= 0.5 && (x as usize) < mw && (y as usize) < mh {
                mask[y as usize * mw + x as usize] = true;
            }
        });
        if thin && weight > BOLD_FROM {
            let up = (em as usize).saturating_sub(1) / 50;
            mask = embolden(&mask, mw, mh, up + 1, up);
            mw += up + 1;
            top -= up as i32;
        }
        Some((
            font,
            GlyphBits {
                dx: bx,
                dy: top,
                w: mw,
                bits: mask,
            },
        ))
    }
}

/// One glyph as a one-bit picture at its real size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphBits {
    pub dx: i32,
    pub dy: i32,
    pub w: usize,
    pub bits: Vec<bool>,
}

/// Puts one glyph's alpha picture into the bitmap with its top-left at
/// (x, y), with the outline and shadow of the original.
///
/// With `edge`, a glyph pixel becomes the colour darkened by its alpha with
/// alpha 255, and the eight neighbours of each glyph pixel get its alpha ORed
/// into theirs (colour untouched, so black unless a glyph pixel). The shadow
/// ORs the alpha into the pixel `shadow` down and right. Without `edge` the
/// pixel is the straight colour and alpha.
pub fn put_glyph(
    bmp: &mut Bitmap,
    g: &GlyphAlpha,
    x: i32,
    y: i32,
    color: [u8; 3],
    edge: bool,
    shadow: i32,
) {
    for j in 0..g.h as i32 {
        for i in 0..g.w as i32 {
            let a = g.a[j as usize * g.w + i as usize];
            if a == 0 {
                continue;
            }
            let (px, py) = (x + i, y + j);
            if let Some(o) = bmp.at(px, py) {
                if edge {
                    for (d, &c) in bmp.rgba[o..o + 3].iter_mut().zip(&color) {
                        *d = (c as u32 * a as u32 / 255) as u8;
                    }
                    bmp.rgba[o + 3] = 255;
                } else {
                    bmp.rgba[o..o + 3].copy_from_slice(&color);
                    bmp.rgba[o + 3] = a;
                }
            }
            if edge {
                for (dx, dy) in [
                    (-1, -1),
                    (0, -1),
                    (1, -1),
                    (-1, 0),
                    (1, 0),
                    (-1, 1),
                    (0, 1),
                    (1, 1),
                ] {
                    bmp.or_alpha(px + dx, py + dy, a);
                }
            }
            if shadow != 0 {
                bmp.or_alpha(px + shadow, py + shadow, a);
            }
        }
    }
}

/// Draws laid-out glyphs into a bitmap; `origin` is where the text starts.
pub fn draw_glyphs(
    bmp: &mut Bitmap,
    fonts: &Fonts,
    glyphs: &[Placed],
    origin: (i32, i32),
    px: i32,
    edge: bool,
    shadow: i32,
) {
    let face = fonts.face_for(glyphs.iter().map(|p| p.ch));
    draw_glyphs_in(bmp, fonts, face, glyphs, origin, (px, 0), edge, shadow);
}

/// [`draw_glyphs`] with the face given, for text shown a part at a time:
/// choose it from the whole text so it does not change while it grows.
/// `font` is the size in pixels and the weight.
#[allow(clippy::too_many_arguments)]
pub fn draw_glyphs_in(
    bmp: &mut Bitmap,
    fonts: &Fonts,
    face: Option<usize>,
    glyphs: &[Placed],
    origin: (i32, i32),
    font: (i32, i32),
    edge: bool,
    shadow: i32,
) {
    for p in glyphs {
        if let Some(g) = fonts.glyph_weight(face, p.ch, font.0, p.scale, font.1) {
            put_glyph(
                bmp,
                &g,
                origin.0 + p.x + g.dx,
                origin.1 + p.y + g.dy,
                p.color,
                edge,
                shadow,
            );
        }
    }
}

/// Font height in pixels for a point size.
pub fn pixel_size(points: i32) -> i32 {
    // Rounded like a multiply-then-divide with rounding.
    (points * 96 + 36) / 72
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(l: i32) -> Style {
        Style {
            width: 10,
            height: 12,
            line_length: l,
            prohibited: prohibited_set("、。$1"),
        }
    }

    fn lay(t: &str, l: i32) -> Layout {
        layout(t, &style(l), [255; 3])
    }

    fn pos(l: &Layout) -> Vec<(char, i32, i32)> {
        l.glyphs.iter().map(|g| (g.ch, g.x, g.y)).collect()
    }

    #[test]
    fn wraps_at_line_length() {
        let l = lay("abcde", 3);
        assert_eq!(
            pos(&l),
            [
                ('a', 0, 0),
                ('b', 10, 0),
                ('c', 20, 0),
                ('d', 0, 12),
                ('e', 10, 12)
            ]
        );
    }

    #[test]
    fn one_prohibited_char_hangs() {
        let l = lay("abc。d", 3);
        assert_eq!(pos(&l)[3], ('。', 30, 0));
        // The hanging char fills cell L+1, so the next one starts a line.
        assert_eq!(pos(&l)[4], ('d', 0, 12));
        // Two in a row: only the first hangs.
        let l = lay("abc。。d", 3);
        assert_eq!(pos(&l)[3], ('。', 30, 0));
        assert_eq!(pos(&l)[4], ('。', 0, 12));
    }

    #[test]
    fn private_use_digit_in_set() {
        assert_eq!(prohibited_set("a$1"), ['a', '\u{E001}']);
        let l = lay("abc\u{E001}d", 3);
        assert_eq!(pos(&l)[3].1, 30);
    }

    #[test]
    fn escapes_newline_scale_and_unknown() {
        let l = lay("a\\nb\\xc", 25);
        assert_eq!(pos(&l), [('a', 0, 0), ('b', 0, 12), ('c', 10, 12)]);
        let l = lay("\\ba\\sb\\mc", 25);
        let g = &l.glyphs;
        assert_eq!((g[0].scale, g[1].scale, g[2].scale), (1.5, 0.75, 1.0));
        // Advances follow the scale.
        assert_eq!((g[1].x, g[2].x), (15, 22));
        // A line break uses the current scale.
        let l = lay("\\ba\\nb", 25);
        assert_eq!(l.glyphs[1].y, 18);
    }

    #[test]
    fn full_line_before_newline_escape_does_not_break_twice() {
        // The backslash is not in a set made of the cfg text of the game, so
        // add it as the game's `prohibited` value does.
        let mut st = style(3);
        st.prohibited.push('\\');
        let l = layout("abc\\nd", &st, [255; 3]);
        assert_eq!(pos(&l)[3], ('d', 0, 12));
    }

    #[test]
    fn colour_tags_stack_and_reset() {
        let l = lay("<color ff0000>a<color 00FF00>b</color>c</color>d\\r", 25);
        let c: Vec<[u8; 3]> = l.glyphs.iter().map(|g| g.color).collect();
        assert_eq!(c, [[255, 0, 0], [0, 255, 0], [255, 0, 0], [255, 255, 255]]);
        let l = lay("<color 0000ff>a\\rb", 25);
        assert_eq!(l.glyphs[1].color, [255; 3]);
        // A close with nothing to pop goes back to the base colour.
        let l = lay("</color>a", 25);
        assert_eq!(l.glyphs[0].color, [255; 3]);
    }

    #[test]
    fn other_tags_are_reported_and_take_no_space() {
        let l = lay("a<flash ff0000 2>b<foo x>c<", 25);
        assert_eq!(l.glyphs.iter().map(|g| g.ch).collect::<String>(), "abc<");
        assert_eq!(l.glyphs[1].x, 10);
        assert_eq!(l.reports.len(), 2);
    }

    #[test]
    fn alignment_shifts_lines() {
        let st = style(25);
        let mut l = layout("ab\\ncde", &st, [255; 3]);
        align_lines(&mut l, &st, 1);
        assert_eq!(l.glyphs[0].x, -10);
        assert_eq!(l.glyphs[2].x, -15);
        let mut l = layout("ab", &st, [255; 3]);
        align_lines(&mut l, &st, 2);
        assert_eq!(l.glyphs[1].x, -10);
    }

    #[test]
    fn box_filter_levels() {
        // Full block, empty block, 4 of 16 bits, and a partial edge block.
        let (w, h) = (8, 4);
        let mut m = vec![false; w * h];
        for y in 0..4 {
            for x in 0..4 {
                m[y * w + x] = true;
            }
        }
        m[4] = true;
        m[5] = true;
        m[w + 4] = true;
        m[w + 5] = true;
        let (bw, bh, a) = box_filter(&m, w, h);
        assert_eq!((bw, bh), (2, 1));
        assert_eq!(a, [255, 63]);
        let (bw, _, a) = box_filter(&[true; 5], 5, 1);
        assert_eq!(bw, 2);
        assert_eq!(a, [63, 15]);
    }

    #[test]
    fn a_made_up_bold_grows_right_and_up() {
        // One bit at the bottom left of 2 x 2.
        let m = embolden(&[false, false, true, false], 2, 2, 2, 1);
        #[rustfmt::skip]
        assert_eq!(m, [
            false, false, false, false,
            true, true, true, false,
            true, true, true, false,
        ]);
        let Some(f) = load(GOTHIC) else { return };
        assert!(!is_bold(&f));
        let fonts = Fonts::new(vec![f], None);
        let sum = |w| {
            let g = fonts.glyph_weight(None, 'あ', 23, 1.0, w).unwrap();
            g.a.iter().map(|&a| a as u32).sum::<u32>()
        };
        assert_eq!(sum(400), sum(0));
        assert!(sum(1000) > sum(400) * 5 / 4);
    }

    #[test]
    fn edge_ors_alpha_into_neighbours() {
        let g = GlyphAlpha {
            dx: 0,
            dy: 0,
            w: 1,
            h: 1,
            a: vec![128],
        };
        let mut b = Bitmap::new(5, 5);
        put_glyph(&mut b, &g, 2, 2, [200, 100, 50], true, 0);
        // The glyph pixel: colour scaled by alpha, alpha forced to 255.
        assert_eq!(b.pixel(2, 2), [100, 50, 25, 255]);
        // The ring: black, alpha of the glyph pixel.
        assert_eq!(b.pixel(1, 1), [0, 0, 0, 128]);
        assert_eq!(b.pixel(3, 2), [0, 0, 0, 128]);
        assert_eq!(b.pixel(0, 0), [0; 4]);
        assert_eq!(b.pixel(4, 4), [0; 4]);
        // A second glyph beside it ORs into the ring.
        put_glyph(&mut b, &g, 4, 2, [255, 255, 255], true, 0);
        assert_eq!(b.pixel(3, 2)[3], 128);
        assert_eq!(b.pixel(3, 1)[3], 128);
    }

    #[test]
    fn shadow_goes_down_right_and_plain_mode_is_straight() {
        let g = GlyphAlpha {
            dx: 0,
            dy: 0,
            w: 1,
            h: 1,
            a: vec![100],
        };
        let mut b = Bitmap::new(6, 6);
        put_glyph(&mut b, &g, 1, 1, [9, 8, 7], false, 2);
        assert_eq!(b.pixel(1, 1), [9, 8, 7, 100]);
        assert_eq!(b.pixel(3, 3), [0, 0, 0, 100]);
        assert_eq!(b.pixel(2, 2), [0; 4]);
    }

    #[test]
    fn tint_multiplies_colour() {
        let mut b = Bitmap::new(1, 1);
        b.rgba = vec![255, 128, 0, 77];
        b.tint([255, 136, 34]);
        assert_eq!(b.pixel(0, 0), [255, 68, 0, 77]);
    }

    #[test]
    fn tint_argb_scales_alpha_by_the_colour_alpha() {
        let mut b = Bitmap::new(1, 1);
        b.rgba = vec![255, 128, 0, 200];
        b.tint_argb(0x80ff8822);
        assert_eq!(b.pixel(0, 0), [255, 68, 0, 100]);
    }

    #[test]
    fn pixel_size_follows_96_over_72() {
        assert_eq!(pixel_size(17), 23);
        assert_eq!(pixel_size(12), 16);
    }

    #[test]
    fn the_eudc_font_is_not_a_fallback_for_ordinary_characters() {
        // Needs any font file of the system; skipped without one.
        let Ok(data) = std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf") else {
            return;
        };
        let fonts = Fonts::new(Vec::new(), Some(data));
        // Read: the eudc font only draws the private-use codes.
        assert!(fonts.glyph('A', 16, 1.0).is_none());
        assert!(fonts.glyph('\u{E041}', 16, 1.0).is_none());
    }

    fn load(path: &str) -> Option<FontFile> {
        Some(FontFile {
            data: std::fs::read(path).ok()?,
            index: 0,
        })
    }

    const GOTHIC: &str = "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf";
    const ZENHEI: &str = "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc";

    #[test]
    fn one_face_is_chosen_for_the_whole_text() {
        let (Some(a), Some(b)) = (load(GOTHIC), load(ZENHEI)) else {
            return;
        };
        let fonts = Fonts::new(vec![a, b], None);
        // Kana only: the first face has it all.
        assert_eq!(fonts.face_for("あいう".chars()), Some(0));
        // A simplified-only character the Japanese face lacks moves the
        // whole text to the second face; private-use and control characters
        // do not count.
        let zh = "あ闪\u{E041}\n";
        assert!(!has(&fonts.main[0], '闪') && has(&fonts.main[1], '闪'));
        assert_eq!(fonts.face_for(zh.chars()), Some(1));
        // No face has U+10FFFF: per-glyph choice.
        assert_eq!(fonts.face_for("あ\u{10FFFF}".chars()), None);
        // Kana drawn with face 1 differ from face 0.
        let g0 = fonts.glyph_in(Some(0), 'あ', 24, 1.0).unwrap();
        let g1 = fonts.glyph_in(Some(1), 'あ', 24, 1.0).unwrap();
        assert_ne!(g0, g1);
        // A face without the character is not used for it.
        assert_eq!(
            fonts.glyph_in(Some(0), '闪', 24, 1.0),
            fonts.glyph('闪', 24, 1.0)
        );
    }

    #[test]
    fn faces_have_the_same_em_size() {
        // The ideographic "一" spans a similar width in both faces when the
        // em squares match (a face scaled by its line height would differ
        // by the ratio of its height to its em).
        let (Some(a), Some(b)) = (load(GOTHIC), load(ZENHEI)) else {
            return;
        };
        let fonts = Fonts::new(vec![a, b], None);
        let w0 = fonts.glyph_in(Some(0), '一', 40, 1.0).unwrap().w as f32;
        let w1 = fonts.glyph_in(Some(1), '一', 40, 1.0).unwrap().w as f32;
        assert!((w0 - w1).abs() <= 6.0, "{w0} vs {w1}");
        assert!(w0 > 25.0 && w0 <= 40.0);
    }

    #[test]
    fn faces_that_are_not_fonts_are_left_out() {
        let bad = FontFile {
            data: vec![1, 2, 3],
            index: 0,
        };
        assert!(!Fonts::new(vec![bad], None).has_main());
    }
}
