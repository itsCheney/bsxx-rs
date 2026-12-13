//! Screen effects (opcode 0x24). An effect acts in place on everything drawn
//! below it in the layer list, over the screen rectangle moved by the view
//! offset and cut to the canvas.

use crate::compose::Canvas;

/// Effect kinds.
pub const REVERSE: i32 = 0;
pub const GRAYSCALE: i32 = 1;
pub const BLUR: i32 = 2;
pub const BLACKOUT: i32 = 3;
pub const AFTERIMAGE: i32 = 4;

/// The rectangle an effect covers: x0, y0, x1, y1 (end exclusive).
fn region(canvas: &Canvas, offset: (i32, i32)) -> (usize, usize, usize, usize) {
    let (w, h) = (canvas.width as i64, canvas.height as i64);
    let (ox, oy) = (offset.0 as i64, offset.1 as i64);
    let x0 = ox.clamp(0, w);
    let x1 = (ox + w).clamp(0, w);
    let y0 = oy.clamp(0, h);
    let y1 = (oy + h).clamp(0, h);
    (x0 as usize, y0 as usize, x1 as usize, y1 as usize)
}

/// Applies effect `kind` with its two arguments. `shown` is the picture on
/// screen now (for the afterimage). An unknown kind does nothing.
pub fn apply(
    canvas: &mut Canvas,
    kind: i32,
    a: i32,
    b: i32,
    offset: (i32, i32),
    shown: Option<&Canvas>,
) {
    let (x0, y0, x1, y1) = region(canvas, offset);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let w = canvas.width as usize;
    let rows = y0..y1;
    match kind {
        REVERSE => {
            for y in rows {
                for px in canvas.rgba[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact_mut(4) {
                    for v in &mut px[..3] {
                        *v ^= 0xFF;
                    }
                }
            }
        }
        GRAYSCALE => {
            for y in rows {
                for px in canvas.rgba[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact_mut(4) {
                    // Weights 1/7 blue, 2/7 red, 4/7 green (RGBA bytes).
                    let g = (px[2] as u32 + 2 * (px[0] as u32 + 2 * px[1] as u32)) / 7;
                    px[..3].fill(g as u8);
                }
            }
        }
        BLUR => blur(canvas, (x0, y0, x1, y1), a, b),
        BLACKOUT => {
            for y in rows {
                for px in canvas.rgba[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact_mut(4) {
                    if a <= 0 {
                        px[..3].fill(0);
                    } else if a < 255 {
                        for v in &mut px[..3] {
                            *v = (*v as i32 * a / 255) as u8;
                        }
                    }
                }
            }
        }
        AFTERIMAGE => {
            let Some(old) = shown.filter(|o| o.width == canvas.width && o.height == canvas.height)
            else {
                return;
            };
            for y in rows {
                let r = (y * w + x0) * 4..(y * w + x1) * 4;
                for (px, o) in canvas.rgba[r.clone()]
                    .chunks_exact_mut(4)
                    .zip(old.rgba[r].chunks_exact(4))
                {
                    for c in 0..3 {
                        let (n, o) = (px[c] as i32, o[c] as i32);
                        // A weight above 255 overshoots and wraps.
                        px[c] = (o + (((n - o) * a) >> 8)) as u8;
                    }
                }
            }
        }
        _ => {}
    }
}

/// Box blur of all four bytes, horizontal then vertical. A radius under 1
/// skips its pass (and a horizontal radius under 1 skips both). A window
/// cut by the region edge is averaged over the taps inside.
fn blur(canvas: &mut Canvas, (x0, y0, x1, y1): (usize, usize, usize, usize), rh: i32, rv: i32) {
    if rh < 1 {
        return;
    }
    let w = canvas.width as usize;
    let (rw, rows) = (x1 - x0, y1 - y0);
    // The region as its own buffer, 4 bytes per pixel.
    let mut buf = Vec::with_capacity(rw * rows * 4);
    for y in y0..y1 {
        buf.extend_from_slice(&canvas.rgba[(y * w + x0) * 4..(y * w + x1) * 4]);
    }
    let rh = rh.min(127) as usize;
    let mut tmp = buf.clone();
    for y in 0..rows {
        box_line(&buf, &mut tmp, y * rw * 4, 4, rw, rh);
    }
    buf = tmp;
    if rv >= 1 {
        let rv = rv.min(127) as usize;
        let mut tmp = buf.clone();
        for x in 0..rw {
            box_line(&buf, &mut tmp, x * 4, rw * 4, rows, rv);
        }
        buf = tmp;
    }
    for y in 0..rows {
        canvas.rgba[((y0 + y) * w + x0) * 4..((y0 + y) * w + x1) * 4]
            .copy_from_slice(&buf[y * rw * 4..(y + 1) * rw * 4]);
    }
}

/// Averages along one line of `n` pixels starting at byte `start`, `step`
/// bytes apart, with a window of 2r+1 taps.
fn box_line(src: &[u8], dst: &mut [u8], start: usize, step: usize, n: usize, r: usize) {
    for c in 0..4 {
        let at = |i: usize| src[start + i * step + c] as u32;
        let mut sum = 0u32;
        // Window of the first pixel: taps 0..=r.
        for i in 0..=r.min(n - 1) {
            sum += at(i);
        }
        for i in 0..n {
            let lo = i.saturating_sub(r);
            let hi = (i + r).min(n - 1);
            dst[start + i * step + c] = (sum / (hi - lo + 1) as u32) as u8;
            // Slide: add tap i+r+1, drop tap i-r.
            if i + r + 1 < n {
                sum += at(i + r + 1);
            }
            if i >= r {
                sum -= at(i - r);
            }
        }
    }
}
