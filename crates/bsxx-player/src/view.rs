//! Where the game picture sits in the window: aspect-preserving scaling
//! with bars, the window-to-game coordinate map, and the blit.

/// The picture's rectangle in the window, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letterbox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Letterbox {
    /// The largest rectangle of the game's aspect that fits the window,
    /// centred. An empty window gives an empty rectangle.
    pub fn fit(win: (u32, u32), game: (u32, u32)) -> Letterbox {
        let (ww, wh) = (f64::from(win.0), f64::from(win.1));
        let (gw, gh) = (f64::from(game.0.max(1)), f64::from(game.1.max(1)));
        let scale = (ww / gw).min(wh / gh);
        let (w, h) = (gw * scale, gh * scale);
        Letterbox {
            x: (ww - w) / 2.0,
            y: (wh - h) / 2.0,
            w,
            h,
        }
    }

    /// The rectangle as a GPU viewport (x, y, w, h) on whole pixels, kept
    /// inside a window of `win`. None when nothing is left to draw.
    pub fn viewport(self, win: (u32, u32)) -> Option<(f32, f32, f32, f32)> {
        let (ww, wh) = (f64::from(win.0), f64::from(win.1));
        let x0 = self.x.round().clamp(0.0, ww);
        let y0 = self.y.round().clamp(0.0, wh);
        let x1 = (self.x + self.w).round().clamp(0.0, ww);
        let y1 = (self.y + self.h).round().clamp(0.0, wh);
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
            return None;
        }
        Some((x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32))
    }

    /// A window point as a game pixel, clamped to the picture. None when the
    /// rectangle is empty.
    pub fn to_game(self, p: (f64, f64), game: (u32, u32)) -> Option<(i32, i32)> {
        if self.w <= 0.0 || self.h <= 0.0 {
            return None;
        }
        let gx = (p.0 - self.x) / self.w * f64::from(game.0);
        let gy = (p.1 - self.y) / self.h * f64::from(game.1);
        let cl = |v: f64, n: u32| (v.floor() as i64).clamp(0, i64::from(n) - 1) as i32;
        Some((cl(gx, game.0), cl(gy, game.1)))
    }
}

/// Source position of the centre of destination pixel `i` along one axis, as
/// the lower source index and the weight (0..=256) of the next one.
fn axis_tap(i: u32, origin: f64, len: f64, n: u32) -> (usize, u32) {
    let u = ((f64::from(i) + 0.5 - origin) / len * f64::from(n) - 0.5).clamp(0.0, f64::from(n - 1));
    let i0 = (u.floor() as usize).min(n as usize - 1);
    let w = ((u - i0 as f64) * 256.0).round() as u32;
    if w >= 256 {
        ((i0 + 1).min(n as usize - 1), 0)
    } else {
        (i0, w)
    }
}

/// Draws RGBA `src` (`sw` x `sh`) into `dst` (`dw` x `dh`, 0x00RRGGBB) with
/// bilinear filtering inside `lb`; the rest is black. At scale 1 the pixels
/// are copied as they are.
pub fn blit(dst: &mut [u32], dw: u32, dh: u32, src: &[u8], sw: u32, sh: u32, lb: Letterbox) {
    dst.fill(0);
    if sw == 0 || sh == 0 || lb.w < 1.0 || lb.h < 1.0 {
        return;
    }
    let x0 = lb.x.round().max(0.0) as u32;
    let y0 = lb.y.round().max(0.0) as u32;
    let x1 = ((lb.x + lb.w).round() as u32).min(dw);
    let y1 = ((lb.y + lb.h).round() as u32).min(dh);
    if x1 <= x0 {
        return;
    }
    // Per column: the two source columns and the weight of the second.
    let xs: Vec<(usize, usize, u32)> = (x0..x1)
        .map(|x| {
            let (i, w) = axis_tap(x, lb.x, lb.w, sw);
            (i * 4, ((i + 1).min(sw as usize - 1)) * 4, w)
        })
        .collect();
    let stride = sw as usize * 4;
    // A source row filtered along x: three values per output pixel, 8.8 fixed.
    let hrow = |y: usize, out: &mut Vec<u16>| {
        let row = &src[y * stride..(y + 1) * stride];
        out.clear();
        for &(a, b, w) in &xs {
            for c in 0..3 {
                let (p, q) = (u32::from(row[a + c]), u32::from(row[b + c]));
                out.push((p * (256 - w) + q * w) as u16);
            }
        }
    };
    let (mut ra, mut rb) = (Vec::new(), Vec::new());
    let (mut ya, mut yb) = (usize::MAX, usize::MAX);
    for y in y0..y1 {
        let (j0, wy) = axis_tap(y, lb.y, lb.h, sh);
        let j1 = (j0 + 1).min(sh as usize - 1);
        if ya != j0 {
            if yb == j0 {
                std::mem::swap(&mut ra, &mut rb);
                std::mem::swap(&mut ya, &mut yb);
            } else {
                hrow(j0, &mut ra);
                ya = j0;
            }
        }
        if wy != 0 && yb != j1 {
            hrow(j1, &mut rb);
            yb = j1;
        }
        let out = &mut dst[(y * dw + x0) as usize..(y * dw + x1) as usize];
        if wy == 0 {
            for (o, p) in out.iter_mut().zip(ra.chunks_exact(3)) {
                let c = |v: u16| (u32::from(v) + 128) >> 8;
                *o = c(p[0]) << 16 | c(p[1]) << 8 | c(p[2]);
            }
        } else {
            for ((o, p), q) in out
                .iter_mut()
                .zip(ra.chunks_exact(3))
                .zip(rb.chunks_exact(3))
            {
                let c =
                    |a: u16, b: u16| (u32::from(a) * (256 - wy) + u32::from(b) * wy + 32768) >> 16;
                *o = c(p[0], q[0]) << 16 | c(p[1], q[1]) << 8 | c(p[2], q[2]);
            }
        }
    }
}

/// The inner size to ask for so the window keeps the aspect of the game
/// (`game`), or none when `new` already fits within a pixel. The dimension
/// that changed more since `prev` (relatively) is kept; width when equal.
pub fn lock_aspect(new: (u32, u32), prev: (u32, u32), game: (u32, u32)) -> Option<(u32, u32)> {
    let (w, h, gw, gh) = (new.0 as u64, new.1 as u64, game.0 as u64, game.1 as u64);
    if w == 0 || h == 0 || gw == 0 || gh == 0 {
        return None;
    }
    let from_w = ((w * gh + gw / 2) / gw).max(1);
    let from_h = ((h * gw + gh / 2) / gh).max(1);
    if from_w.abs_diff(h) <= 1 || from_h.abs_diff(w) <= 1 {
        return None;
    }
    let rel = |a: u32, b: u32| (a as f64 - b as f64).abs() / b.max(1) as f64;
    let (dw, dh) = (rel(new.0, prev.0), rel(new.1, prev.1));
    Some(if dh > dw {
        (from_h as u32, new.1)
    } else {
        (new.0, from_w as u32)
    })
}

/// Lays a premultiplied RGBA picture of the same size over `dst`.
pub fn blend(dst: &mut [u32], over: &[u8]) {
    for (d, o) in dst.iter_mut().zip(over.chunks_exact(4)) {
        let keep = 255 - u32::from(o[3]);
        if keep == 255 {
            continue;
        }
        let f = |s: u32, c: u8| (((*d >> s & 255) * keep / 255 + u32::from(c)).min(255)) << s;
        *d = f(16, o[0]) | f(8, o[1]) | f(0, o[2]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_window_gets_side_bars() {
        let lb = Letterbox::fit((1600, 600), (800, 600));
        assert_eq!((lb.x, lb.y, lb.w, lb.h), (400.0, 0.0, 800.0, 600.0));
    }

    #[test]
    fn viewport_is_whole_pixels_inside_the_window() {
        let lb = Letterbox::fit((1600, 600), (800, 600));
        assert_eq!(lb.viewport((1600, 600)), Some((400.0, 0.0, 800.0, 600.0)));
        // Odd sizes round, and never leave the window.
        let lb = Letterbox::fit((1001, 751), (800, 600));
        let (x, y, w, h) = lb.viewport((1001, 751)).unwrap();
        assert!(x >= 0.0 && y >= 0.0 && x + w <= 1001.0 && y + h <= 751.0);
        assert_eq!(Letterbox::fit((0, 0), (800, 600)).viewport((0, 0)), None);
    }

    #[test]
    fn points_map_back_and_clamp() {
        let lb = Letterbox::fit((1600, 1200), (800, 600));
        assert_eq!(lb.to_game((800.0, 600.0), (800, 600)), Some((400, 300)));
        assert_eq!(lb.to_game((-5.0, 5000.0), (800, 600)), Some((0, 599)));
        let bars = Letterbox::fit((1600, 600), (800, 600));
        assert_eq!(bars.to_game((100.0, 10.0), (800, 600)), Some((0, 10)));
        assert_eq!(
            Letterbox::fit((0, 0), (800, 600)).to_game((1.0, 1.0), (800, 600)),
            None
        );
    }

    #[test]
    fn blit_scales_smoothly_and_leaves_bars_black() {
        // 2x1 picture: red, green; window 4x2: the outer pixels are the
        // source colours, the inner ones blend (3/4 and 1/4 of the way).
        let src = [255, 0, 0, 255, 0, 255, 0, 255];
        let mut dst = vec![1u32; 8];
        blit(&mut dst, 4, 2, &src, 2, 1, Letterbox::fit((4, 2), (2, 1)));
        assert_eq!(
            dst,
            [0xFF0000, 0xBF4000, 0x40BF00, 0x00FF00, 0xFF0000, 0xBF4000, 0x40BF00, 0x00FF00]
        );
        // Tall window: bars above and below.
        let mut dst = vec![1u32; 4 * 4];
        blit(&mut dst, 2, 8, &src, 2, 1, Letterbox::fit((2, 8), (2, 1)));
        assert_eq!(dst[0], 0);
        assert_eq!(dst[3 * 2], 0);
        assert_eq!(dst[4 * 2], 0xFF0000);
    }

    #[test]
    fn blit_at_scale_one_copies_exactly() {
        let src: Vec<u8> = (0..3 * 2 * 4).map(|i| (i * 11) as u8).collect();
        let mut dst = vec![0u32; 6];
        blit(&mut dst, 3, 2, &src, 3, 2, Letterbox::fit((3, 2), (3, 2)));
        let want: Vec<u32> = src
            .chunks(4)
            .map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
            .collect();
        assert_eq!(dst, want);
    }

    #[test]
    fn blit_blends_in_both_directions_and_stays_in_range() {
        // 2x2 black/white checker scaled by 1.5: nothing leaves 0..=255 and
        // the middle is grey, not one of the two source colours.
        let px = |v: u8| [v, v, v, 255];
        let src: Vec<u8> = [0, 255, 255, 0].iter().flat_map(|&v| px(v)).collect();
        let mut dst = vec![0u32; 9];
        blit(&mut dst, 3, 3, &src, 2, 2, Letterbox::fit((3, 3), (2, 2)));
        assert_eq!(dst[0], 0);
        let mid = dst[4] & 0xFF;
        assert!(mid > 40 && mid < 215, "{mid:#x}");
        assert!(dst.iter().all(|&p| p >> 24 == 0));
    }

    #[test]
    fn aspect_lock_keeps_the_dragged_side() {
        let game = (800, 600);
        // Already fitting, or within a pixel.
        assert_eq!(lock_aspect((1000, 750), (800, 600), game), None);
        assert_eq!(lock_aspect((1000, 751), (800, 600), game), None);
        // Width dragged: height follows.
        assert_eq!(
            lock_aspect((1000, 600), (800, 600), game),
            Some((1000, 750))
        );
        // Height dragged: width follows.
        assert_eq!(lock_aspect((800, 900), (800, 600), game), Some((1200, 900)));
        // The answer fits, so it does not ask again.
        assert_eq!(lock_aspect((1200, 900), (800, 900), game), None);
        assert_eq!(lock_aspect((0, 0), (800, 600), game), None);
    }
}
