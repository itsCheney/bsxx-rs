//! The software mixer: tracks, loops, resampling and fades.
//!
//! Output is interleaved stereo `f32` at the mixer's rate. Time only moves
//! when [`Mixer::render`] runs, and all arithmetic happens in a fixed order,
//! so two runs with the same calls give the same bits.
//!
//! Volume follows the engine: a track's amplitude is its gain
//! (master times factor) pushed through the decibel mapping of
//! [`crate::volume`]. A fade is not smooth: the engine's fade thread wakes
//! every 100 ms and sets the volume from the elapsed time, so the amplitude
//! is constant between steps and linear in amplitude over the whole fade.

use crate::decode::{Decoder, Result, Source};
use crate::volume::quantize;
use std::sync::Arc;

/// The volume group a track belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Bgm,
    /// One-shot sound effects.
    Se,
    /// Looping sound effects (the engine's `bgs` group).
    Bgs,
    /// Message voices.
    Voice,
    /// Looping background voices.
    Bgv,
    /// The sound of a movie.
    Movie,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FadeKind {
    In,
    Out,
}

#[derive(Clone, Copy, Debug)]
struct Fade {
    kind: FadeKind,
    total_ms: u32,
    start_frame: u64,
}

/// A fade of this length or shorter is no fade at all.
const FADE_STEP_MS: u32 = 100;
const ONE: u64 = 1 << 32;

struct Track {
    id: u64,
    group: Group,
    name: String,
    speaker: Option<usize>,
    src: Box<dyn Source>,
    channels: usize,
    /// Source frames per output frame, 32.32.
    step: u64,
    /// 0 = end at the end, above 0 = restart that many times, below 0 = forever.
    loops: i32,
    /// Group, speaker and duck factor, without the master.
    base: f32,
    fade: Option<Fade>,
    amp: f32,
    finished: bool,
    buf: Vec<i16>,
    pos: usize,
    ended: bool,
    /// The two source frames being interpolated, and the fraction between.
    a: [f32; 2],
    b: [f32; 2],
    phase: u64,
    /// How many frames past the end of the source have been shifted in.
    pad: u8,
}

impl Track {
    /// The next source frame, restarting at the end when loops allow.
    fn next_frame(&mut self) -> Option<[f32; 2]> {
        let ch = self.channels;
        while self.pos + ch > self.buf.len() {
            if !self.refill() {
                return None;
            }
        }
        let l = f32::from(self.buf[self.pos]) / 32768.0;
        let r = if ch >= 2 {
            f32::from(self.buf[self.pos + 1]) / 32768.0
        } else {
            l
        };
        self.pos += ch;
        Some([l, r])
    }

    /// Loads the next non-empty block. A decode error counts as the end.
    fn refill(&mut self) -> bool {
        if self.ended {
            return false;
        }
        let mut restarted = false;
        loop {
            match self.src.next_block() {
                Ok(Some(block)) if block.is_empty() => continue,
                Ok(Some(block)) => {
                    self.buf = block;
                    self.pos = 0;
                    return true;
                }
                Ok(None) if self.loops != 0 && !restarted => {
                    if self.loops > 0 {
                        self.loops -= 1;
                    }
                    restarted = true;
                    if self.src.restart().is_err() {
                        break;
                    }
                }
                _ => break,
            }
        }
        self.ended = true;
        false
    }

    fn shift(&mut self) {
        self.a = self.b;
        match self.next_frame() {
            Some(f) => self.b = f,
            None => {
                // Hold the last frame; once it is the current one we are done.
                self.pad = self.pad.saturating_add(1);
                self.b = self.a;
            }
        }
    }

    fn prime(&mut self) {
        match self.next_frame() {
            Some(f) => {
                self.a = f;
                self.b = f;
                self.shift_in_second();
            }
            None => self.pad = 2,
        }
    }

    fn shift_in_second(&mut self) {
        match self.next_frame() {
            Some(f) => self.b = f,
            None => self.pad = 1,
        }
    }

    /// Adds `o.len() / 2` frames at amplitude `amp`.
    fn mix(&mut self, o: &mut [f32], amp: f32) {
        for frame in o.chunks_exact_mut(2) {
            if self.pad >= 2 {
                self.finished = true;
                return;
            }
            let frac = (self.phase & (ONE - 1)) as f32 / ONE as f32;
            let l = self.a[0] + (self.b[0] - self.a[0]) * frac;
            let r = self.a[1] + (self.b[1] - self.a[1]) * frac;
            frame[0] += l * amp;
            frame[1] += r * amp;
            self.phase = (self.phase & (ONE - 1)) + self.step;
            while self.phase >= ONE {
                self.phase -= ONE;
                self.shift();
            }
        }
    }

    /// Sets the amplitude for the fade step `frame` falls in.
    fn apply_fade(&mut self, frame: u64, step_frames: u64, master: f32) {
        let Some(f) = self.fade else { return };
        let k = (frame - f.start_frame) / step_frames;
        let t = k * u64::from(FADE_STEP_MS);
        let total = u64::from(f.total_ms);
        if t >= total {
            self.fade = None;
            match f.kind {
                FadeKind::In => self.amp = quantize(master * self.base),
                FadeKind::Out => {
                    self.amp = 0.0;
                    self.finished = true;
                }
            }
            return;
        }
        let ratio = t as f32 / total as f32;
        let factor = match f.kind {
            FadeKind::In => ratio,
            FadeKind::Out => 1.0 - ratio,
        };
        self.amp = quantize(master * self.base * factor);
    }

    fn refresh_amp(&mut self, master: f32) {
        if self.fade.is_none() {
            self.amp = quantize(master * self.base);
        }
    }
}

/// What the mixer reports about a track.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackInfo {
    pub id: u64,
    pub group: Group,
    pub name: String,
    pub speaker: Option<usize>,
    pub loops: i32,
    pub fading_out: bool,
    /// The amplitude the track is mixed at right now.
    pub amp: f32,
}

/// The mixer.
pub struct Mixer {
    rate: u32,
    frame: u64,
    master: f32,
    tracks: Vec<Track>,
    next_id: u64,
}

fn unit(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

impl Mixer {
    /// A mixer producing stereo at `rate` Hz.
    pub fn new(rate: u32) -> Mixer {
        Mixer {
            rate: rate.max(1),
            frame: 0,
            master: 1.0,
            tracks: Vec::new(),
            next_id: 1,
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames rendered so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Time rendered so far, in milliseconds.
    pub fn time_ms(&self) -> u64 {
        self.frame * 1000 / u64::from(self.rate)
    }

    /// Frames per fade step (100 ms).
    fn step_frames(&self) -> u64 {
        u64::from((self.rate / 10).max(1))
    }

    #[allow(clippy::too_many_arguments)]
    /// Starts an Ogg Vorbis track. `base` is the group, speaker and duck
    /// factor without the master. A fade-in of 100 ms or less is no fade.
    pub fn play(
        &mut self,
        group: Group,
        name: &str,
        speaker: Option<usize>,
        data: Arc<[u8]>,
        loops: i32,
        base: f32,
        fade_in_ms: u32,
    ) -> Result<u64> {
        let dec = Decoder::new(data)?;
        Ok(self.play_source(group, name, speaker, Box::new(dec), loops, base, fade_in_ms))
    }

    /// As [`Mixer::play`] for any [`Source`].
    #[allow(clippy::too_many_arguments)]
    pub fn play_source(
        &mut self,
        group: Group,
        name: &str,
        speaker: Option<usize>,
        src: Box<dyn Source>,
        loops: i32,
        base: f32,
        fade_in_ms: u32,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let base = unit(base);
        let step = (u64::from(src.rate()) << 32) / u64::from(self.rate);
        let mut t = Track {
            id,
            group,
            name: name.to_string(),
            speaker,
            channels: src.channels().max(1),
            src,
            step,
            loops,
            base,
            fade: None,
            amp: 0.0,
            finished: false,
            buf: Vec::new(),
            pos: 0,
            ended: false,
            a: [0.0; 2],
            b: [0.0; 2],
            phase: 0,
            pad: 0,
        };
        t.prime();
        if fade_in_ms > FADE_STEP_MS {
            t.fade = Some(Fade {
                kind: FadeKind::In,
                total_ms: fade_in_ms,
                start_frame: self.frame,
            });
            t.apply_fade(self.frame, self.step_frames(), self.master);
        } else {
            t.amp = quantize(self.master * base);
        }
        self.tracks.push(t);
        id
    }

    /// Stops a track at once.
    pub fn stop(&mut self, id: u64) {
        self.tracks.retain(|t| t.id != id);
    }

    /// Stops every track of a group.
    pub fn stop_group(&mut self, group: Group) {
        self.tracks.retain(|t| t.group != group);
    }

    /// Stops the tracks of a group with exactly this name.
    pub fn stop_named(&mut self, group: Group, name: &str) {
        self.tracks
            .retain(|t| !(t.group == group && t.name == name));
    }

    pub fn stop_all(&mut self) {
        self.tracks.clear();
    }

    /// Fades a track out and stops it at the end; 100 ms or less stops it now.
    pub fn fade_out(&mut self, id: u64, ms: u32) {
        if ms <= FADE_STEP_MS {
            self.stop(id);
            return;
        }
        let (frame, step, master) = (self.frame, self.step_frames(), self.master);
        if let Some(t) = self.tracks.iter_mut().find(|t| t.id == id) {
            t.fade = Some(Fade {
                kind: FadeKind::Out,
                total_ms: ms,
                start_frame: frame,
            });
            t.apply_fade(frame, step, master);
        }
    }

    /// Sets a track's base factor. While a fade runs only the stored base
    /// changes; the next fade step uses it.
    pub fn set_base(&mut self, id: u64, base: f32) {
        let master = self.master;
        if let Some(t) = self.tracks.iter_mut().find(|t| t.id == id) {
            t.base = unit(base);
            t.refresh_amp(master);
        }
    }

    /// Sets every track's base from its group and speaker.
    pub fn retarget(&mut self, f: impl Fn(Group, Option<usize>) -> f32) {
        let master = self.master;
        for t in &mut self.tracks {
            t.base = unit(f(t.group, t.speaker));
            t.refresh_amp(master);
        }
    }

    /// Sets the master factor (clamped to 0 to 1) for every track.
    pub fn set_master(&mut self, master: f32) {
        self.master = unit(master);
        let master = self.master;
        for t in &mut self.tracks {
            t.refresh_amp(master);
        }
    }

    pub fn master(&self) -> f32 {
        self.master
    }

    /// True while the track exists (a fading-out track still counts).
    pub fn is_playing(&self, id: u64) -> bool {
        self.tracks.iter().any(|t| t.id == id)
    }

    pub fn is_fading_out(&self, id: u64) -> bool {
        self.tracks
            .iter()
            .any(|t| t.id == id && matches!(t.fade, Some(f) if f.kind == FadeKind::Out))
    }

    /// True when any track of the group exists.
    pub fn has_group(&self, group: Group) -> bool {
        self.tracks.iter().any(|t| t.group == group)
    }

    pub fn amp(&self, id: u64) -> Option<f32> {
        self.tracks.iter().find(|t| t.id == id).map(|t| t.amp)
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    /// All tracks in the order they were started.
    pub fn tracks(&self) -> Vec<TrackInfo> {
        self.tracks
            .iter()
            .map(|t| TrackInfo {
                id: t.id,
                group: t.group,
                name: t.name.clone(),
                speaker: t.speaker,
                loops: t.loops,
                fading_out: matches!(t.fade, Some(f) if f.kind == FadeKind::Out),
                amp: t.amp,
            })
            .collect()
    }

    /// Tracks of one group.
    pub fn tracks_in(&self, group: Group) -> Vec<TrackInfo> {
        let mut v = self.tracks();
        v.retain(|t| t.group == group);
        v
    }

    /// Mixes `out.len() / 2` stereo frames (a trailing odd sample is left
    /// silent) and advances time. Tracks that ran dry are removed at the end.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let total = (out.len() / 2) as u64;
        let step = self.step_frames();
        let mut done = 0u64;
        while done < total {
            let (frame, master) = (self.frame, self.master);
            let mut seg = total - done;
            for t in &mut self.tracks {
                t.apply_fade(frame, step, master);
                if t.finished {
                    continue;
                }
                if let Some(f) = t.fade {
                    let k = (frame - f.start_frame) / step;
                    seg = seg.min(f.start_frame + (k + 1) * step - frame);
                }
            }
            let o = &mut out[done as usize * 2..(done + seg) as usize * 2];
            for t in &mut self.tracks {
                if !t.finished {
                    let amp = t.amp;
                    t.mix(o, amp);
                }
            }
            self.frame += seg;
            done += seg;
        }
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
        self.tracks.retain(|t| !t.finished);
    }
}
