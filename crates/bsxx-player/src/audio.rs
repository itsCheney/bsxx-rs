//! Live sound output. The session mixes at the game's rate on its own
//! clock and the player hands that audio to the device through a queue.
//! Without the `audio` feature, or without a device, nothing is played.

/// The rate the session's mixer runs at.
pub const RATE: u32 = 44100;

#[cfg(feature = "audio")]
mod imp {
    use super::RATE;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{SampleFormat, SizedSample};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    /// At most this many stereo frames wait in the queue (one second).
    const MAX_FRAMES: usize = RATE as usize;

    type Queue = Arc<Mutex<VecDeque<i16>>>;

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
            let queue: Queue = Arc::default();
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
            let Ok(mut q) = self.queue.lock() else { return };
            q.extend(samples);
            let max = MAX_FRAMES * 2;
            if q.len() > max {
                let drop = q.len() - max;
                q.drain(..drop);
            }
        }
    }

    fn build<T: SizedSample + cpal::FromSample<f32>>(
        device: &cpal::Device,
        cfg: &cpal::StreamConfig,
        queue: &Queue,
    ) -> Result<cpal::Stream, cpal::BuildStreamError> {
        let channels = usize::from(cfg.channels).max(1);
        let step = f64::from(RATE) / f64::from(cfg.sample_rate.0);
        let queue = Arc::clone(queue);
        // Position between two queued frames, for the rate conversion.
        let mut pos = 0.0f64;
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
                    let (l, r) = if q.len() >= 4 {
                        let f = pos as f32;
                        let g = |i: usize| f32::from(q[i]) / 32768.0;
                        let l = g(0) + (g(2) - g(0)) * f;
                        let r = g(1) + (g(3) - g(1)) * f;
                        pos += step;
                        let whole = pos.floor() as usize;
                        pos -= whole as f64;
                        let n = (whole * 2).min(q.len());
                        q.drain(..n);
                        (l, r)
                    } else {
                        (0.0, 0.0)
                    };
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
