//! Transition kernels: the picture shown while a commit changes from the old
//! screen to the new one. Every kernel works per byte over the four channels,
//! so the byte order of the canvases does not matter.

use crate::compose::Canvas;

const DITHER: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// Whether a transition number has its own kernel. The others fall back to
/// a cross-fade.
pub fn is_supported(id: i32) -> bool {
    matches!(id, 0..=4 | 0xD | 0xE)
}

/// Whether the transition reads a rule picture.
pub fn needs_rule(id: i32) -> bool {
    matches!(id, 3 | 4)
}

/// The cross-fade step as the original computes it: an unsigned byte
/// difference times the weight, shifted down and added to the old byte, all
/// wrapping, then cut to a byte.
fn fade(a: u8, b: u8, w: i32) -> u8 {
    let diff = (b as u32).wrapping_sub(a as u32);
    let step = diff.wrapping_mul(w as u32) >> 8;
    (a as u32).wrapping_add(step) as u8
}

fn cross_fade(old: &Canvas, new: &Canvas, p: i32, out: &mut Canvas) {
    if p <= 0 {
        out.rgba.copy_from_slice(&old.rgba);
    } else if p >= 255 {
        out.rgba.copy_from_slice(&new.rgba);
    } else {
        for ((d, &a), &b) in out.rgba.iter_mut().zip(&old.rgba).zip(&new.rgba) {
            *d = fade(a, b, p);
        }
    }
}

/// Renders transition `id` at progress `p` (0 to 255) into `out`. All
/// canvases have the same size. Returns false when the transition has no
/// kernel (or lacks its rule picture) and a cross-fade was drawn instead.
pub fn render(
    id: i32,
    p: i32,
    old: &Canvas,
    new: &Canvas,
    rule: Option<&Canvas>,
    out: &mut Canvas,
) -> bool {
    let p = p.clamp(0, 255);
    match id {
        0 => out.rgba.copy_from_slice(&new.rgba),
        1 => {
            let level = p >> 4;
            let w = out.width as usize;
            for (i, d) in out.rgba.chunks_exact_mut(4).enumerate() {
                let (x, y) = (i % w, i / w);
                // Guess: the matrix is indexed row (y) first. Level 0 shows
                // the old screen whole.
                let m = DITHER[(y % 4) * 4 + x % 4];
                let src = if level == 0 || (level < 16 && level < m) {
                    old
                } else {
                    new
                };
                d.copy_from_slice(&src.rgba[i * 4..i * 4 + 4]);
            }
        }
        2 => cross_fade(old, new, p, out),
        3 | 4 => {
            let Some(rule) = rule.filter(|r| r.rgba.len() == out.rgba.len()) else {
                cross_fade(old, new, p, out);
                return false;
            };
            for (i, d) in out.rgba.iter_mut().enumerate() {
                let (a, b, r) = (old.rgba[i], new.rgba[i], rule.rgba[i] as i32);
                *d = if id == 3 {
                    if p < r {
                        a
                    } else {
                        b
                    }
                } else {
                    let t = 2 * p;
                    if t < r {
                        a
                    } else {
                        fade(a, b, (t - r).min(256))
                    }
                };
            }
        }
        0xD | 0xE => {
            for ((d, &a), &b) in out.rgba.iter_mut().zip(&old.rgba).zip(&new.rgba) {
                let (a, b) = (a as i32, b as i32);
                let target = if id == 0xD {
                    (a + b).min(255)
                } else {
                    (a - b).max(0)
                };
                *d = (a + (((target - a) * p) >> 8)).clamp(0, 255) as u8;
            }
        }
        _ => {
            cross_fade(old, new, p, out);
            return false;
        }
    }
    true
}
