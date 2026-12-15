//! A safe wrapper over pl_mpeg, which reads MPEG-1 video and MP2 audio from
//! a program stream held in memory.
//!
//! A [`Movie`] holds the bytes and what the headers say. [`Movie::video`]
//! and [`Movie::audio`] each open their own decoder over the same bytes, so
//! the picture and the sound are decoded independently, by time.

use std::fmt;
use std::sync::Arc;

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

extern "C" {
    fn bsxx_mpeg_open(bytes: *const u8, len: usize, kind: i32) -> *mut Raw;
    fn bsxx_mpeg_close(m: *mut Raw);
    fn bsxx_mpeg_width(m: *mut Raw) -> i32;
    fn bsxx_mpeg_height(m: *mut Raw) -> i32;
    fn bsxx_mpeg_framerate(m: *mut Raw) -> f64;
    fn bsxx_mpeg_samplerate(m: *mut Raw) -> i32;
    fn bsxx_mpeg_video_streams(m: *mut Raw) -> i32;
    fn bsxx_mpeg_audio_streams(m: *mut Raw) -> i32;
    fn bsxx_mpeg_duration(m: *mut Raw) -> f64;
    fn bsxx_mpeg_rewind(m: *mut Raw);
    fn bsxx_mpeg_video_to(m: *mut Raw, t: f64, rgba: *mut u8) -> i32;
    fn bsxx_mpeg_audio_next(m: *mut Raw, out: *mut f32) -> i32;
}

/// Why a movie could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The bytes are not an MPEG program stream with headers.
    NotMpeg,
    /// The stream has no video.
    NoVideo,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotMpeg => f.write_str("not an MPEG-1 program stream"),
            Error::NoVideo => f.write_str("the stream has no video"),
        }
    }
}

impl std::error::Error for Error {}

/// An open pl_mpeg decoder plus the bytes it reads.
struct Handle {
    raw: *mut Raw,
    _data: Arc<[u8]>,
}

// pl_mpeg keeps no thread-local state, and a handle is only used through
// `&mut` of its owner.
unsafe impl Send for Handle {}

impl Handle {
    fn open(data: &Arc<[u8]>, kind: i32) -> Result<Handle, Error> {
        // SAFETY: the bytes live as long as the handle (it keeps the `Arc`)
        // and pl_mpeg only reads them.
        let raw = unsafe { bsxx_mpeg_open(data.as_ptr(), data.len(), kind) };
        if raw.is_null() {
            return Err(Error::NotMpeg);
        }
        Ok(Handle {
            raw,
            _data: data.clone(),
        })
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from `bsxx_mpeg_open` and is closed once.
        unsafe { bsxx_mpeg_close(self.raw) }
    }
}

/// A movie: the bytes and the facts of its headers.
#[derive(Clone)]
pub struct Movie {
    data: Arc<[u8]>,
    width: u32,
    height: u32,
    frame_rate: f64,
    duration: f64,
    audio_rate: Option<u32>,
}

impl fmt::Debug for Movie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Movie")
            .field("size", &(self.width, self.height))
            .field("frame_rate", &self.frame_rate)
            .field("duration", &self.duration)
            .field("audio_rate", &self.audio_rate)
            .finish()
    }
}

impl Movie {
    /// Opens a program stream held in memory.
    pub fn open(data: impl Into<Arc<[u8]>>) -> Result<Movie, Error> {
        let data: Arc<[u8]> = data.into();
        let h = Handle::open(&data, 1)?;
        // SAFETY: `h.raw` is a live handle.
        let (w, hh, fr, dur, vs) = unsafe {
            (
                bsxx_mpeg_width(h.raw),
                bsxx_mpeg_height(h.raw),
                bsxx_mpeg_framerate(h.raw),
                bsxx_mpeg_duration(h.raw),
                bsxx_mpeg_video_streams(h.raw),
            )
        };
        if vs < 1 || w <= 0 || hh <= 0 {
            return Err(Error::NoVideo);
        }
        let audio_rate = Handle::open(&data, 2).ok().and_then(|a| {
            // SAFETY: `a.raw` is a live handle.
            let (n, r) = unsafe { (bsxx_mpeg_audio_streams(a.raw), bsxx_mpeg_samplerate(a.raw)) };
            (n > 0 && r > 0).then_some(r as u32)
        });
        Ok(Movie {
            data,
            width: w as u32,
            height: hh as u32,
            frame_rate: fr,
            duration: if dur.is_finite() && dur > 0.0 {
                dur
            } else {
                0.0
            },
            audio_rate,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn frame_rate(&self) -> f64 {
        self.frame_rate
    }

    /// Length in seconds, from the time stamps of the stream.
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// Length in whole milliseconds.
    pub fn duration_ms(&self) -> u64 {
        (self.duration * 1000.0).round() as u64
    }

    /// The sample rate of the audio stream, if there is one.
    pub fn audio_rate(&self) -> Option<u32> {
        self.audio_rate
    }

    /// A new video decoder at the start.
    pub fn video(&self) -> Video {
        // The first open worked on the same bytes.
        let h = Handle::open(&self.data, 1).expect("movie reopens");
        Video {
            h,
            rgba: vec![0; self.width as usize * self.height as usize * 4],
            width: self.width,
            height: self.height,
            shown: false,
            ended: false,
        }
    }

    /// A new audio decoder at the start, giving interleaved stereo at
    /// `rate` Hz, or `None` when the movie has no audio.
    pub fn audio(&self, rate: u32) -> Option<Audio> {
        let src_rate = self.audio_rate?;
        let h = Handle::open(&self.data, 2).ok()?;
        Some(Audio {
            h,
            src_rate,
            rate: rate.max(1),
            pos: 0.0,
            last: [0.0; 2],
        })
    }
}

/// The picture side: frames by time.
pub struct Video {
    h: Handle,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    shown: bool,
    ended: bool,
}

impl Video {
    /// Decodes up to the frame due at `ms` from the start and returns
    /// whether the picture changed. Time only moves forward; to go back,
    /// [`Video::restart`] first.
    pub fn advance_to_ms(&mut self, ms: u64) -> bool {
        if self.ended {
            return false;
        }
        // SAFETY: the buffer holds width * height * 4 bytes, which is what
        // the shim writes at most.
        let r =
            unsafe { bsxx_mpeg_video_to(self.h.raw, ms as f64 / 1000.0, self.rgba.as_mut_ptr()) };
        if r & 2 != 0 {
            self.ended = true;
        }
        if r & 1 != 0 {
            self.shown = true;
        }
        r & 1 != 0
    }

    /// The current frame as RGBA, rows top-down, alpha 255. Black until the
    /// first frame is due.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Whether a frame has been decoded yet.
    pub fn has_frame(&self) -> bool {
        self.shown
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Whether the stream has no more frames (the last one stays in
    /// [`Video::rgba`]).
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Back to the first frame.
    pub fn restart(&mut self) {
        // SAFETY: live handle.
        unsafe { bsxx_mpeg_rewind(self.h.raw) };
        self.ended = false;
        self.shown = false;
        self.rgba.fill(0);
    }
}

/// The sound side: interleaved stereo `i16` at the asked rate.
pub struct Audio {
    h: Handle,
    src_rate: u32,
    rate: u32,
    /// Position in the input, in frames, counted from the kept `last`.
    pos: f64,
    last: [f32; 2],
}

impl Audio {
    /// The output rate.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The next block (one MP2 frame, 1152 input frames, resampled), or
    /// `None` at the end. The samples are interleaved left, right.
    pub fn next_block(&mut self) -> Option<Vec<i16>> {
        let mut buf = [0.0f32; 1152 * 2];
        // SAFETY: the shim writes at most 1152 pairs.
        let n = unsafe { bsxx_mpeg_audio_next(self.h.raw, buf.as_mut_ptr()) };
        if n <= 0 {
            return None;
        }
        let n = (n as usize).min(1152);
        let to_i16 = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        if self.src_rate == self.rate {
            return Some(buf[..n * 2].iter().map(|&v| to_i16(v)).collect());
        }
        let ratio = f64::from(self.src_rate) / f64::from(self.rate);
        let mut out = Vec::with_capacity((n as f64 / ratio) as usize * 2 + 4);
        // The input is `last`, then the block: index 0 is `last`.
        let at = |j: usize, c: usize| {
            if j == 0 {
                self.last[c]
            } else {
                buf[(j - 1) * 2 + c]
            }
        };
        let mut pos = self.pos;
        while pos < n as f64 {
            let i = pos as usize;
            let f = (pos - i as f64) as f32;
            for c in 0..2 {
                let (a, b) = (at(i, c), at(i + 1, c));
                out.push(to_i16(a + (b - a) * f));
            }
            pos += ratio;
        }
        self.pos = pos - n as f64;
        self.last = [buf[(n - 1) * 2], buf[(n - 1) * 2 + 1]];
        Some(out)
    }

    /// Back to the first sample.
    pub fn restart(&mut self) {
        // SAFETY: live handle.
        unsafe { bsxx_mpeg_rewind(self.h.raw) };
        self.pos = 0.0;
        self.last = [0.0; 2];
    }
}

#[cfg(test)]
mod tests;
