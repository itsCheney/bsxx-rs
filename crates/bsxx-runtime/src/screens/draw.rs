//! Small drawing helpers the museum and the backlog share.

use super::button::Strip;
use crate::compose::{blit_part, Canvas};
use crate::picture::{Part, BLEND_ALPHA};
use crate::windows::text::Bitmap;

/// Draws a text bitmap with its top-left corner at (x, y).
pub fn blit_bitmap(canvas: &mut Canvas, b: &Bitmap, x: i32, y: i32) {
    let part = Part {
        x: 0,
        y: 0,
        width: b.w.max(0) as u32,
        height: b.h.max(0) as u32,
        rgba: b.rgba.clone(),
        blend: BLEND_ALPHA,
        opacity: 255,
    };
    blit_part(canvas, &part, x, y, 255);
}

/// Fills a rectangle (x, y, w, h) with a colour, blended by its alpha.
pub fn fill(canvas: &mut Canvas, rect: (i32, i32, i32, i32), rgba: [u8; 4]) {
    let (w, h) = (rect.2.max(0) as usize, rect.3.max(0) as usize);
    let part = Part {
        x: 0,
        y: 0,
        width: w as u32,
        height: h as u32,
        rgba: rgba.repeat(w * h),
        blend: BLEND_ALPHA,
        opacity: 255,
    };
    blit_part(canvas, &part, rect.0, rect.1, 255);
}

/// The rows `from..to` of a part, as a part of its own.
pub fn crop_rows(part: &Part, from: u32, to: u32) -> Part {
    let to = to.min(part.height);
    let from = from.min(to);
    let row = part.width as usize * 4;
    Part {
        x: 0,
        y: 0,
        width: part.width,
        height: to - from,
        rgba: part.rgba[from as usize * row..to as usize * row].to_vec(),
        blend: part.blend,
        opacity: part.opacity,
    }
}

/// The columns `from..to` of a part.
pub fn crop_columns(part: &Part, from: u32, to: u32) -> Part {
    let to = to.min(part.width) as usize;
    let from = (from as usize).min(to);
    Part {
        x: 0,
        y: 0,
        width: (to - from) as u32,
        height: part.height,
        rgba: part
            .rgba
            .chunks_exact((part.width as usize * 4).max(1))
            .flat_map(|row| &row[from * 4..to * 4])
            .copied()
            .collect(),
        blend: part.blend,
        opacity: part.opacity,
    }
}

/// Scales a canvas to `w` x `h` by averaging the source pixels that fall
/// into each target pixel (premultiplied by alpha).
pub fn scale_box(src: &Canvas, w: u32, h: u32) -> Part {
    let mut rgba = vec![0u8; w as usize * h as usize * 4];
    for ty in 0..h as usize {
        let y0 = ty * src.height as usize / h.max(1) as usize;
        let y1 = ((ty + 1) * src.height as usize / h.max(1) as usize).max(y0 + 1);
        for tx in 0..w as usize {
            let x0 = tx * src.width as usize / w.max(1) as usize;
            let x1 = ((tx + 1) * src.width as usize / w.max(1) as usize).max(x0 + 1);
            let mut acc = [0u64; 4];
            let mut n = 0u64;
            for sy in y0..y1.min(src.height as usize) {
                for sx in x0..x1.min(src.width as usize) {
                    let o = (sy * src.width as usize + sx) * 4;
                    let a = src.rgba[o + 3] as u64;
                    for (c, v) in acc.iter_mut().take(3).enumerate() {
                        *v += src.rgba[o + c] as u64 * a;
                    }
                    acc[3] += a;
                    n += 1;
                }
            }
            let o = (ty * w as usize + tx) * 4;
            if n > 0 && acc[3] > 0 {
                for c in 0..3 {
                    rgba[o + c] = (acc[c] / acc[3]) as u8;
                }
                rgba[o + 3] = (acc[3] / n) as u8;
            }
        }
    }
    Part {
        x: 0,
        y: 0,
        width: w,
        height: h,
        rgba,
        blend: BLEND_ALPHA,
        opacity: 255,
    }
}

/// Draws a number with a strip of digit frames (frames 0 to 9). The last
/// digit is drawn at `x`, the others follow to the left, `step` pixels apart
/// (`step` is negative in the game's settings). `min_digits` pads with
/// zeros.
pub fn draw_number(
    canvas: &mut Canvas,
    digits: &Strip,
    value: u32,
    min_digits: usize,
    x: i32,
    y: i32,
    step: i32,
) {
    let text = format!("{:0width$}", value, width = min_digits.max(1));
    for (i, ch) in text.chars().rev().enumerate() {
        let d = ch.to_digit(10).unwrap_or(0) as usize;
        digits.draw(canvas, x + step * i as i32, y, d, 255);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_rows_cuts_and_clamps() {
        let part = Part {
            x: 0,
            y: 0,
            width: 1,
            height: 4,
            rgba: (0..16).collect(),
            blend: BLEND_ALPHA,
            opacity: 255,
        };
        let c = crop_rows(&part, 1, 3);
        assert_eq!(
            (c.height, c.rgba.clone()),
            (2, (4..12).collect::<Vec<u8>>())
        );
        assert_eq!(crop_rows(&part, 3, 99).height, 1);
        assert_eq!(crop_rows(&part, 9, 99).height, 0);
        let wide = Part {
            width: 2,
            height: 2,
            ..part
        };
        let c = crop_columns(&wide, 1, 2);
        assert_eq!((c.width, c.height), (1, 2));
        assert_eq!(c.rgba, [4, 5, 6, 7, 12, 13, 14, 15]);
        assert_eq!(crop_columns(&wide, 5, 9).width, 0);
    }

    #[test]
    fn scale_box_averages() {
        let mut c = Canvas::new(2, 2);
        for (i, v) in [0u8, 100, 200, 100].into_iter().enumerate() {
            c.rgba[i * 4..i * 4 + 4].copy_from_slice(&[v, v, v, 255]);
        }
        let p = scale_box(&c, 1, 1);
        assert_eq!(&p.rgba[..4], &[100, 100, 100, 255]);
    }
}
