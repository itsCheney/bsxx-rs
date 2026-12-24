//! The image object of the Lua scripts and the pixel work done on it.
//!
//! Rows are kept top-down and positions are screen positions; where the
//! original's bottom-up buffers show through (the gradient and the vertical
//! line) the result is kept as it is seen on the screen.

use crate::compose::{blit_part, Canvas};
use crate::picture::{HitMask, Part, Picture, BLEND_ALPHA};
use crate::windows::text::Fonts;
use std::cell::RefCell;
use std::rc::Rc;

/// An image shared between the engine and the script.
pub type DibRef = Rc<RefCell<Dib>>;

/// Weight of the text a script draws.
const TEXT_WEIGHT: i32 = 400;

/// The largest side of a plane a script may make.
const MAX_SIDE: i32 = 8192;

/// A script image.
#[derive(Debug, Clone)]
pub struct Dib {
    pub canvas: Canvas,
    /// Added to the destination when this image is drawn (Read).
    pub offset: (i32, i32),
    /// The part drawn when a blit names none: x, y, width, height.
    pub view: [i32; 4],
    pub state: i32,
    /// Number of states, the frames of a vertical strip.
    pub states: i32,
    pub blend: u8,
    /// Global alpha.
    pub alpha: u8,
    /// The picture name, for the hit test.
    pub name: Option<String>,
    /// The hit mask once it was looked for.
    pub mask: Option<Option<Rc<HitMask>>>,
}

/// A rectangle cut out of an image, ready to be drawn.
pub struct Piece {
    part: Part,
    /// The source's offset, and how far the cut moved the start.
    shift: (i32, i32),
}

/// A colour number `0xAARRGGBB` as RGBA.
pub fn rgba_of(argb: u32) -> [u8; 4] {
    [
        (argb >> 16) as u8,
        (argb >> 8) as u8,
        argb as u8,
        (argb >> 24) as u8,
    ]
}

impl Dib {
    /// An empty image.
    pub fn empty() -> Dib {
        Dib::from_canvas(Canvas::new(0, 0))
    }

    pub fn from_canvas(canvas: Canvas) -> Dib {
        let view = [0, 0, canvas.width as i32, canvas.height as i32];
        Dib {
            canvas,
            offset: (0, 0),
            view,
            state: 0,
            states: 1,
            blend: BLEND_ALPHA,
            alpha: 255,
            name: None,
            mask: None,
        }
    }

    /// A plane of one raw colour; `None` for a size that cannot be made.
    pub fn plane(w: i32, h: i32, argb: u32) -> Option<Dib> {
        if !(0..=MAX_SIDE).contains(&w) || !(0..=MAX_SIDE).contains(&h) {
            return None;
        }
        let mut c = Canvas::new(w as u32, h as u32);
        for px in c.rgba.chunks_exact_mut(4) {
            px.copy_from_slice(&rgba_of(argb));
        }
        Some(Dib::from_canvas(c))
    }

    /// A picture as an image of `views` states. A picture of one part of
    /// its own size keeps its pixels, mode and offset; other pictures are
    /// flattened onto their canvas.
    pub fn from_picture(pic: &Picture, views: i32) -> Dib {
        let mut d = match pic.parts.as_slice() {
            [p] if (p.width, p.height) == (pic.width, pic.height) => {
                let mut d = Dib::from_canvas(Canvas {
                    width: p.width,
                    height: p.height,
                    rgba: p.rgba.clone(),
                });
                d.blend = p.blend;
                d.alpha = p.opacity;
                d.offset = (p.x, p.y);
                d
            }
            parts => {
                let mut c = Canvas::new(pic.width, pic.height);
                for p in parts {
                    blit_part(&mut c, p, p.x, p.y, 255);
                }
                Dib::from_canvas(c)
            }
        };
        d.states = views.max(1);
        d.view[3] = d.height() / d.states;
        d
    }

    pub fn width(&self) -> i32 {
        self.canvas.width as i32
    }

    pub fn height(&self) -> i32 {
        self.canvas.height as i32
    }

    pub fn set_state(&mut self, n: i32) {
        if (0..self.states).contains(&n) && n != self.state {
            self.state = n;
            self.view[1] = self.height() / self.states * n;
        }
    }

    /// Whether the point, in the coordinates the image is drawn at, is on a
    /// non-zero pixel of the hit mask. Only 8-bit images have one (Read).
    pub fn is_hit(&self, x: i32, y: i32) -> bool {
        let (x, y) = (x.wrapping_sub(self.offset.0), y.wrapping_sub(self.offset.1));
        matches!(&self.mask, Some(Some(m)) if m.at(x, y))
    }

    /// Cuts `rect` (the view when `None`) out, mirrored when `flip`. With a
    /// tint the colour is replaced and the alpha kept. `None` when nothing
    /// of the rectangle is in the image or the image is not drawn at all.
    pub fn piece(
        &self,
        rect: Option<[i32; 4]>,
        flip: bool,
        tint: Option<[u8; 3]>,
    ) -> Option<Piece> {
        let [x, y, w, h] = rect.unwrap_or(self.view).map(i64::from);
        let (x0, y0) = (x.max(0), y.max(0));
        let x1 = (x + w).min(self.width().into());
        let y1 = (y + h).min(self.height().into());
        if x1 <= x0 || y1 <= y0 || self.alpha == 0 {
            return None;
        }
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let stride = self.canvas.width as usize * 4;
        let mut rgba = Vec::with_capacity(w * h * 4);
        for row in y0 as usize..y1 as usize {
            let at = row * stride + x0 as usize * 4;
            let line = &self.canvas.rgba[at..at + w * 4];
            if flip {
                rgba.extend(line.chunks_exact(4).rev().flatten());
            } else {
                rgba.extend_from_slice(line);
            }
        }
        if let Some(t) = tint {
            for px in rgba.chunks_exact_mut(4) {
                px[..3].copy_from_slice(&t);
            }
        }
        Some(Piece {
            part: Part {
                x: 0,
                y: 0,
                width: w as u32,
                height: h as u32,
                rgba,
                blend: if tint.is_some() {
                    BLEND_ALPHA
                } else {
                    self.blend
                },
                opacity: self.alpha,
            },
            shift: (
                self.offset.0.wrapping_add((x0 - x) as i32),
                self.offset.1.wrapping_add((y0 - y) as i32),
            ),
        })
    }

    /// Draws a piece at (x, y). False when it starts past the right or the
    /// bottom edge.
    pub fn paste(&mut self, x: i32, y: i32, piece: &Piece) -> bool {
        let (x, y) = (
            x.saturating_add(piece.shift.0),
            y.saturating_add(piece.shift.1),
        );
        if x >= self.width() || y >= self.height() {
            return false;
        }
        blit_part(&mut self.canvas, &piece.part, x, y, 255);
        true
    }

    /// The rectangle clamped to the image and to `limit`, as
    /// left, top, right, bottom.
    fn clamp(&self, rect: [i32; 4], limit: (i32, i32)) -> Option<(i32, i32, i32, i32)> {
        let [x, y, w, h] = rect;
        let r = x.saturating_add(w).min(self.width()).min(limit.0);
        let b = y.saturating_add(h).min(self.height()).min(limit.1);
        let (x, y) = (x.max(0), y.max(0));
        (r > x && b > y).then_some((x, y, r, b))
    }

    fn at(&self, x: i32, y: i32) -> usize {
        (y as usize * self.canvas.width as usize + x as usize) * 4
    }

    pub fn put(&mut self, x: i32, y: i32, rgba: [u8; 4]) {
        if (0..self.width()).contains(&x) && (0..self.height()).contains(&y) {
            let at = self.at(x, y);
            self.canvas.rgba[at..at + 4].copy_from_slice(&rgba);
        }
    }

    pub fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        if !(0..self.width()).contains(&x) || !(0..self.height()).contains(&y) {
            return [0; 4];
        }
        let at = self.at(x, y);
        self.canvas.rgba[at..at + 4].try_into().expect("four bytes")
    }

    /// Fills the screen rectangle: alpha 255 overwrites, else the colour is
    /// blended and the alpha of the image stays (Read).
    pub fn fill(&mut self, a: i32, rgb: [u8; 3], screen: (i32, i32)) {
        let a = a & 0xFF;
        let Some((l, t, r, b)) = self.clamp([0, 0, screen.0, screen.1], screen) else {
            return;
        };
        if a == 0 {
            return;
        }
        for y in t..b {
            let (from, to) = (self.at(l, y), self.at(r, y));
            for d in self.canvas.rgba[from..to].chunks_exact_mut(4) {
                if a == 255 {
                    d.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                } else {
                    for c in 0..3 {
                        let (s, v) = (i32::from(rgb[c]), i32::from(d[c]));
                        d[c] = (v + (((s - v) * a) >> 8)) as u8;
                    }
                }
            }
        }
    }

    /// Inverts the colour in the rectangle.
    pub fn reverse(&mut self, rect: [i32; 4], screen: (i32, i32)) {
        let Some((l, t, r, b)) = self.clamp(rect, screen) else {
            return;
        };
        for y in t..b {
            let (from, to) = (self.at(l, y), self.at(r, y));
            for d in self.canvas.rgba[from..to].chunks_exact_mut(4) {
                for v in &mut d[..3] {
                    *v ^= 0xFF;
                }
            }
        }
    }

    /// A linear gradient from `c0` at `from` to `c1` at `to`, with the rows
    /// of the rectangle upside down (Read). Interpolated pixels keep the
    /// alpha of the last end colour written.
    pub fn gradient(&mut self, rect: [i32; 4], from: (i32, i32), to: (i32, i32), c0: u32, c1: u32) {
        let Some((l, t, r, b)) = self.clamp(rect, (i32::MAX, i32::MAX)) else {
            return;
        };
        let (dx, dy) = (
            f64::from(to.0) - f64::from(from.0),
            f64::from(to.1) - f64::from(from.1),
        );
        let len = dx * dx + dy * dy;
        let (c0, c1) = (rgba_of(c0), rgba_of(c1));
        let mut alpha = 255;
        for k in 0..b - t {
            let (py, row) = (t + k, b - 1 - k);
            for px in l..r {
                let s = if len == 0.0 {
                    0.0
                } else {
                    (f64::from(px - from.0) * dx + f64::from(py - from.1) * dy) / len
                };
                let c = if s <= 0.0 || s >= 1.0 {
                    let c = if s >= 1.0 { c1 } else { c0 };
                    alpha = c[3];
                    c
                } else {
                    let mix = |i: usize| {
                        (f64::from(c0[i]) + (f64::from(c1[i]) - f64::from(c0[i])) * s) as u8
                    };
                    [mix(0), mix(1), mix(2), alpha]
                };
                self.put(px, row, c);
            }
        }
    }

    /// A line of raw pixels without its end point, clipped to the view size.
    /// A vertical line always starts at the bottom row of the image,
    /// whatever its y is (Read).
    pub fn line(&mut self, a: (i32, i32), b: (i32, i32), color: u32) {
        if color == 0 {
            return;
        }
        let c = rgba_of(color);
        let (vw, vh) = (self.view[2], self.view[3]);
        let off = |p: (i32, i32)| {
            (
                i64::from(p.0) - i64::from(self.offset.0),
                i64::from(p.1) - i64::from(self.offset.1),
            )
        };
        let (a, b) = (off(a), off(b));
        let (w, h) = (i64::from(vw), i64::from(vh));
        if a.0 == b.0 {
            if (0..w).contains(&a.0) {
                let bottom = self.height() - 1;
                let n = (b.1 - a.1).abs().min(h).min(self.height().into());
                for k in 0..n as i32 {
                    self.put(a.0 as i32, bottom - k, c);
                }
            }
            return;
        }
        let (dx, dy) = ((b.0 - a.0).abs(), -(b.1 - a.1).abs());
        // A line far outside the image is not walked.
        if dx.max(-dy) > 1 << 16 {
            return;
        }
        let (sx, sy) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
        let (mut x, mut y, mut err) = (a.0, a.1, dx + dy);
        while (x, y) != b {
            if (0..w).contains(&x) && (0..h).contains(&y) {
                self.put(x as i32, y as i32, c);
            }
            let e = 2 * err;
            if e >= dy {
                err += dy;
                x += sx;
            }
            if e <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// One line of one-bit glyphs written with the raw colour, without soft
    /// edges or markup.
    pub fn text(
        &mut self,
        fonts: &Fonts,
        at: (i32, i32),
        px: i32,
        text: &str,
        color: u32,
        scale: f64,
    ) {
        let c = rgba_of(if color == 0 { u32::MAX } else { color });
        let px = (f64::from(px) * scale).round().clamp(0.0, 512.0) as i32;
        let face = fonts.face_for(text.chars());
        let mut pen = at.0;
        for ch in text.chars().take(1024) {
            if let Some(g) = fonts.bits(face, ch, px, TEXT_WEIGHT) {
                for (n, _) in g.bits.iter().enumerate().filter(|(_, &b)| b) {
                    let (i, j) = ((n % g.w) as i32, (n / g.w) as i32);
                    self.put(
                        pen.saturating_add(g.dx + i),
                        at.1.saturating_add(g.dy + j),
                        c,
                    );
                }
            }
            pen = pen.saturating_add(fonts.advance(face, ch, px));
        }
    }

    /// Text in the cells of a font picture of 32 columns and 3 rows that
    /// starts at the blank. The step is the view width when one was set.
    pub fn ascii_text(&mut self, font: &Dib, at: (i32, i32), text: &[u8], color: u32) {
        let (cw, ch) = (font.width() / 32, font.height() / 3);
        let step = if font.view[2] != font.width() {
            font.view[2]
        } else {
            cw
        };
        let tint = (color != 0).then(|| {
            let [r, g, b, _] = rgba_of(color);
            [r, g, b]
        });
        let mut x = at.0;
        for &b in text.iter().filter(|b| (0x20..0x7F).contains(*b)).take(1024) {
            let n = i32::from(b) - 0x20;
            let cell = [n % 32 * cw, n / 32 * ch, cw, ch];
            if let Some(p) = font.piece(Some(cell), false, tint) {
                self.paste(x, at.1, &p);
            }
            x = x.saturating_add(step);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(w: i32, h: i32) -> Dib {
        Dib::plane(w, h, 0).unwrap()
    }

    #[test]
    fn copy_uses_view_offset_states_and_flip() {
        let mut pic = Picture::solid(2, 4, [0, 0, 0, 255]);
        for (i, px) in pic.parts[0].rgba.chunks_exact_mut(4).enumerate() {
            px[0] = 20 * i as u8;
        }
        pic.parts[0].blend = crate::picture::BLEND_COPY;
        pic.parts[0].x = 1;
        let mut src = Dib::from_picture(&pic, 2);
        assert_eq!(src.offset, (1, 0));
        assert_eq!(src.view, [0, 0, 2, 2]);
        src.set_state(1);
        src.set_state(2);
        assert_eq!((src.state, src.view), (1, [0, 2, 2, 2]));
        let mut dst = plane(4, 4);
        assert!(dst.paste(0, 0, &src.piece(None, false, None).unwrap()));
        assert_eq!(dst.pixel(1, 0)[0], 80);
        assert_eq!(dst.pixel(2, 1)[0], 140);
        assert!(dst.paste(0, 0, &src.piece(None, true, None).unwrap()));
        assert_eq!(dst.pixel(1, 0)[0], 100);
        // A rectangle that hangs over the left edge of the source moves on.
        let p = src.piece(Some([-1, 0, 2, 1]), false, None).unwrap();
        let mut dst = plane(4, 4);
        assert!(dst.paste(0, 0, &p));
        assert_eq!(dst.pixel(1, 0), [0; 4]);
        assert_eq!(dst.pixel(2, 0)[3], 255);
        assert!(!dst.paste(3, 0, &p));
        assert!(src.piece(Some([5, 0, 1, 1]), false, None).is_none());
    }

    #[test]
    fn copy_blends_like_the_layers() {
        let src = Dib::plane(1, 1, 0xFF64_0000).unwrap();
        let mut dst = Dib::plane(1, 1, 0).unwrap();
        dst.paste(0, 0, &src.piece(None, false, None).unwrap());
        assert_eq!(dst.pixel(0, 0), [99, 0, 0, 254]);
    }

    #[test]
    fn fill_reverse_and_gradient() {
        let mut d = plane(4, 3);
        d.fill(255, [10, 20, 30], (3, 3));
        assert_eq!(d.pixel(2, 2), [10, 20, 30, 255]);
        assert_eq!(d.pixel(3, 2), [0; 4]);
        d.fill(128, [110, 20, 30], (3, 3));
        assert_eq!(d.pixel(0, 0), [60, 20, 30, 255]);
        d.reverse([1, 1, 9, 9], (4, 3));
        assert_eq!(d.pixel(1, 1), [195, 235, 225, 255]);
        assert_eq!(d.pixel(0, 0), [60, 20, 30, 255]);
        // Top to bottom in the arguments, bottom to top on the screen.
        let mut d = plane(1, 3);
        d.gradient([0, 0, 1, 3], (0, 0), (0, 2), 0x8000_0000, 0xFF64_0000);
        assert_eq!(d.pixel(0, 2), [0, 0, 0, 128]);
        assert_eq!(d.pixel(0, 1), [50, 0, 0, 128]);
        assert_eq!(d.pixel(0, 0), [100, 0, 0, 255]);
    }

    #[test]
    fn lines_leave_out_the_end_and_vertical_ones_start_at_the_bottom() {
        let mut d = plane(5, 5);
        d.line((0, 1), (3, 1), 0xFF01_0203);
        assert_eq!(d.pixel(2, 1), [1, 2, 3, 255]);
        assert_eq!(d.pixel(3, 1), [0; 4]);
        d.line((4, 0), (4, 2), 0xFF01_0203);
        assert_eq!(d.pixel(4, 4)[3], 255);
        assert_eq!(d.pixel(4, 3)[3], 255);
        assert_eq!(d.pixel(4, 0)[3], 0);
        d.line((0, 0), (2, 2), 0);
        assert_eq!(d.pixel(0, 0), [0; 4]);
    }

    #[test]
    fn ascii_cells_and_step() {
        // 32 x 3 cells of one pixel; the red value is the cell number.
        let mut font = plane(32, 3);
        for n in 0..96 {
            font.put(n % 32, n / 32, [n as u8, 0, 0, 255]);
        }
        let mut d = plane(6, 1);
        d.ascii_text(&font, (0, 0), "A\n!".as_bytes(), 0);
        assert_eq!(d.pixel(0, 0)[0], 32);
        assert_eq!(d.pixel(2, 0), [0; 4]);
        assert_eq!(d.pixel(1, 0)[3], 254);
        font.view[2] = 3;
        let mut d = plane(6, 1);
        d.ascii_text(&font, (0, 0), b"AB", 0xFF00_FF00);
        assert_eq!(d.pixel(0, 0), [0, 253, 0, 254]);
        assert_eq!(d.pixel(3, 0), [0, 253, 0, 254]);
    }

    #[test]
    fn hit_is_taken_from_the_mask_at_the_offset() {
        let mut d = plane(2, 1);
        d.offset = (10, 0);
        d.mask = Some(Some(Rc::new(HitMask {
            width: 2,
            height: 1,
            hit: vec![false, true],
        })));
        assert!(d.is_hit(11, 0));
        assert!(!d.is_hit(10, 0) && !d.is_hit(1, 0));
    }
}
