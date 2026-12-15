//! Live sound output. The session mixes at the game's rate on its own
//! clock and the player hands that audio to the device through a buffer
//! that keeps a short lead (about 80 ms): the device only starts when the
//! lead is there, the rate follows the device's clock by a hair so the
//! lead stays, and a dry buffer fades out instead of cutting to silence.
//! Without the `audio` feature, or without a device, nothing is played.

#![cfg_attr(not(feature = "audio"), allow(dead_code))]

use std::collections::VecDeque;

/// The rate the session's mixer runs at.
pub const RATE: u32 = 44100;

/// The lead the buffer keeps, in milliseconds.
const TARGET_MS: u32 = 80;

/// A frame count above which the oldest audio is dropped (in targets).
const MAX_LEAD: usize = 4;

/// Frames a restart fades in over.
const FADE_FRAMES: f32 = 128.0;

/// Cubic (Catmull-Rom) value between `p1` and `p2` at `t`.
fn cubic(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    p1 + 0.5
        * t
        * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
}

/// Interleaved stereo audio at [`RATE`] in, frames at the device's rate
/// out.
pub struct Pipe {
    q: VecDeque<i16>,
    /// The frame before the head of the queue (for the cubic).
    prev: [f32; 2],
    pos: f64,
    /// Source frames per output frame.
    step: f64,
    target: usize,
    primed: bool,
    last: [f32; 2],
    fade: f32,
}

impl Pipe {
    pub fn new(out_rate: u32) -> Pipe {
        Pipe {
            q: VecDeque::new(),
            prev: [0.0; 2],
            pos: 0.0,
            step: f64::from(RATE) / f64::from(out_rate.max(1)),
            target: (RATE * TARGET_MS / 1000) as usize,
            primed: false,
            last: [0.0; 2],
            fade: 0.0,
        }
    }

    /// Frames waiting.
    pub fn frames(&self) -> usize {
        self.q.len() / 2
    }

    /// Adds interleaved stereo samples at [`RATE`].
    pub fn push(&mut self, samples: &[i16]) {
        self.q.extend(samples);
        let max = self.target * MAX_LEAD * 2;
        if self.q.len() > max {
            // Far too much waits (the producer ran ahead of the device):
            // drop the oldest down to twice the lead.
            let drop = self.q.len() - self.target * 2 * 2;
            self.q.drain(..drop & !1);
        }
    }

    fn at(&self, frame: usize) -> [f32; 2] {
        [
            f32::from(self.q[frame * 2]) / 32768.0,
            f32::from(self.q[frame * 2 + 1]) / 32768.0,
        ]
    }

    /// Fills `out` with `out.len()` stereo frames.
    pub fn pull(&mut self, out: &mut [[f32; 2]]) {
        for o in out.iter_mut() {
            if !self.primed {
                if self.frames() >= self.target {
                    self.primed = true;
                    self.fade = 0.0;
                } else {
                    *o = self.run_down();
                    continue;
                }
            }
            if self.frames() < 3 {
                // Ran dry: let the last value die away and wait for a new
                // lead.
                self.primed = false;
                *o = self.run_down();
                continue;
            }
            // Keep the lead: a buffer that is too full plays a touch faster,
            // one that is thin a touch slower (at most 0.5 %).
            let lead = (self.frames() as f64 - self.target as f64) / self.target as f64;
            let step = self.step * (1.0 + lead.clamp(-1.0, 1.0) * 0.005);
            let (a, b, c) = (self.at(0), self.at(1), self.at(2));
            let t = self.pos as f32;
            let mut v = [0.0f32; 2];
            for ch in 0..2 {
                v[ch] = if t == 0.0 {
                    a[ch]
                } else {
                    cubic(self.prev[ch], a[ch], b[ch], c[ch], t)
                };
            }
            if self.fade < FADE_FRAMES {
                let g = self.fade / FADE_FRAMES;
                v = [v[0] * g, v[1] * g];
                self.fade += 1.0;
            }
            self.pos += step;
            let whole = self.pos.floor() as usize;
            self.pos -= whole as f64;
            let n = whole.min(self.frames());
            if n > 0 {
                self.prev = self.at(n - 1);
                self.q.drain(..n * 2);
            }
            self.last = v;
            *o = v;
        }
    }

    /// One frame of the dry buffer: the last value, dying away.
    fn run_down(&mut self) -> [f32; 2] {
        self.last = [self.last[0] * 0.98, self.last[1] * 0.98];
        if self.last[0].abs() < 1e-5 && self.last[1].abs() < 1e-5 {
            self.last = [0.0; 2];
        }
        self.last
    }
}

#[cfg(feature = "audio")]
mod imp {
    use super::{Pipe, RATE};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{SampleFormat, SizedSample};
    use std::sync::{Arc, Mutex};

    type Shared = Arc<Mutex<Pipe>>;

    pub struct Audio {
        pipe: Shared,
        _stream: cpal::Stream,
    }

    impl Audio {
        /// Opens the default output device and starts its stream. The error
        /// says why there is no sound.
        pub fn start() -> Result<Audio, String> {
            let _ = RATE;
            let device = cpal::default_host()
                .default_output_device()
                .ok_or("no audio output device")?;
            let cfg = device.default_output_config().map_err(|e| e.to_string())?;
            let format = cfg.sample_format();
            let cfg: cpal::StreamConfig = cfg.into();
            let pipe: Shared = Arc::new(Mutex::new(Pipe::new(cfg.sample_rate.0)));
            let stream = match format {
                SampleFormat::F32 => build::<f32>(&device, &cfg, &pipe),
                SampleFormat::I16 => build::<i16>(&device, &cfg, &pipe),
                SampleFormat::U16 => build::<u16>(&device, &cfg, &pipe),
                other => return Err(format!("sample format {other:?} is not supported")),
            }
            .map_err(|e| e.to_string())?;
            stream.play().map_err(|e| e.to_string())?;
            Ok(Audio {
                pipe,
                _stream: stream,
            })
        }

        /// Adds interleaved stereo samples at [`RATE`].
        pub fn push(&self, samples: &[i16]) {
            if samples.is_empty() {
                return;
            }
            if let Ok(mut p) = self.pipe.lock() {
                p.push(samples);
            }
        }
    }

    fn build<T: SizedSample + cpal::FromSample<f32>>(
        device: &cpal::Device,
        cfg: &cpal::StreamConfig,
        pipe: &Shared,
    ) -> Result<cpal::Stream, cpal::BuildStreamError> {
        let channels = usize::from(cfg.channels).max(1);
        let pipe = Arc::clone(pipe);
        let mut frames: Vec<[f32; 2]> = Vec::new();
        device.build_output_stream(
            cfg,
            move |out: &mut [T], _| {
                let n = out.len() / channels;
                frames.resize(n, [0.0; 2]);
                match pipe.lock() {
                    Ok(mut p) => p.pull(&mut frames),
                    Err(_) => frames.fill([0.0; 2]),
                }
                for (frame, f) in out.chunks_mut(channels).zip(&frames) {
                    for (i, s) in frame.iter_mut().enumerate() {
                        let v = match (channels, i) {
                            (1, _) => (f[0] + f[1]) / 2.0,
                            (_, 0) => f[0],
                            (_, 1) => f[1],
                            _ => 0.0,
                        };
                        *s = T::from_sample(v);
                    }
                }
            },
            |e| eprintln!("audio stream error: {e}"),
            None,
        )
    }
}

#[cfg(not(feature = "audio"))]
mod imp {
    pub struct Audio;

    impl Audio {
        pub fn start() -> Result<Audio, String> {
            Err("built without the audio feature".into())
        }

        pub fn push(&self, _samples: &[i16]) {}
    }
}

pub use imp::Audio;

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(n: usize, from: usize) -> Vec<i16> {
        (from..from + n)
            .flat_map(|i| {
                let v = ((i as f32 * 0.05).sin() * 12000.0) as i16;
                [v, v]
            })
            .collect()
    }

    fn pull(p: &mut Pipe, n: usize) -> Vec<[f32; 2]> {
        let mut out = vec![[0.0; 2]; n];
        p.pull(&mut out);
        out
    }

    /// The largest step between neighbouring output values.
    fn jump(v: &[[f32; 2]]) -> f32 {
        v.windows(2)
            .map(|w| (w[1][0] - w[0][0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn waits_for_the_lead_then_plays_without_gaps() {
        let mut p = Pipe::new(48000);
        // Less than the lead: silence.
        p.push(&sine(1000, 0));
        assert!(pull(&mut p, 200).iter().all(|f| *f == [0.0; 2]));
        // Producer in small uneven pieces and a device taking 10 ms
        // chunks: after the start there is no silent stretch.
        let mut at = 1000;
        let mut all = Vec::new();
        for k in 0..100 {
            let n = 400 + (k % 5) * 20;
            p.push(&sine(n, at));
            at += n;
            all.extend(pull(&mut p, 480));
        }
        let start = all.iter().position(|f| f[0] != 0.0).unwrap();
        let run = &all[start + 200..];
        // The sine moves by at most 0.05 * 12000 / 32768 per frame; a click
        // or a gap would be far larger.
        assert!(jump(run) < 0.03, "{}", jump(run));
        let lead = p.frames();
        assert!(lead > 1500 && lead < 7000, "{lead}");
    }

    #[test]
    fn a_dry_buffer_dies_away_and_restarts_with_a_fade() {
        let mut p = Pipe::new(44100);
        p.push(&sine(8000, 0));
        let _ = pull(&mut p, 4000);
        // Drain the rest and some more.
        let tail = pull(&mut p, 6000);
        assert!(jump(&tail) < 0.03, "{}", jump(&tail));
        assert_eq!(*tail.last().unwrap(), [0.0; 2]);
        // New audio: silent until the lead is there, then a fade in.
        p.push(&sine(4000, 8000));
        let again = pull(&mut p, 300);
        assert!(again[0][0].abs() < 0.01);
        assert!(jump(&again) < 0.03);
    }

    #[test]
    fn a_producer_far_ahead_is_cut_back() {
        let mut p = Pipe::new(44100);
        p.push(&sine(40000, 0));
        assert!(p.frames() <= 44100 * 80 / 1000 * 2);
    }
}
