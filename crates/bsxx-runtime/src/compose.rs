//! Drawing the layer list onto a canvas.

use crate::effects;
use crate::layers::{is_effect_kind, Layers, Slot, State};
use crate::picture::{
    Part, Picture, BLEND_ADD, BLEND_ALPHA, BLEND_BURN, BLEND_COPY, BLEND_DARKEN, BLEND_GREY,
    BLEND_KEY, BLEND_LINEAR_LIGHT, BLEND_MAX, BLEND_MULTIPLY, BLEND_SCREEN, BLEND_SOFT,
};
use crate::variants::FX_MASKS;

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

/// The opacity a part is drawn with: its own opacity, or the layer alpha
/// once that is set (Read). In the original a picture object has one opacity byte,
/// set from the file header at load and overwritten by an alpha action, so
/// an action alpha replaces the header opacity instead of multiplying with
/// it; the two agree while the header opacity is 255 (the runtime cannot
/// tell an action that set 255 from no action). A picture with parts never
/// gets the layer alpha (see `draw_slot`).
fn combined_opacity(alpha: u8, opacity: u8) -> u32 {
    match (alpha, opacity) {
        (255, o) => o as u32,
        (a, _) => a as u32,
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
/// own and keeps its mode. Nearest-neighbour sampling (Read: one source pixel
/// per output pixel, no filter).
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

/// Distance of the eye used for the projection of a turned picture.
const EYE_DISTANCE: f32 = 500.0;

/// A corner of a turned picture: screen x and y, depth, and the texture
/// coordinates it shows.
type Corner = [f32; 5];

/// The four corners (top left, top right, bottom right, bottom left) of the
/// rectangle `rect` = (x, y, w, h) of a picture of size `size`, scaled and
/// turned about the middle of the picture, then projected. The rectangle
/// is moved half a pixel up and left before the scale (Read).
fn quad(
    size: (u32, u32),
    rect: (i32, i32, u32, u32),
    scale: f32,
    rot: [f32; 3],
) -> Option<[Corner; 4]> {
    let (cx, cy) = ((size.0 / 2) as f32, (size.1 / 2) as f32);
    let (l, t) = (rect.0 as f32 - cx - 0.5, rect.1 as f32 - cy - 0.5);
    let (r, b) = (l + rect.2 as f32, t + rect.3 as f32);
    let mut q: [Corner; 4] = [
        [l * scale, t * scale, 0.0, 0.0, 0.0],
        [r * scale, t * scale, 0.0, 1.0, 0.0],
        [r * scale, b * scale, 0.0, 1.0, 1.0],
        [l * scale, b * scale, 0.0, 0.0, 1.0],
    ];
    let trig = |deg: f32| {
        let a = deg * std::f32::consts::PI / 180.0;
        (a.sin(), a.cos())
    };
    if rot[0] != 0.0 {
        let (s, c) = trig(rot[0]);
        for v in &mut q {
            (v[1], v[2]) = (c * v[1] - v[2] * s, s * v[1] + c * v[2]);
        }
    }
    if rot[1] != 0.0 {
        let (s, c) = trig(rot[1]);
        for v in &mut q {
            (v[0], v[2]) = (v[0] * c - v[2] * s, c * v[2] + s * v[0]);
        }
    }
    if rot[2] != 0.0 {
        let (s, c) = trig(rot[2]);
        for v in &mut q {
            (v[0], v[1]) = (v[0] * c + v[1] * s, c * v[1] - s * v[0]);
        }
    }
    for v in &mut q {
        let mut w = EYE_DISTANCE + v[2];
        if w == 0.0 || w.is_nan() {
            w = 1.0;
        }
        v[0] = v[0] * EYE_DISTANCE / w;
        v[1] = v[1] * EYE_DISTANCE / w;
    }
    // Twice the signed area; a flat quad shows nothing.
    let area =
        (q[3][0] - q[0][0]) * (q[1][1] - q[0][1]) - (q[1][0] - q[0][0]) * (q[3][1] - q[0][1]);
    (area != 0.0 && q.iter().all(|v| v[0].is_finite() && v[1].is_finite())).then_some(q)
}

/// Smallest and largest x and y of the corners.
fn bounds(q: &[Corner; 4]) -> (f32, f32, f32, f32) {
    let f =
        |i: usize, init: f32, pick: fn(f32, f32) -> f32| q.iter().fold(init, |m, v| pick(m, v[i]));
    (
        f(0, f32::MAX, f32::min),
        f(0, f32::MIN, f32::max),
        f(1, f32::MAX, f32::min),
        f(1, f32::MIN, f32::max),
    )
}

/// Fills `out` (`bw` x `bh`, RGBA) with the part seen through the quad `q`;
/// (`minx`, `miny`) is the screen point of the buffer's top left. One pass
/// per row: the row meets the four edges, and the span between the
/// outermost hits takes its texture coordinates by linear steps (no
/// perspective correction). Source pixels are picked, not filtered, and
/// a source pixel with alpha 0 leaves the buffer as it was.
fn raster_quad(
    out: &mut [u8],
    bw: usize,
    bh: usize,
    minx: f64,
    miny: f64,
    q: &[Corner; 4],
    part: &Part,
) {
    let (pw, ph) = (part.width as f64, part.height as f64);
    for j in 0..bh {
        let y = miny + j as f64;
        // (x, u, v) of the leftmost and the rightmost hit.
        let mut lo: Option<(f64, f64, f64)> = None;
        let mut hi: Option<(f64, f64, f64)> = None;
        for e in 0..4 {
            let (a, b) = (&q[e], &q[(e + 1) % 4]);
            let t = (y - a[1] as f64) / (b[1] as f64 - a[1] as f64);
            if !(0.0..=1.0).contains(&t) {
                continue;
            }
            let at = |i: usize| a[i] as f64 + (b[i] as f64 - a[i] as f64) * t;
            let hit = (at(0), at(3), at(4));
            if lo.is_none_or(|l| hit.0 <= l.0) {
                lo = Some(hit);
            }
            if hi.is_none_or(|h| hit.0 > h.0) {
                hi = Some(hit);
            }
        }
        let (Some(lo), Some(hi)) = (lo, hi) else {
            continue;
        };
        let span = hi.0 - lo.0;
        if span == 0.0 {
            continue;
        }
        let mut x = lo.0;
        while x <= hi.0 {
            let col = (x - minx).trunc();
            if col >= 0.0 && (col as usize) < bw {
                let k = (x - lo.0) / span;
                let u = lo.1 + (hi.1 - lo.1) * k;
                let v = lo.2 + (hi.2 - lo.2) * k;
                let sx = (u * pw - 0.4).floor();
                let sy = (v * ph - 0.4).floor();
                if sx >= 0.0 && sx < pw && sy >= 0.0 && sy < ph {
                    let s = (sy as usize * part.width as usize + sx as usize) * 4;
                    if part.rgba[s + 3] != 0 {
                        let d = (j * bw + col as usize) * 4;
                        out[d..d + 4].copy_from_slice(&part.rgba[s..s + 4]);
                    }
                }
            }
            x += 1.0;
        }
    }
}

/// Draws a picture scaled by `scale` and turned by `rot` (degrees about x,
/// y and z) about the centre of its canvas, with the canvas origin at
/// (x, y). The whole picture is one rectangle; its turned outline gets a
/// buffer that is centred on the picture. Every part is rastered into
/// such a buffer and drawn with its own mode and the layer alpha.
fn blit_rotated(
    canvas: &mut Canvas,
    pic: &Picture,
    x: i32,
    y: i32,
    alpha: u8,
    scale: f64,
    rot: [f32; 3],
) {
    if pic.width == 0 || pic.height == 0 || scale.is_nan() || scale <= 0.0 || scale > 64.0 {
        return;
    }
    let size = (pic.width, pic.height);
    let Some(whole) = quad(size, (0, 0, size.0, size.1), scale as f32, rot) else {
        return;
    };
    let (minx, maxx, miny, maxy) = bounds(&whole);
    let (bw, bh) = ((maxx - minx).trunc() as i64, (maxy - miny).trunc() as i64);
    if bw <= 0 || bh <= 0 || bw * bh > 1 << 24 {
        return;
    }
    let ox = x as i64 + (size.0 as i64 - bw) / 2;
    let oy = y as i64 + (size.1 as i64 - bh) / 2;
    let (ox, oy) = (
        ox.clamp(-1 << 30, 1 << 30) as i32,
        oy.clamp(-1 << 30, 1 << 30) as i32,
    );
    for part in &pic.parts {
        if part.width == 0 || part.height == 0 {
            continue;
        }
        let rect = (part.x, part.y, part.width, part.height);
        let Some(q) = quad(size, rect, scale as f32, rot) else {
            continue;
        };
        let mut rgba = vec![0u8; bw as usize * bh as usize * 4];
        raster_quad(
            &mut rgba,
            bw as usize,
            bh as usize,
            minx as f64,
            miny as f64,
            &q,
            part,
        );
        let flat = Part {
            x: 0,
            y: 0,
            width: bw as u32,
            height: bh as u32,
            rgba,
            blend: part.blend,
            opacity: part.opacity,
        };
        blit_part(canvas, &flat, ox, oy, alpha);
    }
}

/// Draws one drawn slot: its picture moved by the slot position, the draw
/// offset of the slot and the view `offset`. A part picked by a keyframe
/// script shows that part only; a scale other than 1 resamples the parts.
fn draw_slot(canvas: &mut Canvas, s: &Slot, offset: (i32, i32), fx: u32) {
    let Some(p) = s.picture.as_deref() else {
        return;
    };
    let variants = s.variants.as_deref();
    let p = variants.and_then(|v| v.instead(fx)).unwrap_or(p);
    let x = s.x.wrapping_add(s.delta.0).wrapping_add(offset.0);
    let y =
        s.y.wrapping_add(s.delta.1)
            .wrapping_add(offset.1)
            .wrapping_add(s.view_y);
    let single;
    // A button object is a strip of frames: its frame picks the part.
    let part = s.part.or((s.kind == 0xA0).then_some(s.frame));
    // Read: the blitter of a picture with parts reads each part's own
    // opacity byte and never the picture's, so a layer alpha does not
    // reach a composition; choosing a part sets that part's byte to 255
    // and the others' to 0.
    let multi = p.parts.len() > 1 && s.kind != 0xA0;
    let alpha = if multi { 255 } else { s.alpha };
    let p = match part {
        Some(k) if p.parts.len() > 1 => {
            let k = k as usize % p.parts.len();
            let mut part = p.parts[k].clone();
            if multi {
                part.opacity = 255;
            }
            single = Picture {
                width: p.width,
                height: p.height,
                parts: vec![part],
            };
            &single
        }
        _ => p,
    };
    if s.rotation.iter().any(|&a| a != 0.0) {
        blit_rotated(canvas, p, x, y, alpha, s.scale, s.rotation);
    } else if (s.scale - 1.0).abs() < 1e-9 {
        blit(canvas, p, x, y, alpha);
    } else {
        blit_scaled(canvas, p, x, y, alpha, s.scale);
    }
    // Read: the overlay is a picture of its own that shares the place only;
    // the opacity, size and turn of the layer do not reach it.
    if let Some(o) = variants.and_then(|v| v.over(fx)) {
        blit(canvas, o, x, y, 255);
    }
    if let Some(m) = variants.and_then(|v| v.mask(fx)) {
        add_mask(canvas, m, x, y);
    }
}

/// Adds a grey mask to the colours, stretched to the screen.
fn add_mask(canvas: &mut Canvas, mask: &Picture, x: i32, y: i32) {
    let Some(part) = mask.parts.first() else {
        return;
    };
    let (w, h) = (canvas.width as i64, canvas.height as i64);
    let (mw, mh) = (i64::from(part.width), i64::from(part.height));
    if mw == 0 || mh == 0 {
        return;
    }
    for cy in 0..h {
        let my = ((cy - i64::from(y)) * mh).div_euclid(h);
        if !(0..mh).contains(&my) {
            continue;
        }
        for cx in 0..w {
            let mx = ((cx - i64::from(x)) * mw).div_euclid(w);
            if !(0..mw).contains(&mx) {
                continue;
            }
            let v = part.rgba[((my * mw + mx) * 4) as usize];
            let at = ((cy * w + cx) * 4) as usize;
            for c in &mut canvas.rgba[at..at + 3] {
                *c = c.saturating_add(v);
            }
        }
    }
}

/// Draws the visible slots from the head to the tail onto a transparent
/// canvas.
pub fn compose(layers: &Layers, width: u32, height: u32) -> Canvas {
    compose_slots(&layers.slots, width, height, (0, 0), None, !FX_MASKS)
}

/// Like [`compose`], for the slots `keep` accepts.
pub fn compose_where(
    layers: &Layers,
    width: u32,
    height: u32,
    keep: impl Fn(&Slot) -> bool,
) -> Canvas {
    compose_slots_where(&layers.slots, width, height, (0, 0), None, !FX_MASKS, keep)
}

/// Draws a slot list from the head to the tail onto a transparent canvas,
/// every layer moved by `offset` (the view). Screen-effect slots act on
/// what has been drawn below them, in list order. `shown` is the picture
/// on the screen now, which the afterimage effect blends with. `fx` holds
/// the effect switches, which choose among the variants of a picture.
pub fn compose_slots(
    slots: &[Slot],
    width: u32,
    height: u32,
    offset: (i32, i32),
    shown: Option<&Canvas>,
    fx: u32,
) -> Canvas {
    compose_slots_where(slots, width, height, offset, shown, fx, |_| true)
}

/// [`compose_slots`] for the slots `keep` accepts.
pub fn compose_slots_where(
    slots: &[Slot],
    width: u32,
    height: u32,
    offset: (i32, i32),
    shown: Option<&Canvas>,
    fx: u32,
    keep: impl Fn(&Slot) -> bool,
) -> Canvas {
    let mut canvas = Canvas::new(width, height);
    for s in slots.iter().filter(|s| keep(s)) {
        if s.is_drawn() {
            draw_slot(&mut canvas, s, offset, fx);
        } else if s.state == State::Visible && is_effect_kind(s.kind) {
            if let Some((kind, a, b)) = s.effect {
                effects::apply(&mut canvas, kind, a, b, offset, shown);
            }
        }
    }
    canvas
}
