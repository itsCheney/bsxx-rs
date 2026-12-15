//! Volumes and the mapping from a linear factor to DirectSound units.

use crate::mixer::Group;

/// Turns a linear gain into DirectSound attenuation, in hundredths of a dB.
///
/// Zero (or less) is full silence, -10000. Anything else is
/// `2000 * log10(gain)` cut toward zero and kept within -10000 to 0. The
/// engine feeds every track volume through this, so the sound is quantized
/// the same way here. (Read)
pub fn to_db100(gain: f32) -> i32 {
    if gain.is_nan() || gain <= 0.0 {
        return -10000;
    }
    // Double precision, so exact powers of ten land on whole numbers.
    let v = 2000.0 * f64::from(gain).log10();
    (v as i32).clamp(-10000, 0)
}

/// The amplitude factor behind an attenuation in hundredths of a dB.
pub fn db100_to_amp(db: i32) -> f32 {
    if db <= -10000 {
        return 0.0;
    }
    10f64.powf(f64::from(db.min(0)) / 2000.0) as f32
}

/// The amplitude a track really plays at for a requested linear gain.
pub fn quantize(gain: f32) -> f32 {
    db100_to_amp(to_db100(gain))
}

/// The volume settings of the game.
///
/// The config keys are those of the `default volume` section of
/// `bsxx.cfg`: `bgm`, `attenuated bgm`, `se`, `bgs`, `voice` and `bgv`. The
/// value scale in the cfg is not read yet, so parsing it is left to the cfg
/// reader; here every value is a linear factor from 0 to 1 and is clamped
/// when applied.
///
/// The speaker tables hold one factor per speaker (the `voiceNN` entries of
/// the config screen); a speaker without an entry counts as 1.0.
#[derive(Debug, Clone, PartialEq)]
pub struct Volumes {
    pub master: f32,
    pub bgm: f32,
    /// What the BGM is multiplied by while a voice plays.
    pub attenuated_bgm: f32,
    pub se: f32,
    pub bgs: f32,
    pub voice: f32,
    pub bgv: f32,
    /// The movie volume (the factor of the config screen's movie slider).
    pub movie: f32,
    pub speaker_voice: Vec<f32>,
    pub speaker_bgv: Vec<f32>,
}

impl Default for Volumes {
    fn default() -> Self {
        Volumes {
            master: 1.0,
            bgm: 1.0,
            attenuated_bgm: 1.0,
            se: 1.0,
            bgs: 1.0,
            voice: 1.0,
            bgv: 1.0,
            movie: 1.0,
            speaker_voice: Vec::new(),
            speaker_bgv: Vec::new(),
        }
    }
}

fn unit(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

impl Volumes {
    /// The master factor, clamped.
    pub fn master(&self) -> f32 {
        unit(self.master)
    }

    /// A track's factor before the master: group times speaker, and for the
    /// BGM the duck factor while `ducked`.
    pub fn factor(&self, group: Group, speaker: Option<usize>, ducked: bool) -> f32 {
        let per = |table: &[f32]| speaker.and_then(|s| table.get(s)).map_or(1.0, |v| unit(*v));
        match group {
            Group::Bgm if ducked => unit(self.bgm) * unit(self.attenuated_bgm),
            Group::Bgm => unit(self.bgm),
            Group::Se => unit(self.se),
            Group::Bgs => unit(self.bgs),
            Group::Voice => unit(self.voice) * per(&self.speaker_voice),
            Group::Bgv => unit(self.bgv) * per(&self.speaker_bgv),
            Group::Movie => unit(self.movie),
        }
    }
}
