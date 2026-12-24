//! The route list of the museum's scene mode: a scene of the list can have
//! several routes (lines of `scene.dat` with the same place), and a click on
//! such a scene asks which one to play. Setup: `[scene rootselect]`.

use super::button::Strip;
use super::cg::{inside, strip_entry, Placed};
use super::{DrawCtx, ScreenCtx};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, Picture};
use crate::windows::text;
use std::ops::Range;

/// The id of the close button in the list's own hit ids.
pub const CLOSE: u32 = 0x7d;

/// Text colours (Read): a route not seen yet, one under the pointer, any
/// other. 0xAARRGGBB.
const LOCKED: u32 = 0x8088_8888;
const HOVER: u32 = 0xFFFF_0000;
const NORMAL: u32 = 0xFFFF_FFFF;

/// The pictures and the font of the list.
pub struct Look {
    header: Option<Picture>,
    footer: Option<Picture>,
    body: Option<Picture>,
    /// Its place counts from the header's corner.
    close: Option<Placed<Strip>>,
    /// Point size, then the step to the next character and line.
    font: [i32; 3],
    text_at: (i32, i32),
}

/// An open list.
pub struct Routes {
    /// Lines of `scene.dat`.
    pub lines: Range<usize>,
    /// The text of each and whether it was seen.
    rows: Vec<(String, bool)>,
}

impl Look {
    pub fn load(ctx: &mut ScreenCtx) -> Option<Look> {
        let sec = ctx.cfg?.section("scene rootselect")?;
        let (w, h) = ctx.size;
        let mut pic = |key: &str| sec.get(key).and_then(|n| load_picture(ctx.assets, n, w, h));
        let (header, footer, body) = (pic("header"), pic("footer"), pic("body"));
        let ints = |key: &str| {
            let v = sec.int_list(key);
            move |i: usize| v.get(i).copied().flatten().unwrap_or(0) as i32
        };
        let (font, at) = (ints("font"), ints("draw pos"));
        Some(Look {
            header,
            footer,
            body,
            close: strip_entry(ctx, sec, "close"),
            font: [font(0), font(1), font(2)],
            text_at: (at(0), at(1)),
        })
    }

    fn row(&self) -> (i32, i32) {
        size(&self.body)
    }

    /// The corner of the first row: the rows are in the middle of the
    /// screen (Read).
    fn first_row(&self, screen: (u32, u32), rows: usize) -> (i32, i32) {
        let (w, h) = self.row();
        (
            screen.0 as i32 / 2 - w / 2,
            screen.1 as i32 / 2 - h * rows as i32 / 2,
        )
    }

    fn header_at(&self, screen: (u32, u32), rows: usize) -> (i32, i32) {
        let (w, h) = size(&self.header);
        (
            screen.0 as i32 / 2 - w / 2,
            self.first_row(screen, rows).1 - h,
        )
    }

    /// The row (seen ones only) or the button at a pixel.
    pub fn hit(&self, screen: (u32, u32), r: &Routes, x: i32, y: i32) -> Option<u32> {
        let n = r.rows.len();
        if let Some(c) = &self.close {
            let (hx, hy) = self.header_at(screen, n);
            if inside(x, y, hx + c.x, hy + c.y, c.item.width, c.item.height) {
                return Some(CLOSE);
            }
        }
        let ((w, h), (rx, ry)) = (self.row(), self.first_row(screen, n));
        (0..n)
            .find(|&i| {
                r.rows[i].1
                    && inside(
                        x,
                        y,
                        rx,
                        ry + i as i32 * h,
                        w.max(0) as u32,
                        h.max(0) as u32,
                    )
            })
            .map(|i| i as u32)
    }

    pub fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas, r: &Routes, hover: Option<u32>) {
        let n = r.rows.len();
        let (hx, hy) = self.header_at(ctx.size, n);
        if let Some(p) = &self.header {
            blit(canvas, p, hx, hy, 255);
        }
        let ((_, h), (rx, ry)) = (self.row(), self.first_row(ctx.size, n));
        if let Some(p) = &self.footer {
            let x = ctx.size.0 as i32 / 2 - size(&self.footer).0 / 2;
            blit(canvas, p, x, ry + h * n as i32, 255);
        }
        for (i, (label, seen)) in r.rows.iter().enumerate() {
            let y = ry + i as i32 * h;
            if let Some(p) = &self.body {
                blit(canvas, p, rx, y, 255);
            }
            let colour = match (*seen, hover == Some(i as u32)) {
                (false, _) => LOCKED,
                (true, true) => HOVER,
                (true, false) => NORMAL,
            };
            self.label(ctx, canvas, label, colour, (rx, y));
        }
        if let Some(c) = &self.close {
            let frame = usize::from(hover == Some(CLOSE));
            c.item.draw(canvas, hx + c.x, hy + c.y, frame, 255);
        }
    }

    fn label(&self, ctx: &DrawCtx, canvas: &mut Canvas, label: &str, argb: u32, at: (i32, i32)) {
        let Some(ui) = ctx.ui else { return };
        let style = text::Style {
            width: self.font[1],
            height: self.font[2],
            line_length: 0x100,
            prohibited: Vec::new(),
        };
        let lay = text::layout(label, &style, [255; 3]);
        let (w, h) = self.row();
        let mut bmp = text::Bitmap::new(w, h);
        let px = text::pixel_size(self.font[0]);
        text::draw_glyphs(&mut bmp, ui.fonts(), &lay.glyphs, (0, 0), px, false, 0);
        bmp.tint_argb(argb);
        super::draw::blit_bitmap(canvas, &bmp, at.0 + self.text_at.0, at.1 + self.text_at.1);
    }
}

impl Routes {
    pub fn new(lines: Range<usize>, rows: Vec<(String, bool)>) -> Routes {
        Routes { lines, rows }
    }
}

fn size(p: &Option<Picture>) -> (i32, i32) {
    p.as_ref()
        .map_or((0, 0), |p| (p.width as i32, p.height as i32))
}
