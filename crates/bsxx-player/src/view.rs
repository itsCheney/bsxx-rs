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

/// Draws RGBA `src` (`sw` x `sh`) into `dst` (`dw` x `dh`, 0x00RRGGBB) by
/// nearest neighbour inside `lb`; the rest is black.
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
    let xs: Vec<usize> = (x0..x1)
        .map(|x| {
            let u = (f64::from(x) + 0.5 - lb.x) / lb.w * f64::from(sw);
            (u as usize).min(sw as usize - 1) * 4
        })
        .collect();
    for y in y0..y1 {
        let v = (f64::from(y) + 0.5 - lb.y) / lb.h * f64::from(sh);
        let row = (v as usize).min(sh as usize - 1) * sw as usize * 4;
        let out = &mut dst[(y * dw + x0) as usize..(y * dw + x1) as usize];
        for (o, &sx) in out.iter_mut().zip(&xs) {
            let p = &src[row + sx..row + sx + 3];
            *o = u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]);
        }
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
    fn blit_scales_and_leaves_bars_black() {
        // 2x1 picture: red, green; window 4x2 -> each pixel 2 wide, 2 high.
        let src = [255, 0, 0, 255, 0, 255, 0, 255];
        let mut dst = vec![1u32; 8];
        blit(&mut dst, 4, 2, &src, 2, 1, Letterbox::fit((4, 2), (2, 1)));
        assert_eq!(
            dst,
            [0xFF0000, 0xFF0000, 0x00FF00, 0x00FF00, 0xFF0000, 0xFF0000, 0x00FF00, 0x00FF00]
        );
        // Tall window: bars above and below.
        let mut dst = vec![1u32; 4 * 4];
        blit(&mut dst, 2, 8, &src, 2, 1, Letterbox::fit((2, 8), (2, 1)));
        assert_eq!(dst[0], 0);
        assert_eq!(dst[3 * 2], 0);
        assert_eq!(dst[4 * 2], 0xFF0000);
    }
}
