//! Drawing the layer list onto a canvas.

use crate::layers::Layers;
use crate::picture::{Part, Picture, BLEND_ALPHA, BLEND_COPY, BLEND_KEY};

/// An RGBA canvas, rows top-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Canvas {
    /// Transparent black.
    pub fn new(width: u32, height: u32) -> Canvas {
        Canvas {
            width,
            height,
            rgba: vec![0; width as usize * height as usize * 4],
        }
    }

    /// PNG of the canvas as RGB: alpha is dropped, the picture is opaque.
    pub fn to_png(&self) -> Vec<u8> {
        let rgb: Vec<u8> = self
            .rgba
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.width.max(1), self.height.max(1));
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().expect("png header");
            let data = if rgb.is_empty() { vec![0; 3] } else { rgb };
            w.write_image_data(&data).expect("png data");
        }
        out
    }

    /// The canvas moved by (dx, dy); the area it no longer covers is opaque
    /// black.
    pub fn shifted(&self, dx: i32, dy: i32) -> Canvas {
        let mut out = Canvas::new(self.width, self.height);
        for px in out.rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        let (w, h) = (self.width as i64, self.height as i64);
        for y in 0..h {
            let sy = y - dy as i64;
            if !(0..h).contains(&sy) {
                continue;
            }
            for x in 0..w {
                let sx = x - dx as i64;
                if !(0..w).contains(&sx) {
                    continue;
                }
                let d = ((y * w + x) * 4) as usize;
                let s = ((sy * w + sx) * 4) as usize;
                out.rgba[d..d + 4].copy_from_slice(&self.rgba[s..s + 4]);
            }
        }
        out
    }
}

/// Draws every part of a picture, in order, with the picture's canvas
/// origin at (x, y).
pub fn blit(canvas: &mut Canvas, pic: &Picture, x: i32, y: i32, alpha: u8) {
    for part in &pic.parts {
        blit_part(
            canvas,
            part,
            x.wrapping_add(part.x),
            y.wrapping_add(part.y),
            alpha,
        );
    }
}

/// Draws one part at (x, y) with the layer alpha.
pub fn blit_part(canvas: &mut Canvas, pic: &Part, x: i32, y: i32, alpha: u8) {
    // Mode 0 only copies at full alpha; below that it blends.
    let mode = match pic.blend {
        BLEND_COPY if alpha == 255 => BLEND_COPY,
        BLEND_KEY => BLEND_KEY,
        // Other modes are not known; they blend like mode 2.
        _ => BLEND_ALPHA,
    };
    let (cw, ch) = (canvas.width as i64, canvas.height as i64);
    for py in 0..pic.height as i64 {
        let cy = y as i64 + py;
        if !(0..ch).contains(&cy) {
            continue;
        }
        for px in 0..pic.width as i64 {
            let cx = x as i64 + px;
            if !(0..cw).contains(&cx) {
                continue;
            }
            let s = ((py * pic.width as i64 + px) * 4) as usize;
            let d = ((cy * cw + cx) * 4) as usize;
            let src = &pic.rgba[s..s + 4];
            let dst = &mut canvas.rgba[d..d + 4];
            match mode {
                BLEND_COPY => dst.copy_from_slice(src),
                BLEND_KEY => {
                    if src[3] != 0 {
                        dst[..3].copy_from_slice(&src[..3]);
                    }
                }
                _ => {
                    let a = ((src[3] as u32 * alpha as u32) >> 8) as u8;
                    if a == 0 {
                        continue;
                    }
                    if a == 255 {
                        dst[..3].copy_from_slice(&src[..3]);
                    } else {
                        for c in 0..3 {
                            dst[c] = ((src[c] as u32 * a as u32 + dst[c] as u32 * (255 - a as u32))
                                >> 8) as u8;
                        }
                    }
                    dst[3] = dst[3].saturating_add(a);
                }
            }
        }
    }
}

/// Draws the visible slots from the head to the tail onto a transparent
/// canvas.
pub fn compose(layers: &Layers, width: u32, height: u32) -> Canvas {
    let mut canvas = Canvas::new(width, height);
    for s in layers.slots.iter().filter(|s| s.is_drawn()) {
        if let Some(p) = &s.picture {
            blit(&mut canvas, p, s.x, s.y, s.alpha);
        }
    }
    canvas
}
