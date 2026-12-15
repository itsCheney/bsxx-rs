//! Live sound output. The session mixes at the game's rate on its own
//! clock and the player hands that audio to the device through a queue.
//! Without the `audio` feature, or without a device, nothing is played.

/// The rate the session's mixer runs at.
pub const RATE: u32 = 44100;

/// Interleaved stereo samples waiting for the device, and the rules that keep
/// the output steady: output starts only once [`TARGET_MS`] is queued, goes
/// silent when the queue runs dry and waits for the target again, and what
/// is queued past [`MAX_MS`] is dropped (the oldest first).
#[cfg_attr(not(feature = "audio"), allow(dead_code))]
pub struct Pipe {
    q: std::collections::VecDeque<i16>,
    playing: bool,
    /// Source frames per device frame.
    step: f64,
    /// Position between two queued frames, for the rate conversion.
    pos: f64,
    /// Device frames since output started, for the short fade-in.
    since_start: u32,
}

/// Output starts when this much is queued.
pub const TARGET_MS: usize = 80;
/// The queue is cut to this much when it grows past it.
pub const MAX_MS: usize = 250;
/// Device frames of the fade-in after a start (about 5 ms).
const FADE_FRAMES: u32 = 256;

const fn samples_of(ms: usize) -> usize {
    RATE as usize * ms / 1000 * 2
}

#[cfg_attr(not(feature = "audio"), allow(dead_code))]
impl Pipe {
    pub fn new(device_rate: u32) -> Pipe {
        Pipe {
            q: Default::default(),
            playing: false,
            step: f64::from(RATE) / f64::from(device_rate.max(1)),
            pos: 0.0,
            since_start: 0,
        }
    }

    /// Adds interleaved stereo samples at [`RATE`].
    pub fn push(&mut self, samples: &[i16]) {
        self.q.extend(samples);
        let max = samples_of(MAX_MS);
        if self.q.len() > max {
            let drop = (self.q.len() - max) & !1;
            self.q.drain(..drop);
        }
    }

    /// Samples waiting.
    #[cfg(test)]
    pub fn queued(&self) -> usize {
        self.q.len()
    }

    /// Whether sound is coming out (false while waiting for the target).
    #[cfg(test)]
    pub fn playing(&self) -> bool {
        self.playing
    }

    /// The next device frame, left and right; silence while not playing.
    pub fn next_frame(&mut self) -> (f32, f32) {
        if !self.playing {
            if self.q.len() < samples_of(TARGET_MS) {
                return (0.0, 0.0);
            }
            self.playing = true;
            self.pos = 0.0;
            self.since_start = 0;
        }
        if self.q.len() < 4 {
            // Dry: go silent and wait for the target again.
            self.playing = false;
            self.q.clear();
            return (0.0, 0.0);
        }
        let f = self.pos as f32;
        let g = |i: usize| f32::from(self.q[i]) / 32768.0;
        let mut l = g(0) + (g(2) - g(0)) * f;
        let mut r = g(1) + (g(3) - g(1)) * f;
        if self.since_start < FADE_FRAMES {
            let k = self.since_start as f32 / FADE_FRAMES as f32;
            (l, r) = (l * k, r * k);
            self.since_start += 1;
        }
        self.pos += self.step;
        let whole = self.pos.floor() as usize;
        self.pos -= whole as f64;
        let n = (whole * 2).min(self.q.len());
        self.q.drain(..n);
        (l, r)
    }
}

#[cfg(feature = "audio")]
mod imp {
    use super::Pipe;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{SampleFormat, SizedSample};
    use std::sync::{Arc, Mutex};

    type Queue = Arc<Mutex<Pipe>>;

    pub struct Audio {
        queue: Queue,
        _stream: cpal::Stream,
    }

    impl Audio {
        /// Opens the default output device and starts its stream. The error
        /// says why there is no sound.
        pub fn start() -> Result<Audio, String> {
            let device = cpal::default_host()
                .default_output_device()
                .ok_or("no audio output device")?;
            let cfg = device.default_output_config().map_err(|e| e.to_string())?;
            let format = cfg.sample_format();
            let cfg: cpal::StreamConfig = cfg.into();
            let queue: Queue = Arc::new(Mutex::new(Pipe::new(cfg.sample_rate.0)));
            let stream = match format {
                SampleFormat::F32 => build::<f32>(&device, &cfg, &queue),
                SampleFormat::I16 => build::<i16>(&device, &cfg, &queue),
                SampleFormat::U16 => build::<u16>(&device, &cfg, &queue),
                other => return Err(format!("sample format {other:?} is not supported")),
            }
            .map_err(|e| e.to_string())?;
            stream.play().map_err(|e| e.to_string())?;
            Ok(Audio {
                queue,
                _stream: stream,
            })
        }

        /// Adds interleaved stereo samples at [`RATE`].
        pub fn push(&self, samples: &[i16]) {
            if samples.is_empty() {
                return;
            }
            if let Ok(mut q) = self.queue.lock() {
                q.push(samples);
            }
        }
    }

    fn build<T: SizedSample + cpal::FromSample<f32>>(
        device: &cpal::Device,
        cfg: &cpal::StreamConfig,
        queue: &Queue,
    ) -> Result<cpal::Stream, cpal::BuildStreamError> {
        let channels = usize::from(cfg.channels).max(1);
        let queue = Arc::clone(queue);
        device.build_output_stream(
            cfg,
            move |out: &mut [T], _| {
                let mut q = match queue.lock() {
                    Ok(q) => q,
                    Err(_) => {
                        out.fill(T::from_sample(0.0));
                        return;
                    }
                };
                for frame in out.chunks_mut(channels) {
                    let (l, r) = q.next_frame();
                    for (i, s) in frame.iter_mut().enumerate() {
                        let v = match (channels, i) {
                            (1, _) => (l + r) / 2.0,
                            (_, 0) => l,
                            (_, 1) => r,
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

    fn ms(n: usize, v: i16) -> Vec<i16> {
        vec![v; samples_of(n)]
    }

    #[test]
    fn silent_until_the_target_is_queued() {
        let mut p = Pipe::new(RATE);
        p.push(&ms(TARGET_MS - 10, 1000));
        assert_eq!(p.next_frame(), (0.0, 0.0));
        assert!(!p.playing());
        p.push(&ms(10, 1000));
        // Fades in, then plays the level.
        let _ = p.next_frame();
        assert!(p.playing());
        for _ in 0..FADE_FRAMES + 2 {
            p.next_frame();
        }
        let (l, r) = p.next_frame();
        assert!((l - 1000.0 / 32768.0).abs() < 1e-6 && l == r);
    }

    #[test]
    fn dry_queue_goes_silent_and_waits_for_the_target_again() {
        let mut p = Pipe::new(RATE);
        p.push(&ms(TARGET_MS, 500));
        let frames = RATE as usize * TARGET_MS / 1000;
        for _ in 0..frames {
            p.next_frame();
        }
        // Nearly dry: silence, and a small top-up does not restart it.
        assert_eq!(p.next_frame(), (0.0, 0.0));
        assert!(!p.playing());
        p.push(&ms(20, 500));
        assert_eq!(p.next_frame(), (0.0, 0.0));
        p.push(&ms(TARGET_MS, 500));
        p.next_frame();
        assert!(p.playing());
    }

    #[test]
    fn excess_is_dropped_from_the_front() {
        let mut p = Pipe::new(RATE);
        p.push(&ms(200, 1));
        p.push(&ms(200, 2));
        assert_eq!(p.queued(), samples_of(MAX_MS));
        // The newest audio is what remains.
        assert_eq!(*p.q.back().unwrap(), 2);
        assert_eq!(*p.q.front().unwrap(), 1);
        assert_eq!(p.queued() % 2, 0);
    }

    #[test]
    fn rate_conversion_consumes_at_the_rate_ratio() {
        // 22050 Hz device: one device frame uses two source frames.
        let mut p = Pipe::new(RATE * 2);
        p.push(&ms(TARGET_MS, 100));
        let before = p.queued();
        p.next_frame();
        p.next_frame();
        assert_eq!(before - p.queued(), 2);
    }
}
