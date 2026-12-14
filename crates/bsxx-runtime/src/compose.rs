//! Drawing the layer list onto a canvas.

use crate::effects;
use crate::layers::{is_effect_kind, Layers, Slot, State};
use crate::picture::{
    Part, Picture, BLEND_ADD, BLEND_ALPHA, BLEND_BURN, BLEND_COPY, BLEND_DARKEN, BLEND_GREY,
    BLEND_KEY, BLEND_LINEAR_LIGHT, BLEND_MAX, BLEND_MULTIPLY, BLEND_SCREEN, BLEND_SOFT,
};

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

/// The opacity a part is drawn with: its own opacity times the layer alpha.
/// Guess: the original keeps one opacity per picture and the layer's alpha
/// scales it; the product is rounded to nearest.
fn combined_opacity(alpha: u8, opacity: u8) -> u32 {
    match (alpha, opacity) {
        (255, o) => o as u32,
        (a, 255) => a as u32,
        (a, o) => (a as u32 * o as u32 + 127) / 255,
    }
}

/// Draws one part at (x, y) with the layer alpha.
pub fn blit_part(canvas: &mut Canvas, pic: &Part, x: i32, y: i32, alpha: u8) {
    let o = combined_opacity(alpha, pic.opacity);
    // Mode 0 only copies at full opacity; below that it blends like mode 2.
    let mode = match pic.blend {
        BLEND_COPY if o == 255 => BLEND_COPY,
        BLEND_KEY => BLEND_KEY,
        m @ BLEND_ADD..=BLEND_MAX => m,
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
                BLEND_ALPHA => {
                    let a = ((src[3] as u32 * o) >> 8) as u8;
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
                m => blend_pixel(m, src, dst, o),
            }
        }
    }
}

/// Colour burn of one channel.
fn burn(s: i32, d: i32) -> i32 {
    if s + d < 255 {
        0
    } else if s == 0 {
        255
    } else {
        255 + ((d - 255) * 255) / s
    }
}

/// Soft light of one channel: the destination raised to a power taken from
/// the source.
fn soft_light(s: i32, d: i32) -> i32 {
    let e = if s < 128 {
        (255 - s) as f64 / 128.0
    } else {
        128.0 / s as f64
    };
    (255.0 * (d as f64 / 255.0).powf(e)) as i32
}

/// One pixel in a mode from 3 to 11. `o` is the opacity (0 to 255). The
/// destination alpha is never changed.
fn blend_pixel(mode: u8, src: &[u8], dst: &mut [u8], o: u32) {
    let sa = src[3] as u32;
    // Additive mode lets a white pixel with alpha 0 through at full opacity.
    if mode == BLEND_ADD && o == 255 && src == [255, 255, 255, 0] {
        dst[..3].fill(255);
        return;
    }
    if sa == 0 {
        return;
    }
    // Screen and multiply use the SIMD form of the original (Read): the
    // weight is always scaled by the opacity.
    let simd = mode == BLEND_SCREEN || mode == BLEND_MULTIPLY;
    let a = if o == 255 && !simd { sa } else { (sa * o) >> 8 } as i32;
    if a == 0 {
        return;
    }
    let grey = {
        // Weights 1/7 blue, 4/7 green, 2/7 red (the canvas is RGBA).
        (dst[2] as i32 + 4 * dst[1] as i32 + 2 * dst[0] as i32) / 7
    };
    for c in 0..3 {
        let (s, d) = (src[c] as i32, dst[c] as i32);
        let out = match mode {
            BLEND_ADD => (d + ((s * a) >> 8)).min(255),
            BLEND_DARKEN => {
                if a == 255 {
                    0
                } else {
                    d + ((-(d * a)) >> 8)
                }
            }
            BLEND_BURN => {
                if a == 255 {
                    burn(s, d)
                } else {
                    let se = (s * a / 255 + (255 - a)) & 0xFF;
                    burn(se, d)
                }
            }
            _ => {
                let f = match mode {
                    BLEND_GREY => grey,
                    BLEND_SCREEN => 255 - (((255 - s) * (255 - d)) >> 8),
                    BLEND_SOFT => soft_light(s, d),
                    BLEND_LINEAR_LIGHT => (d + 2 * s - 255).clamp(0, 255),
                    BLEND_MULTIPLY => (s * d) >> 8,
                    _ => (d + s).min(255), // BLEND_DODGE
                };
                if a == 255 {
                    f
                } else if simd {
                    (f * a + d * (255 - a)) >> 8
                } else {
                    d + (((f - d) * a) >> 8)
                }
            }
        };
        dst[c] = out.clamp(0, 255) as u8;
    }
}

/// Draws a picture made `scale` times as large about the centre of its
/// canvas, with the canvas origin at (x, y). Every part is resampled on its
/// own and keeps its mode. Guess: nearest-neighbour sampling; the original's
/// filter was not read.
fn blit_scaled(canvas: &mut Canvas, pic: &Picture, x: i32, y: i32, alpha: u8, scale: f64) {
    if pic.width == 0 || scale.is_nan() || scale <= 0.0 || scale > 64.0 {
        return;
    }
    let (cx, cy) = (pic.width as f64 / 2.0, pic.height as f64 / 2.0);
    for part in &pic.parts {
        if part.width == 0 || part.height == 0 {
            continue;
        }
        let edge = |p: i32, c: f64| (c + (p as f64 - c) * scale).round() as i64;
        let (x0, y0) = (edge(part.x, cx), edge(part.y, cy));
        let x1 = edge(part.x.saturating_add(part.width as i32), cx);
        let y1 = edge(part.y.saturating_add(part.height as i32), cy);
        let (dw, dh) = ((x1 - x0).max(0), (y1 - y0).max(0));
        if dw == 0 || dh == 0 || dw * dh > 1 << 26 {
            continue;
        }
        let mut rgba = Vec::with_capacity(dw as usize * dh as usize * 4);
        for dy in 0..dh {
            let sy = ((dy as f64 + 0.5) * part.height as f64 / dh as f64) as usize;
            for dx in 0..dw {
                let sx = ((dx as f64 + 0.5) * part.width as f64 / dw as f64) as usize;
                let s = (sy.min(part.height as usize - 1) * part.width as usize
                    + sx.min(part.width as usize - 1))
                    * 4;
                rgba.extend_from_slice(&part.rgba[s..s + 4]);
            }
        }
        let scaled = Part {
            x: 0,
            y: 0,
            width: dw as u32,
            height: dh as u32,
            rgba,
            blend: part.blend,
            opacity: part.opacity,
        };
        blit_part(
            canvas,
            &scaled,
            x.wrapping_add(x0 as i32),
            y.wrapping_add(y0 as i32),
            alpha,
        );
    }
}

/// Draws one drawn slot: its picture moved by the slot position, the draw
/// offset of the slot and the view `offset`. A part picked by a keyframe
/// script shows that part only; a scale other than 1 resamples the parts.
fn draw_slot(canvas: &mut Canvas, s: &Slot, offset: (i32, i32)) {
    let Some(p) = &s.picture else { return };
    let x = s.x.wrapping_add(s.delta.0).wrapping_add(offset.0);
    let y =
        s.y.wrapping_add(s.delta.1)
            .wrapping_add(offset.1)
            .wrapping_add(s.view_y);
    let single;
    // A button object is a strip of frames: its frame picks the part.
    let part = s.part.or((s.kind == 0xA0).then_some(s.frame));
    let p = match part {
        Some(k) if p.parts.len() > 1 => {
            let k = k as usize % p.parts.len();
            single = Picture {
                width: p.width,
                height: p.height,
                parts: vec![p.parts[k].clone()],
            };
            &single
        }
        _ => &**p,
    };
    if (s.scale - 1.0).abs() < 1e-9 {
        blit(canvas, p, x, y, s.alpha);
    } else {
        blit_scaled(canvas, p, x, y, s.alpha, s.scale);
    }
}

/// Draws the visible slots from the head to the tail onto a transparent
/// canvas.
pub fn compose(layers: &Layers, width: u32, height: u32) -> Canvas {
    compose_slots(&layers.slots, width, height, (0, 0), None)
}

/// Like [`compose`], for the slots `keep` accepts.
pub fn compose_where(
    layers: &Layers,
    width: u32,
    height: u32,
    keep: impl Fn(&Slot) -> bool,
) -> Canvas {
    compose_slots_where(&layers.slots, width, height, (0, 0), None, keep)
}

/// Draws a slot list from the head to the tail onto a transparent canvas,
/// every layer moved by `offset` (the view). Screen-effect slots act on
/// what has been drawn below them, in list order. `shown` is the picture
/// on the screen now, which the afterimage effect blends with.
pub fn compose_slots(
    slots: &[Slot],
    width: u32,
    height: u32,
    offset: (i32, i32),
    shown: Option<&Canvas>,
) -> Canvas {
    compose_slots_where(slots, width, height, offset, shown, |_| true)
}

/// [`compose_slots`] for the slots `keep` accepts.
pub fn compose_slots_where(
    slots: &[Slot],
    width: u32,
    height: u32,
    offset: (i32, i32),
    shown: Option<&Canvas>,
    keep: impl Fn(&Slot) -> bool,
) -> Canvas {
    let mut canvas = Canvas::new(width, height);
    for s in slots.iter().filter(|s| keep(s)) {
        if s.is_drawn() {
            draw_slot(&mut canvas, s, offset);
        } else if s.state == State::Visible && is_effect_kind(s.kind) {
            if let Some((kind, a, b)) = s.effect {
                effects::apply(&mut canvas, kind, a, b, offset, shown);
            }
        }
    }
    canvas
}
