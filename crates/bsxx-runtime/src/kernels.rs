//! Transition kernels 5 to 0x1A. They work on buffers in the original's
//! memory order: the first row is the bottom row of the screen, so the
//! callers flip the canvases. A pixel is four bytes; bytes 0 to 2 are
//! colour and byte 3 is alpha. Everything is integer maths unless said, and
//! the shifts are arithmetic.

pub type Px = [u8; 4];

/// All the buffers one kernel works on.
pub struct Frame<'a> {
    pub dest: &'a mut [Px],
    pub old: &'a [Px],
    pub new: &'a [Px],
    /// The rule picture (only id 0x19 reads it).
    pub aux: &'a [Px],
    pub w: usize,
    pub h: usize,
    /// Progress, 0 to 255.
    pub p: i32,
}

/// Sine table of 320 entries scaled to plus or minus 255. The angle step
/// is a float pi over 128, so 64 and 192 give 254 and -254 (Read). The
/// cosine of index i is entry i + 64.
pub fn sin_table() -> [i32; 320] {
    let pi = std::f32::consts::PI as f64;
    let mut t = [0i32; 320];
    for (i, v) in t.iter_mut().enumerate() {
        let angle = (i as f64 * pi * 0.0078125) as f32;
        *v = ((angle as f64).sin() * 255.0) as i32;
    }
    t
}

struct Trig([i32; 320]);

impl Trig {
    fn new() -> Trig {
        Trig(sin_table())
    }
    fn sin(&self, i: i32) -> i32 {
        self.0[(i & 255) as usize]
    }
    fn cos(&self, i: i32) -> i32 {
        self.0[(i & 255) as usize + 64]
    }
}

/// Runs kernel `id` (5 to 0x1A). Returns false for another id.
pub fn run(id: i32, f: &mut Frame) -> bool {
    match id {
        5..=7 => shake(id, f),
        8 | 9 => {
            let q = if id == 8 { f.p } else { 255 - f.p };
            mosaic(f, q)
        }
        0xA..=0xC => comb(id, f),
        0xF => spin(f),
        0x10 | 0x11 => star(id, f),
        0x12 | 0x13 => {
            let q = if id == 0x12 { f.p } else { 255 - f.p };
            zoom(f, 64.0 / (q + 64) as f64)
        }
        0x14 | 0x15 => {
            let q = if id == 0x14 { 255 - f.p } else { f.p };
            zoom(f, 1.0 / ((q + 1) as f64 / 256.0))
        }
        0x16 => box_blur(f),
        0x17 => dot_grid(f),
        0x18 => {
            for (d, n) in f.dest.iter_mut().zip(f.new) {
                for c in 0..4 {
                    d[c] = ((n[c] as i32 * f.p) >> 8) as u8;
                }
            }
        }
        0x19 => zoom_white(f),
        0x1A => flip_tiles(f),
        _ => return false,
    }
    true
}

/// Ids 5, 6, 7: the new picture shaken. Each source pixel is written at a
/// linear index moved by the shake; the index is not clipped per row, so a
/// horizontal overflow lands on the next row. Pixels that no source pixel
/// reaches keep what the buffer held.
fn shake(id: i32, f: &mut Frame) {
    let t = Trig::new();
    let (w, h) = (f.w as i64, f.h as i64);
    let p = f.p;
    let (dx, dy) = match id {
        5 => {
            let u = 1024 - 4 * p;
            let (s, c) = (t.sin(u), t.cos(u));
            ((((256 - u) * s) >> 12) as i64, (c >> 5) as i64)
        }
        6 => {
            let u = 1024 - 4 * p;
            ((((256 - u) * t.sin(u)) >> 12) as i64, 0)
        }
        _ => (0, (t.cos(-4 * p) >> 4) as i64),
    };
    for y in 0..h {
        for x in 0..w {
            let l = (y - dy) * w + x - dx;
            if (0..w * h).contains(&l) {
                f.dest[l as usize] = f.new[(y * w + x) as usize];
            }
        }
    }
}

/// Ids 8, 9: square patches of the new picture. Each block of `2r` pixels
/// takes the colour of its corner pixel and is painted over a 3r by 3r
/// square (so later blocks cover the edge of earlier ones). With `r` of 1
/// or less the picture is copied.
fn mosaic(f: &mut Frame, p: i32) {
    let r = (p >> 3) as i64;
    if 2 * r <= 2 {
        f.dest.copy_from_slice(f.new);
        return;
    }
    let (w, h) = (f.w as i64, f.h as i64);
    let step = (2 * r) as usize;
    for by in (0..h).step_by(step) {
        for bx in (0..w).step_by(step) {
            let c = f.new[(by * w + bx) as usize];
            for y in (by - r).max(0)..(by + 2 * r).min(h) {
                for x in (bx - r).max(0)..(bx + 2 * r).min(w) {
                    f.dest[(y * w + x) as usize][..3].copy_from_slice(&c[..3]);
                }
            }
        }
    }
}

/// Ids 0xA, 0xB, 0xC: soft comb wipes. The weight of a pixel falls by 8
/// for each pixel and each 16-pixel group away from the front.
fn comb(id: i32, f: &mut Frame) {
    let (w, h, p) = (f.w, f.h, f.p);
    if p == 0 {
        f.dest.copy_from_slice(f.old);
        return;
    }
    if p >= 255 {
        f.dest.copy_from_slice(f.new);
        return;
    }
    for y in 0..h {
        // Id 0xB counts rows from the last memory row (the top of the
        // screen); id 0xC from the first (the bottom).
        let line = if id == 0xB { h - 1 - y } else { y } as i32;
        for x in 0..w {
            let v = match id {
                0xA => 3 * p - 8 * (((x >> 4) + (x & 15)) as i32),
                _ => ((p * 0x268) >> 8) - 8 * ((line >> 4) + (line & 15)),
            };
            let i = y * w + x;
            if v < 1 {
                f.dest[i] = f.old[i];
            } else if v >= 255 {
                f.dest[i] = f.new[i];
            } else {
                for c in 0..3 {
                    let (o, n) = (f.old[i][c] as i32, f.new[i][c] as i32);
                    f.dest[i][c] = (o + (((n - o) * v) >> 8)) as u8;
                }
            }
        }
    }
}

/// Id 0xF: the new picture turning once about the centre.
fn spin(f: &mut Frame) {
    let t = Trig::new();
    let (s, c) = (t.sin(f.p), t.cos(f.p));
    let (w, h) = (f.w as i32, f.h as i32);
    let (hx, hy) = (w / 2, h / 2);
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (x - hx, y - hy);
            let sx = ((cx * c) >> 8) - ((cy * s) >> 8) + hx;
            let sy = ((cx * s) >> 8) + ((cy * c) >> 8) + hy;
            f.dest[(y * w + x) as usize] = if (0..w).contains(&sx) && (0..h).contains(&sy) {
                f.new[(sy * w + sx) as usize]
            } else {
                [0; 4]
            };
        }
    }
}

/// Ids 0x10, 0x11: the old picture with a six-pointed star (two triangles)
/// of the new one on it.
fn star(id: i32, f: &mut Frame) {
    let t = Trig::new();
    let (w, h, p) = (f.w as i32, f.h as i32, f.p);
    f.dest.copy_from_slice(f.old);
    let (hx, hy) = (w / 2, h / 2);
    let vertex = |a: i32| -> (i32, i32) {
        if id == 0x10 {
            let r = 3 * p;
            (hx - ((t.sin(a) * r) >> 8), hy + ((t.cos(a) * r) >> 8))
        } else {
            let r = 4 * p;
            let ox = (t.sin(4 * p) * r) >> 10;
            let oy = (t.cos(4 * p) * r) >> 10;
            (
                hx + ox + ((t.sin(a) * r) >> 8),
                hy + oy + ((t.cos(a) * r) >> 8),
            )
        }
    };
    let base = if id == 0x10 { -(p >> 1) } else { p };
    for offs in [[0, 0x55, -0x56], [0x2A, -0x80, -0x2B]] {
        let v: Vec<(i32, i32)> = offs.iter().map(|o| vertex((base + o) & 255)).collect();
        fill_triangle(f, &v);
    }
}

/// Copies the new picture into the triangle, row by row between the
/// leftmost and rightmost edge points of the row (edges walked with a
/// line stepper; x clamped to the screen, rows outside it skipped).
fn fill_triangle(f: &mut Frame, v: &[(i32, i32)]) {
    let (w, h) = (f.w as i32, f.h as i32);
    let mut lo = vec![i32::MAX; h as usize];
    let mut hi = vec![i32::MIN; h as usize];
    for k in 0..3 {
        let (mut x, mut y) = v[k];
        let (x1, y1) = v[(k + 1) % 3];
        let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
        let (sx, sy) = (if x < x1 { 1 } else { -1 }, if y < y1 { 1 } else { -1 });
        let mut err = dx + dy;
        loop {
            if (0..h).contains(&y) {
                let c = x.clamp(0, w - 1);
                lo[y as usize] = lo[y as usize].min(c);
                hi[y as usize] = hi[y as usize].max(c);
            }
            if (x, y) == (x1, y1) {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    for y in 0..h as usize {
        if lo[y] <= hi[y] {
            let a = y * w as usize + lo[y] as usize;
            let b = y * w as usize + hi[y] as usize;
            f.dest[a..=b].copy_from_slice(&f.new[a..=b]);
        }
    }
}

/// Ids 0x12 to 0x15: the new picture scaled about the centre by `1/s`
/// steps (source = centre + (dest - centre) * s, truncated toward zero).
/// Outside the picture the result is zero.
fn zoom(f: &mut Frame, s: f64) {
    let (w, h) = (f.w as i32, f.h as i32);
    let (hx, hy) = (w >> 1, h >> 1);
    for y in 0..h {
        let sy = (((y - hy) as f64) * s + hy as f64) as i32;
        for x in 0..w {
            let sx = (((x - hx) as f64) * s + hx as f64) as i32;
            f.dest[(y * w + x) as usize] = if (0..w).contains(&sx) && (0..h).contains(&sy) {
                f.new[(sy * w + sx) as usize]
            } else {
                [0; 4]
            };
        }
    }
}

/// Id 0x16: box blur of the new picture, window 2r by 2r (rows y-r to y+r-1,
/// columns the same way), clipped; the output alpha is 0.
fn box_blur(f: &mut Frame) {
    let r = (f.p >> 5) as i64;
    if r <= 1 {
        f.dest.copy_from_slice(f.new);
        return;
    }
    let (w, h) = (f.w as i64, f.h as i64);
    // Summed-area table per channel, (w+1) x (h+1).
    let sw = (w + 1) as usize;
    let mut sum = vec![[0u32; 3]; sw * (h + 1) as usize];
    for y in 0..h as usize {
        let mut row = [0u32; 3];
        for x in 0..w as usize {
            for c in 0..3 {
                row[c] += f.new[y * w as usize + x][c] as u32;
                sum[(y + 1) * sw + x + 1][c] = sum[y * sw + x + 1][c] + row[c];
            }
        }
    }
    for y in 0..h {
        let (y0, y1) = ((y - r).max(0) as usize, (y + r).min(h) as usize);
        for x in 0..w {
            let (x0, x1) = ((x - r).max(0) as usize, (x + r).min(w) as usize);
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let mut px = [0u8; 4];
            for c in 0..3 {
                let t = sum[y1 * sw + x1][c] + sum[y0 * sw + x0][c]
                    - sum[y0 * sw + x1][c]
                    - sum[y1 * sw + x0][c];
                px[c] = (t / n) as u8;
            }
            f.dest[(y * w + x) as usize] = px;
        }
    }
}

/// Id 0x17: dots of one picture on the other. For the first part of the
/// transition the old picture carries a grid of new dots, closer and closer;
/// from the middle the new picture carries a sparse grid of old dots that
/// thins out. The grids start at the first memory row and column.
fn dot_grid(f: &mut Frame) {
    let r = f.p >> 4;
    let b = 8 - r;
    let (w, h) = (f.w, f.h);
    if b < -5 {
        f.dest.copy_from_slice(f.new);
        return;
    }
    let (base, dots, step) = if b < 2 {
        (f.new, f.old, (4 - b) as usize)
    } else {
        (f.old, f.new, b as usize)
    };
    f.dest.copy_from_slice(base);
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let i = y * w + x;
            f.dest[i][..3].copy_from_slice(&dots[i][..3]);
        }
    }
}

/// Id 0x19: the new picture zoomed down towards 1 and whitened, laid over
/// what the buffer holds through the rule picture, a weaker overlay as the
/// progress grows. The buffer is not cleared, so the overlay builds up
/// over the frames.
fn zoom_white(f: &mut Frame) {
    let p = f.p;
    let s = 1.0 / (p as f64 / 255.0 + 1.05);
    let level = if p < 51 {
        255
    } else {
        ((1.0 - (p - 51) as f64 / 204.0) * 255.0).floor() as i32
    };
    if level == 0 {
        f.dest.copy_from_slice(f.new);
        return;
    }
    let (w, h) = (f.w as i32, f.h as i32);
    let (hx, hy) = (w / 2, h / 2);
    let rows: Vec<i32> = (0..h)
        .map(|y| (((y - hy) as f64) * s + hy as f64).floor() as i32)
        .collect();
    let cols: Vec<i32> = (0..w)
        .map(|x| (((x - hx) as f64) * s + hx as f64).floor() as i32)
        .collect();
    for y in 0..h {
        let sy = rows[y as usize];
        if !(0..h).contains(&sy) {
            continue;
        }
        for x in 0..w {
            let sx = cols[x as usize];
            if !(0..w).contains(&sx) {
                continue;
            }
            let i = (y * w + x) as usize;
            let n = f.new[(sy * w + sx) as usize];
            for c in 0..3 {
                let n = n[c] as i32;
                let target = n + ((255 - n) * 0x66) / 255;
                let m = f.aux.get(i).map_or(0, |a| a[c] as i32) * level / 255;
                let d = f.dest[i][c] as i32;
                f.dest[i][c] = (d + (((target - d) * m) >> 8)) as u8;
            }
        }
    }
}

/// Id 0x1A: 64 by 64 tiles flipping about a diagonal, a wave running from
/// the first tile to the far corner.
fn flip_tiles(f: &mut Frame) {
    let (w, h, p) = (f.w, f.h, f.p);
    if p == 0 {
        f.dest.copy_from_slice(f.old);
        return;
    }
    if p >= 255 {
        f.dest.copy_from_slice(f.new);
        return;
    }
    f.dest.fill([0; 4]);
    let (tw, th) = (w.div_ceil(64), h.div_ceil(64));
    let n = (tw + th) as f32;
    let pi = std::f32::consts::PI;
    let (cq, sq) = {
        let q = (pi / 4.0) as f64;
        (q.cos(), q.sin())
    };
    for d in 0..tw + th - 1 {
        let angle = (((n + 35.0) * p as f32 * 5.0) / 255.0 - 5.0 * d as f32).clamp(0.0, 180.0);
        if angle <= 10.0 || angle > 170.0 {
            // Whole tiles are copied, no table needed.
            let src = if angle <= 90.0 { f.old } else { f.new };
            for ty in 0..th {
                if let Some(tx) = d.checked_sub(ty).filter(|&tx| tx < tw) {
                    copy_tile(f.dest, src, w, h, tx, ty);
                }
            }
            continue;
        }
        let cphi = ((angle * pi / 180.0) as f64).cos();
        // Where each tile pixel goes (x, y as signed bytes; may leave 0..63).
        let mut table = vec![(0i8, 0i8); 64 * 64];
        for v in -32i32..32 {
            for u in -32i32..32 {
                let (uf, vf) = (u as f64, v as f64);
                let b = cq * vf - sq * uf;
                let a = (cq * uf + sq * vf) * cphi;
                let x = (cq * a - sq * b).floor() as i32 + 32;
                let y = (sq * a + cq * b).floor() as i32 + 32;
                table[((v + 32) * 64 + u + 32) as usize] = (x as i8, y as i8);
            }
        }
        let first_half = angle <= 90.0;
        let src = if first_half { f.old } else { f.new };
        for ty in 0..th {
            let Some(tx) = d.checked_sub(ty).filter(|&tx| tx < tw) else {
                continue;
            };
            let (cw, ch) = ((w - tx * 64).min(64), (h - ty * 64).min(64));
            for r in 0..ch {
                for c in 0..cw {
                    let (x, y) = table[r * 64 + c];
                    let (x, y) = (x as i32, y as i32);
                    let (px, py) = if first_half { (x, y) } else { (63 - y, 63 - x) };
                    if (0..cw as i32).contains(&px) && (0..ch as i32).contains(&py) {
                        let from = (ty * 64 + r) * w + tx * 64 + c;
                        let to = (ty * 64 + py as usize) * w + tx * 64 + px as usize;
                        f.dest[to] = src[from];
                    }
                }
            }
        }
    }
}

/// Copies one tile (clipped at the picture edge).
fn copy_tile(dest: &mut [Px], src: &[Px], w: usize, h: usize, tx: usize, ty: usize) {
    let cw = (w - tx * 64).min(64);
    for r in 0..(h - ty * 64).min(64) {
        let i = (ty * 64 + r) * w + tx * 64;
        dest[i..i + cw].copy_from_slice(&src[i..i + cw]);
    }
}
