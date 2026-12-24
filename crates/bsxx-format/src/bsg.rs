//! `BSS-Graphics` images and `BSS-Composition` containers.
//!
//! A graphics header is 0x40 bytes:
//!
//! | Offset | Field |
//! | --- | --- |
//! | 0x00 | `BSS-Graphics\0` |
//! | 0x12 | u32 unpacked size |
//! | 0x16 | u16 width, u16 height |
//! | 0x20 | i16 x and y offset of the picture on its canvas |
//! | 0x30 | u8 colour mode: 0 BGRA, 1 BGR, 2 8-bit with palette |
//! | 0x31 | u8 compression: 0 none, 1 run-length, 2 LZ with delta |
//! | 0x32 | u32 data offset, u32 data size, u32 palette offset (offsets from the header) |
//!
//! An 8-bit picture with palette offset 0 has no palette. These are the
//! `_hit` masks of buttons; they decode as grey.
//!
//! Rows are stored bottom-up. Compressed data is split by channel: each
//! of B, G, R (and A) is packed on its own.
//!
//! A composition starts with `BSS-Composition\0`, a u8 frame count at 0x11,
//! and at 0x20 the frames, each a graphics header followed by its data.
//! Some games ship a composition that is only the 0x20-byte header (with
//! a frame count of 1); it is read as having no frames. A frame may itself
//! be a composition; its frames then count as frames of the outer one.
//!
//! The engine also reads plain Windows bitmaps (TJSLG has one).

use crate::bytes::{i16_at, i32_at, slice, u16_at, u32_at, u8_at};
use crate::{Error, Result};

const GRAPHICS: &[u8] = b"BSS-Graphics\0";
const COMPOSITION: &[u8] = b"BSS-Composition\0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Bgra,
    Bgr,
    Indexed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    None,
    Rle,
    Lz,
}

/// A parsed graphics header. Offsets are from the start of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub width: u16,
    pub height: u16,
    pub offset_x: i16,
    pub offset_y: i16,
    pub color: ColorMode,
    pub compression: Compression,
    pub unpacked_size: u32,
    pub data_offset: usize,
    pub data_size: u32,
    /// `None` for an 8-bit picture without a palette.
    pub palette_offset: Option<usize>,
    /// Blend mode the picture asks for (header byte 0x3F): 0 copy, 2 alpha,
    /// 3 to 11 the other modes of the compositor.
    pub blend_mode: u8,
    /// Opacity of the picture: 0xFF minus header byte 0x3E.
    pub opacity: u8,
}

impl Header {
    /// Reads the graphics header that starts at `base`.
    pub fn parse_at(data: &[u8], base: usize) -> Result<Header> {
        if slice(data, base, GRAPHICS.len(), "BSS-Graphics header")? != GRAPHICS {
            return Err(Error::Signature("BSS-Graphics"));
        }
        let color = match u8_at(data, base + 0x30, "colour mode")? {
            0 => ColorMode::Bgra,
            1 => ColorMode::Bgr,
            2 => ColorMode::Indexed,
            v => {
                return Err(Error::Unsupported {
                    what: "BSS-Graphics colour mode",
                    value: v as u32,
                })
            }
        };
        let compression = match u8_at(data, base + 0x31, "compression")? {
            0 => Compression::None,
            1 => Compression::Rle,
            2 => Compression::Lz,
            v => {
                return Err(Error::Unsupported {
                    what: "BSS-Graphics compression",
                    value: v as u32,
                })
            }
        };
        Ok(Header {
            width: u16_at(data, base + 0x16, "width")?,
            height: u16_at(data, base + 0x18, "height")?,
            offset_x: i16_at(data, base + 0x20, "offset")?,
            offset_y: i16_at(data, base + 0x22, "offset")?,
            color,
            compression,
            unpacked_size: u32_at(data, base + 0x12, "unpacked size")?,
            data_offset: base + u32_at(data, base + 0x32, "data offset")? as usize,
            data_size: u32_at(data, base + 0x36, "data size")?,
            palette_offset: match u32_at(data, base + 0x3A, "palette offset")? {
                0 => None,
                v => Some(base + v as usize),
            },
            blend_mode: u8_at(data, base + 0x3F, "blend mode")?,
            opacity: 0xFF - u8_at(data, base + 0x3E, "opacity")?,
        })
    }
}

/// A decoded picture: RGBA, rows top-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub rgba: Vec<u8>,
    /// See [`Header::blend_mode`].
    pub blend_mode: u8,
    /// See [`Header::opacity`].
    pub opacity: u8,
}

/// Whether `data` is a graphics file or a composition.
pub fn is_bsg(data: &[u8]) -> bool {
    data.starts_with(GRAPHICS) || data.starts_with(COMPOSITION)
}

/// Whether `data` is a picture the engine reads: a graphics file, a
/// composition or a Windows bitmap.
pub fn is_picture(data: &[u8]) -> bool {
    is_bsg(data) || data.starts_with(b"BM")
}

/// Decodes a Windows bitmap of 8, 24 or 32 bits a pixel. The engine looks at
/// nothing else of its header (Read: no compression and no top-down rows).
/// The indices are those of an 8-bit one, rows top-down.
fn decode_bitmap(data: &[u8]) -> Result<(Image, Option<Vec<u8>>)> {
    let u32_of = |at| {
        Ok::<_, Error>(u32::from_le_bytes(
            slice(data, at, 4, "bitmap header")?.try_into().unwrap(),
        ))
    };
    let (at, w, h) = (u32_of(10)? as usize, u32_of(0x12)?, u32_of(0x16)?);
    let bits = u16_at(data, 0x1c, "bitmap depth")?;
    let bytes = match bits {
        8 | 24 | 32 => bits as usize / 8,
        _ => {
            return Err(Error::Unsupported {
                what: "bitmap depth",
                value: bits as u32,
            })
        }
    };
    if w > u16::MAX as u32 || h > u16::MAX as u32 {
        return Err(Error::Invalid(format!("bitmap of {w}x{h}")));
    }
    let (wide, high) = (w as usize, h as usize);
    let pitch = (wide * bytes + 3) & !3;
    let pixels = slice(data, at, pitch * high, "bitmap pixels")?;
    let palette = match bytes {
        1 => slice(data, 0x36, 0x400, "bitmap palette")?,
        _ => &[],
    };
    let mut rgba = Vec::with_capacity(wide * high * 4);
    let mut indices = Vec::new();
    for y in (0..high).rev() {
        let row = &pixels[y * pitch..][..wide * bytes];
        for px in row.chunks_exact(bytes) {
            match *px {
                [i] => {
                    let c = &palette[i as usize * 4..][..4];
                    rgba.extend([c[2], c[1], c[0], 255]);
                    indices.push(i);
                }
                [b, g, r] => rgba.extend([r, g, b, 255]),
                // Read: the alpha is stored the other way round.
                _ => rgba.extend([px[2], px[1], px[0], !px[3]]),
            }
        }
    }
    let image = Image {
        width: w,
        height: h,
        offset_x: 0,
        offset_y: 0,
        rgba,
        // Read: below 32 bits it is copied, else blended by its alpha.
        blend_mode: if bytes == 4 { 2 } else { 0 },
        opacity: 255,
    };
    Ok((image, (bytes == 1).then_some(indices)))
}

/// Where the first graphics header is: past the header of a composition,
/// and of any composition nested as its first frame.
fn first_frame(data: &[u8]) -> usize {
    let mut base = 0;
    while data.get(base..).is_some_and(|d| d.starts_with(COMPOSITION)) {
        base += 0x20;
    }
    base
}

/// Decodes a graphics file, or the first frame of a composition.
pub fn decode(data: &[u8]) -> Result<Image> {
    let base = first_frame(data);
    decode_at(data, base)
}

/// Offsets of the frames of a composition (each a graphics header), or
/// `[0]` for a plain graphics file. A composition that ends after its
/// header has no frames.
pub fn frames(data: &[u8]) -> Result<Vec<usize>> {
    if !data.starts_with(COMPOSITION) {
        Header::parse_at(data, 0)?;
        return Ok(vec![0]);
    }
    if data.len() == 0x20 {
        return Ok(Vec::new());
    }
    let mut offsets = Vec::new();
    walk_composition(data, 0, &mut offsets)?;
    Ok(offsets)
}

/// Adds the graphics frames of the composition at `base` to `out` and
/// returns where it ends. A frame may itself be a composition; the engine
/// loads it as a child picture at the parent's origin, so its frames are
/// added in place.
fn walk_composition(data: &[u8], base: usize, out: &mut Vec<usize>) -> Result<usize> {
    let count = u8_at(data, base + 0x11, "frame count")?;
    let mut at = base + 0x20;
    for _ in 0..count {
        if data.get(at..).is_some_and(|d| d.starts_with(COMPOSITION)) {
            at = walk_composition(data, at, out)?;
            continue;
        }
        let h = Header::parse_at(data, at)?;
        out.push(at);
        at += 0x40 + h.data_size as usize;
    }
    Ok(at)
}

/// A picture with all its frames: a plain graphics file has one frame, a
/// composition has a canvas size and any number of frames, each placed by
/// its own offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frames {
    pub width: u32,
    pub height: u32,
    pub images: Vec<Image>,
}

/// Decodes every frame of a graphics file or composition, or a bitmap. The canvas size of
/// a composition is the size in its own header; a plain file is its own
/// canvas.
pub fn decode_all(data: &[u8]) -> Result<Frames> {
    if data.starts_with(b"BM") {
        let (image, _) = decode_bitmap(data)?;
        return Ok(Frames {
            width: image.width,
            height: image.height,
            images: vec![image],
        });
    }
    let mut images = Vec::new();
    for at in frames(data)? {
        images.push(decode_at(data, at)?);
    }
    let (width, height) = if data.starts_with(COMPOSITION) {
        (
            u16_at(data, 0x16, "canvas width")? as u32,
            u16_at(data, 0x18, "canvas height")? as u32,
        )
    } else {
        images.first().map_or((0, 0), |i| (i.width, i.height))
    };
    Ok(Frames {
        width,
        height,
        images,
    })
}

/// The palette indices of an 8-bit graphics file (or of the first frame of a
/// composition), rows top-down, with its size. `None` when the picture is
/// not indexed.
pub fn decode_indices(data: &[u8]) -> Result<Option<(u32, u32, Vec<u8>)>> {
    if data.starts_with(b"BM") {
        let (image, indices) = decode_bitmap(data)?;
        return Ok(indices.map(|i| (image.width, image.height, i)));
    }
    let base = first_frame(data);
    let h = Header::parse_at(data, base)?;
    if h.color != ColorMode::Indexed {
        return Ok(None);
    }
    let (w, ht) = (h.width as usize, h.height as usize);
    let buf = unpack(data, &h)?;
    let mut out = Vec::with_capacity(w * ht);
    for y in 0..ht {
        let from = (ht - 1 - y) * w;
        out.extend_from_slice(&buf[from..from + w]);
    }
    Ok(Some((w as u32, ht as u32, out)))
}

/// Decodes the graphics header at `base` and its pixels.
pub fn decode_at(data: &[u8], base: usize) -> Result<Image> {
    let h = Header::parse_at(data, base)?;
    let (w, ht) = (h.width as usize, h.height as usize);
    let pixel = if h.color == ColorMode::Indexed { 1 } else { 4 };
    let buf = unpack(data, &h)?;
    let palette = match (h.color, h.palette_offset) {
        (ColorMode::Indexed, Some(at)) => Some(slice(data, at, 0x400, "palette")?),
        _ => None,
    };
    let mut rgba = vec![0u8; w * ht * 4];
    for y in 0..ht {
        let src_row = (ht - 1 - y) * w * pixel;
        for x in 0..w {
            let out = &mut rgba[(y * w + x) * 4..][..4];
            match (h.color, palette) {
                (ColorMode::Indexed, Some(pal)) => {
                    let c = &pal[buf[src_row + x] as usize * 4..][..4];
                    out.copy_from_slice(&[c[2], c[1], c[0], 255]);
                }
                (ColorMode::Indexed, None) => {
                    let v = buf[src_row + x];
                    out.copy_from_slice(&[v, v, v, 255]);
                }
                _ => {
                    let p = &buf[src_row + x * 4..][..4];
                    let a = if h.color == ColorMode::Bgr { 255 } else { p[3] };
                    out.copy_from_slice(&[p[2], p[1], p[0], a]);
                }
            }
        }
    }
    Ok(Image {
        width: w as u32,
        height: ht as u32,
        offset_x: h.offset_x as i32,
        offset_y: h.offset_y as i32,
        rgba,
        blend_mode: h.blend_mode,
        opacity: h.opacity,
    })
}

/// The pixel data of a graphics file, unpacked: bottom-up rows of one byte
/// (indexed) or four bytes (BGRA) per pixel.
fn unpack(data: &[u8], h: &Header) -> Result<Vec<u8>> {
    let (w, ht) = (h.width as usize, h.height as usize);
    let pixel = if h.color == ColorMode::Indexed { 1 } else { 4 };
    let len = (h.unpacked_size as usize).max(w * ht * pixel);
    let mut buf = vec![0u8; len];
    let mut src = Reader {
        data: slice(
            data,
            h.data_offset,
            h.data_size as usize,
            "BSS-Graphics data",
        )?,
        pos: 0,
    };
    match h.compression {
        Compression::None => {
            if h.color == ColorMode::Bgr {
                for (px, rgb) in buf.chunks_exact_mut(4).zip(src.data.chunks_exact(3)) {
                    px[..3].copy_from_slice(rgb);
                }
            } else {
                let n = src.data.len().min(buf.len());
                buf[..n].copy_from_slice(&src.data[..n]);
            }
        }
        Compression::Rle | Compression::Lz => {
            let channels = match h.color {
                ColorMode::Bgra => 4,
                ColorMode::Bgr => 3,
                ColorMode::Indexed => 1,
            };
            for ch in 0..channels {
                if h.compression == Compression::Rle {
                    unpack_rle(&mut src, &mut buf, ch, pixel)?;
                } else {
                    unpack_lz(&mut src, &mut buf, ch, pixel)?;
                }
            }
        }
    }
    Ok(buf)
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8> {
        let b = u8_at(self.data, self.pos, "compressed data")?;
        self.pos += 1;
        Ok(b)
    }
    fn i32(&mut self) -> Result<i32> {
        let v = i32_at(self.data, self.pos, "compressed data")?;
        self.pos += 4;
        Ok(v)
    }
}

fn put(buf: &mut [u8], dst: usize, b: u8) -> Result<()> {
    *buf.get_mut(dst).ok_or_else(|| {
        Error::Invalid(format!(
            "compressed data writes past the picture at {dst:#x}"
        ))
    })? = b;
    Ok(())
}

/// One channel of run-length data: an i32 byte count, then runs. A signed
/// count byte `n >= 0` copies `n + 1` bytes; `n < 0` repeats the next byte
/// `1 - n` times.
fn unpack_rle(src: &mut Reader, buf: &mut [u8], mut dst: usize, step: usize) -> Result<()> {
    let mut remaining = src.i32()?;
    while remaining > 0 {
        let n = src.byte()? as i8 as i32;
        remaining -= 1;
        if n >= 0 {
            for _ in 0..=n {
                put(buf, dst, src.byte()?)?;
                remaining -= 1;
                dst += step;
            }
        } else {
            let b = src.byte()?;
            remaining -= 1;
            for _ in 0..1 - n {
                put(buf, dst, b)?;
                dst += step;
            }
        }
    }
    Ok(())
}

/// One channel of LZ data: a control byte, an i32 size counting these five
/// bytes, then literals and back references (`control, distance, count`;
/// `control, control` is a literal control byte). Distances above the
/// control byte are one less. Each byte is then a delta from the previous
/// pixel's.
fn unpack_lz(src: &mut Reader, buf: &mut [u8], plane: usize, step: usize) -> Result<()> {
    let mut dst = plane;
    let control = src.byte()?;
    let mut remaining = src.i32()? - 5;
    while remaining > 0 {
        let c = src.byte()?;
        remaining -= 1;
        if c == control {
            let mut dist = src.byte()? as usize;
            remaining -= 1;
            if dist != control as usize {
                let count = src.byte()?;
                remaining -= 1;
                if dist > control as usize {
                    dist -= 1;
                }
                let back = dist * step;
                for _ in 0..count {
                    let from = dst.checked_sub(back).ok_or_else(|| {
                        Error::Invalid("LZ reference before the start of the picture".into())
                    })?;
                    let b = *buf
                        .get(from)
                        .ok_or_else(|| Error::Invalid("LZ reference past the picture".into()))?;
                    put(buf, dst, b)?;
                    dst += step;
                }
                continue;
            }
        }
        put(buf, dst, c)?;
        dst += step;
    }
    let mut i = plane + step;
    while i < buf.len() {
        buf[i] = buf[i].wrapping_add(buf[i - step]);
        i += step;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(w: u16, h: u16, color: u8, comp: u8, unpacked: u32, data: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 0x40];
        out[..GRAPHICS.len()].copy_from_slice(GRAPHICS);
        out[0x12..0x16].copy_from_slice(&unpacked.to_le_bytes());
        out[0x16..0x18].copy_from_slice(&w.to_le_bytes());
        out[0x18..0x1A].copy_from_slice(&h.to_le_bytes());
        out[0x20..0x22].copy_from_slice(&(-3i16).to_le_bytes());
        out[0x22..0x24].copy_from_slice(&7i16.to_le_bytes());
        out[0x30] = color;
        out[0x31] = comp;
        out[0x32..0x36].copy_from_slice(&0x40u32.to_le_bytes());
        out[0x36..0x3A].copy_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn windows_bitmaps() {
        let bitmap = |bits: u16, body: &[u8]| {
            let mut d = vec![0u8; 0x36];
            d[..2].copy_from_slice(b"BM");
            d[10] = 0x36;
            d[0x12] = 1;
            d[0x16] = 2;
            d[0x1c..0x1e].copy_from_slice(&bits.to_le_bytes());
            d.extend_from_slice(body);
            d
        };
        // Rows go bottom-up and are padded to four bytes.
        let d = bitmap(24, &[1, 2, 3, 0, 4, 5, 6, 0]);
        assert!(is_picture(&d) && !is_bsg(&d));
        let f = decode_all(&d).unwrap();
        assert_eq!((f.width, f.height), (1, 2));
        assert_eq!(f.images[0].rgba, [6, 5, 4, 255, 3, 2, 1, 255]);
        assert_eq!(f.images[0].blend_mode, 0);
        assert_eq!(decode_indices(&d).unwrap(), None);
        let f = decode_all(&bitmap(32, &[1, 2, 3, 0, 4, 5, 6, 255])).unwrap();
        assert_eq!(f.images[0].rgba, [6, 5, 4, 0, 3, 2, 1, 255]);
        let mut body = vec![0u8; 0x400];
        body[4..7].copy_from_slice(&[7, 8, 9]);
        body.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        let mut d = bitmap(8, &body);
        d[10..12].copy_from_slice(&0x436u16.to_le_bytes());
        assert_eq!(decode_all(&d).unwrap().images[0].rgba[4..], [9, 8, 7, 255]);
        assert_eq!(decode_indices(&d).unwrap(), Some((1, 2, vec![0, 1])));
        assert!(decode_all(&bitmap(24, &[1, 2])).is_err());
        assert!(decode_all(&bitmap(4, &[0; 8])).is_err());
    }

    #[test]
    fn composition_all_frames() {
        let a = header(1, 1, 0, 0, 4, &[1, 2, 3, 4]);
        let b = header(2, 1, 0, 0, 8, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut data = vec![0u8; 0x20];
        data[..COMPOSITION.len()].copy_from_slice(COMPOSITION);
        data[0x11] = 2;
        data[0x16..0x18].copy_from_slice(&640u16.to_le_bytes());
        data[0x18..0x1A].copy_from_slice(&480u16.to_le_bytes());
        data.extend_from_slice(&a);
        data.extend_from_slice(&b);
        let all = decode_all(&data).unwrap();
        assert_eq!((all.width, all.height), (640, 480));
        assert_eq!(all.images.len(), 2);
        assert_eq!(all.images[1].width, 2);
        let plain = decode_all(&b).unwrap();
        assert_eq!((plain.width, plain.height, plain.images.len()), (2, 1, 1));
    }

    #[test]
    fn blend_mode_and_opacity() {
        let mut data = header(1, 1, 0, 0, 4, &[1, 2, 3, 4]);
        // Plain header: copy mode, fully opaque.
        let img = decode(&data).unwrap();
        assert_eq!((img.blend_mode, img.opacity), (0, 255));
        data[0x3E] = 0x40;
        data[0x3F] = 5;
        let h = Header::parse_at(&data, 0).unwrap();
        assert_eq!((h.blend_mode, h.opacity), (5, 0xBF));
        let img = decode(&data).unwrap();
        assert_eq!((img.blend_mode, img.opacity), (5, 0xBF));
    }

    #[test]
    fn indices_top_down() {
        // 2x2, indexed, no palette: the bottom row is stored first.
        let data = header(2, 2, 2, 0, 4, &[3, 4, 1, 0]);
        assert_eq!(
            decode_indices(&data).unwrap(),
            Some((2, 2, vec![1, 0, 3, 4]))
        );
        let bgra = header(1, 1, 0, 0, 4, &[1, 2, 3, 4]);
        assert_eq!(decode_indices(&bgra).unwrap(), None);
    }

    #[test]
    fn raw_bgra_bottom_up() {
        // 1x2: bottom row stored first.
        let data = header(1, 2, 0, 0, 8, &[1, 2, 3, 4, 5, 6, 7, 8]);
        let img = decode(&data).unwrap();
        assert_eq!((img.offset_x, img.offset_y), (-3, 7));
        assert_eq!(img.rgba, [7, 6, 5, 8, 3, 2, 1, 4]);
    }

    #[test]
    fn raw_bgr() {
        let data = header(2, 1, 1, 0, 8, &[1, 2, 3, 4, 5, 6]);
        assert_eq!(decode(&data).unwrap().rgba, [3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn rle_planes() {
        // 3x1 BGR; each plane: count, then runs.
        let mut d = Vec::new();
        // B: repeat 10 three times (n = -2).
        d.extend_from_slice(&2i32.to_le_bytes());
        d.extend_from_slice(&[0xFE, 10]);
        // G: literal 1, 2, 3 (n = 2).
        d.extend_from_slice(&4i32.to_le_bytes());
        d.extend_from_slice(&[2, 1, 2, 3]);
        // R: literal 9 then repeat 8 twice.
        d.extend_from_slice(&4i32.to_le_bytes());
        d.extend_from_slice(&[0, 9, 0xFF, 8]);
        let data = header(3, 1, 1, 1, 12, &d);
        assert_eq!(
            decode(&data).unwrap().rgba,
            [9, 1, 10, 255, 8, 2, 10, 255, 8, 3, 10, 255]
        );
    }

    #[test]
    fn lz_indexed_with_delta() {
        // 4x1 indexed. Control 0xF0. Literal 1, then a back reference of
        // distance 1, count 3: raw bytes 1,1,1,1, deltas give 1,2,3,4.
        let mut d = vec![0xF0];
        d.extend_from_slice(&9i32.to_le_bytes());
        d.extend_from_slice(&[1, 0xF0, 1, 3]);
        let mut data = header(4, 1, 2, 2, 4, &d);
        let pal_at = data.len() as u32;
        data[0x3A..0x3E].copy_from_slice(&pal_at.to_le_bytes());
        for i in 0..256u32 {
            data.extend_from_slice(&[i as u8, 0, 0, 0]);
        }
        let img = decode(&data).unwrap();
        let blues: Vec<u8> = img.rgba.chunks(4).map(|p| p[2]).collect();
        assert_eq!(blues, [1, 2, 3, 4]);
    }

    #[test]
    fn indexed_without_palette_is_grey() {
        // 2x1 run-length mask: repeat 0xFF once, literal 0.
        let mut d = Vec::new();
        d.extend_from_slice(&4i32.to_le_bytes());
        d.extend_from_slice(&[0xFF, 0xFF, 0, 0]);
        let data = header(3, 1, 2, 1, 3, &d);
        assert_eq!(Header::parse_at(&data, 0).unwrap().palette_offset, None);
        assert_eq!(
            decode(&data).unwrap().rgba,
            [255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255]
        );
    }

    #[test]
    fn composition_frames() {
        let f1 = header(1, 1, 0, 0, 4, &[1, 2, 3, 4]);
        let f2 = header(1, 1, 0, 0, 4, &[5, 6, 7, 8]);
        let mut data = vec![0u8; 0x20];
        data[..COMPOSITION.len()].copy_from_slice(COMPOSITION);
        data[0x11] = 2;
        data.extend_from_slice(&f1);
        data.extend_from_slice(&f2);
        let fr = frames(&data).unwrap();
        assert_eq!(fr, [0x20, 0x20 + 0x44]);
        assert_eq!(decode_at(&data, fr[1]).unwrap().rgba, [7, 6, 5, 8]);
        assert_eq!(decode(&data).unwrap().rgba, [3, 2, 1, 4]);
    }

    #[test]
    fn nested_composition() {
        let f1 = header(1, 1, 0, 0, 4, &[1, 2, 3, 4]);
        let f2 = header(1, 1, 0, 0, 4, &[5, 6, 7, 8]);
        let mut data = vec![0u8; 0x40];
        data[..COMPOSITION.len()].copy_from_slice(COMPOSITION);
        data[0x11] = 1;
        data[0x20..0x20 + COMPOSITION.len()].copy_from_slice(COMPOSITION);
        data[0x31] = 2;
        data.extend_from_slice(&f1);
        data.extend_from_slice(&f2);
        assert_eq!(frames(&data).unwrap(), [0x40, 0x40 + 0x44]);
        assert_eq!(decode(&data).unwrap().rgba, [3, 2, 1, 4]);
        assert_eq!(decode_all(&data).unwrap().images.len(), 2);
    }

    #[test]
    fn header_only_composition() {
        let mut data = vec![0u8; 0x20];
        data[..COMPOSITION.len()].copy_from_slice(COMPOSITION);
        data[0x11] = 1;
        assert!(frames(&data).unwrap().is_empty());
        data.extend_from_slice(&[0; 4]);
        assert!(frames(&data).is_err());
    }

    #[test]
    fn bad_lz_reference() {
        let mut d = vec![0xF0];
        d.extend_from_slice(&8i32.to_le_bytes());
        d.extend_from_slice(&[0xF0, 5, 1]);
        let data = header(1, 1, 0, 2, 4, &d);
        assert!(decode(&data).is_err());
    }
}
