//! Movies: what the session needs from a decoder, and the one built on
//! `bsxx-movie` (feature `movie`).
//!
//! The decoder is asked for frames by time, so a run stays deterministic:
//! the session passes the virtual clock, never a wall clock.

use crate::compose::Canvas;
use crate::picture::Assets;
use bsxx_audio::decode::Source;

/// A movie being played.
pub trait MovieDecoder {
    /// Width and height of the video in pixels.
    fn size(&self) -> (u32, u32);
    fn duration_ms(&self) -> u64;
    /// Decodes up to the frame due `ms` after the start. Returns whether the
    /// picture changed.
    fn advance_to_ms(&mut self, ms: u64) -> bool;
    /// The current frame as RGBA, `None` before the first one is due.
    fn rgba(&self) -> Option<&[u8]>;
    /// The stream has no more frames.
    fn ended(&self) -> bool;
    /// The sound as a mixer source at `rate` Hz stereo, if the movie has any.
    fn audio(&mut self, rate: u32) -> Option<Box<dyn Source>>;
}

/// Finds and opens a movie by its path in the game folder
/// (`movie/op.mpg`).
pub type MovieLoader = Box<dyn FnMut(&mut dyn Assets, &str) -> Option<Box<dyn MovieDecoder>>>;

/// The loader that reads the file through the assets and decodes MPEG-1.
/// `None` when the crate is built without the `movie` feature.
pub fn default_loader() -> Option<MovieLoader> {
    #[cfg(feature = "movie")]
    {
        Some(Box::new(|assets, path| {
            let bytes = assets.file(path)?;
            let m = bsxx_movie::Movie::open(bytes).ok()?;
            Some(Box::new(Mpeg {
                video: m.video(),
                movie: m,
            }))
        }))
    }
    #[cfg(not(feature = "movie"))]
    {
        None
    }
}

#[cfg(feature = "movie")]
struct Mpeg {
    movie: bsxx_movie::Movie,
    video: bsxx_movie::Video,
}

#[cfg(feature = "movie")]
impl MovieDecoder for Mpeg {
    fn size(&self) -> (u32, u32) {
        (self.movie.width(), self.movie.height())
    }

    fn duration_ms(&self) -> u64 {
        self.movie.duration_ms()
    }

    fn advance_to_ms(&mut self, ms: u64) -> bool {
        self.video.advance_to_ms(ms)
    }

    fn rgba(&self) -> Option<&[u8]> {
        self.video.has_frame().then(|| self.video.rgba())
    }

    fn ended(&self) -> bool {
        self.video.ended()
    }

    fn audio(&mut self, rate: u32) -> Option<Box<dyn Source>> {
        self.movie
            .audio(rate)
            .map(|a| Box::new(MpegAudio(a)) as Box<dyn Source>)
    }
}

#[cfg(feature = "movie")]
struct MpegAudio(bsxx_movie::Audio);

#[cfg(feature = "movie")]
impl Source for MpegAudio {
    fn channels(&self) -> usize {
        2
    }

    fn rate(&self) -> u32 {
        self.0.rate()
    }

    fn next_block(&mut self) -> bsxx_audio::Result<Option<Vec<i16>>> {
        Ok(self.0.next_block())
    }

    fn restart(&mut self) -> bsxx_audio::Result<()> {
        self.0.restart();
        Ok(())
    }
}

/// A movie that is playing, with its last frame already fitted to the
/// screen.
pub(crate) struct Playing {
    pub(crate) dec: Box<dyn MovieDecoder>,
    pub(crate) start_ms: u64,
    pub(crate) screen: Canvas,
    pub(crate) shown: bool,
}

impl Playing {
    pub(crate) fn new(dec: Box<dyn MovieDecoder>, start_ms: u64, size: (u32, u32)) -> Playing {
        Playing {
            dec,
            start_ms,
            screen: Canvas::new(size.0, size.1),
            shown: false,
        }
    }

    /// Decodes up to the clock and refits the frame when it changed.
    pub(crate) fn step(&mut self, now_ms: u64) {
        let at = now_ms.saturating_sub(self.start_ms);
        if self.dec.advance_to_ms(at) {
            if let Some(src) = self.dec.rgba() {
                let (w, h) = self.dec.size();
                fit(src, w, h, &mut self.screen);
                self.shown = true;
            }
        }
    }
}

/// Draws a frame into the canvas, as large as fits with its shape kept and
/// centred, on black. Smoothed (bilinear) when it is scaled.
pub(crate) fn fit(src: &[u8], sw: u32, sh: u32, out: &mut Canvas) {
    let (dw, dh) = (out.width, out.height);
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw as usize * sh as usize * 4 {
        return;
    }
    for px in out.rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[0, 0, 0, 255]);
    }
    if (sw, sh) == (dw, dh) {
        out.rgba
            .copy_from_slice(&src[..dw as usize * dh as usize * 4]);
        return;
    }
    // Fitted size, rounded, at least one pixel.
    let (tw, th) = if u64::from(sw) * u64::from(dh) > u64::from(sh) * u64::from(dw) {
        (
            dw,
            ((u64::from(sh) * u64::from(dw) + u64::from(sw) / 2) / u64::from(sw)).max(1) as u32,
        )
    } else {
        (
            ((u64::from(sw) * u64::from(dh) + u64::from(sh) / 2) / u64::from(sh)).max(1) as u32,
            dh,
        )
    };
    let (ox, oy) = ((dw - tw.min(dw)) / 2, (dh - th.min(dh)) / 2);
    let (tw, th) = (tw.min(dw), th.min(dh));
    let (kx, ky) = (sw as f32 / tw as f32, sh as f32 / th as f32);
    let get =
        |x: u32, y: u32, c: usize| f32::from(src[(y as usize * sw as usize + x as usize) * 4 + c]);
    for y in 0..th {
        // Average over the source footprint of the output pixel when
        // shrinking, else interpolate between the nearest two.
        let (y0, y1) = (y as f32 * ky, (y + 1) as f32 * ky);
        for x in 0..tw {
            let (x0, x1) = (x as f32 * kx, (x + 1) as f32 * kx);
            let (ix0, ix1) = (x0 as u32, (x1.ceil() as u32).clamp(1, sw));
            let (iy0, iy1) = (y0 as u32, (y1.ceil() as u32).clamp(1, sh));
            let mut acc = [0.0f32; 3];
            let mut wsum = 0.0f32;
            for sy in iy0..iy1.max(iy0 + 1).min(sh) {
                let wy = (y1.min((sy + 1) as f32) - y0.max(sy as f32)).max(0.0);
                for sx in ix0..ix1.max(ix0 + 1).min(sw) {
                    let wx = (x1.min((sx + 1) as f32) - x0.max(sx as f32)).max(0.0);
                    let w = wx * wy;
                    for (c, a) in acc.iter_mut().enumerate() {
                        *a += get(sx, sy, c) * w;
                    }
                    wsum += w;
                }
            }
            let o = ((oy + y) as usize * dw as usize + (ox + x) as usize) * 4;
            if wsum > 0.0 {
                for (d, a) in out.rgba[o..o + 3].iter_mut().zip(acc) {
                    *d = (a / wsum).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}
