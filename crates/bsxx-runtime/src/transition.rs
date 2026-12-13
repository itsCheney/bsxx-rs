//! Transition kernels: the picture shown while a commit changes from the old
//! screen to the new one. Every kernel works per byte over the four channels,
//! so the byte order of the canvases does not matter.

use crate::compose::Canvas;
use crate::kernels::{self, Frame, Px};

const DITHER: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// Whether a transition number has its own kernel. The engine ends any
/// other number at once.
pub fn is_supported(id: i32) -> bool {
    (0..=0x1A).contains(&id)
}

/// Whether the transition reads a rule picture.
pub fn needs_rule(id: i32) -> bool {
    matches!(id, 3 | 4 | 0x19)
}

/// The canvas as the original keeps it: rows from the bottom of the screen.
fn to_memory(c: &Canvas) -> Vec<Px> {
    let w = c.width as usize;
    let mut out = Vec::with_capacity(c.rgba.len() / 4);
    for row in c.rgba.chunks_exact(w.max(1) * 4).rev() {
        out.extend(row.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]));
    }
    out
}

/// Writes memory-order pixels back into a top-down canvas.
fn from_memory(px: &[Px], c: &mut Canvas) {
    let w = c.width as usize;
    for (dst, src) in c
        .rgba
        .chunks_exact_mut(w.max(1) * 4)
        .zip(px.chunks_exact(w.max(1)).rev())
    {
        for (d, s) in dst.chunks_exact_mut(4).zip(src) {
            d.copy_from_slice(s);
        }
    }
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
/// canvases have the same size. `out` is updated in place: it holds the
/// previous step (the old picture at the start), and the kernels that do not
/// write every pixel build on it. Returns false when the transition has no
/// kernel (the new picture is drawn) or lacks its rule picture (a
/// cross-fade is drawn).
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
            let h = out.height as usize;
            for (i, d) in out.rgba.chunks_exact_mut(4).enumerate() {
                let (x, y) = (i % w, i / w);
                // The row index counts memory rows, which run from the
                // bottom of the screen (Read for the index, Guess for the
                // bottom-up rows). Level 0 shows the old screen whole.
                let m = DITHER[((h - 1 - y) % 4) * 4 + x % 4];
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
        5..=0xC | 0xF..=0x1A => {
            let size = out.rgba.len() / 4;
            let mut dest = to_memory(out);
            let (old, new) = (to_memory(old), to_memory(new));
            // The rule picture is optional; a missing or odd-sized one
            // reads as zero.
            let aux = rule
                .filter(|r| r.rgba.len() == out.rgba.len())
                .map_or_else(|| vec![[0; 4]; size], to_memory);
            let mut f = Frame {
                dest: &mut dest,
                old: &old,
                new: &new,
                aux: &aux,
                w: out.width as usize,
                h: out.height as usize,
                p,
            };
            kernels::run(id, &mut f);
            from_memory(&dest, out);
        }
        _ => {
            // The original treats an unknown number as unsupported and
            // ends the transition.
            out.rgba.copy_from_slice(&new.rgba);
            return false;
        }
    }
    true
}
