//! What the script's sound opcodes do, on top of the mixer.
//!
//! The doc comments say what the original engine does. What was not read
//! is listed in `docs/guesses.md`.
//!
//! Every method adds one short line to a log (`take_log` drains it), so a
//! trace can show what the sound side did.

use std::collections::HashMap;

use crate::files::{Class, SoundFiles};
use crate::mixer::{Group, Mixer, TrackInfo};
use crate::volume::Volumes;

/// What a save file keeps of the sound: the current BGM, the looping SEs
/// and the looping voices. The original stores string indices; mapping them
/// to names is up to the save code.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SoundState {
    /// The name the script gave to 0x2C (with a leading `*` if any).
    pub bgm: Option<String>,
    pub loop_se: Vec<String>,
    /// Name and the engine's second value.
    pub loop_voices: Vec<(String, i32)>,
}

/// The sound of a running game.
pub struct Sound {
    mixer: Mixer,
    files: Box<dyn SoundFiles>,
    volumes: Volumes,
    /// The engine alternates between two BGM tracks.
    bgm: [Option<u64>; 2],
    bgm_active: usize,
    bgm_name: Option<String>,
    /// The BGM selector's name table (mode 0 name to mode 1 name).
    bgm_map: HashMap<String, String>,
    bgm_alt: bool,
    loop_se: Vec<String>,
    loop_voices: Vec<(String, i32)>,
    /// Pan of the voices by name prefix, -1 left to 1 right.
    voice_pans: HashMap<i32, f32>,
    log: Vec<String>,
}

impl Sound {
    /// Sound for the given files, mixed at `rate` Hz stereo.
    pub fn new(files: Box<dyn SoundFiles>, rate: u32) -> Sound {
        Sound {
            mixer: Mixer::new(rate),
            files,
            volumes: Volumes::default(),
            bgm: [None, None],
            bgm_active: 0,
            bgm_name: None,
            bgm_map: HashMap::new(),
            bgm_alt: false,
            loop_se: Vec::new(),
            loop_voices: Vec::new(),
            voice_pans: HashMap::new(),
            log: Vec::new(),
        }
    }

    fn note(&mut self, line: String) {
        self.log.push(line);
    }

    /// Takes the log lines so far.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    pub fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    pub fn volumes(&self) -> &Volumes {
        &self.volumes
    }

    /// Replaces the volumes. Every running track takes its new base (a
    /// track in the middle of a fade only stores it). The BGM keeps the
    /// duck while a voice plays.
    pub fn set_volumes(&mut self, v: Volumes) {
        self.volumes = v;
        self.mixer.set_master(self.volumes.master());
        self.refresh_bases();
        self.note("set_volumes".to_string());
    }

    /// Voices duck the BGM: while any message voice or looping voice plays,
    /// the BGM is multiplied by `attenuated bgm`. It is a step, no
    /// smoothing. Read: the check has no speaker filter.
    fn ducked(&self) -> bool {
        self.mixer.has_group(Group::Voice) || self.mixer.has_group(Group::Bgv)
    }

    fn refresh_bases(&mut self) {
        let ducked = self.ducked();
        let v = self.volumes.clone();
        self.mixer.retarget(|g, s| v.factor(g, s, ducked));
    }

    fn start(
        &mut self,
        class: Class,
        group: Group,
        name: &str,
        speaker: Option<usize>,
        loops: i32,
        fade_ms: u32,
    ) -> Option<u64> {
        let Some(data) = self.files.find(class, name) else {
            self.note(format!("missing {} {name}", class.prefix()));
            return None;
        };
        let base = self.volumes.factor(group, speaker, self.ducked());
        match self
            .mixer
            .play(group, name, speaker, data, loops, base, fade_ms)
        {
            Ok(id) => {
                if matches!(group, Group::Voice | Group::Bgv) {
                    if let Some(&pan) = self.voice_pans.get(&Self::voice_prefix(name)) {
                        self.mixer.set_pan(id, pan);
                    }
                }
                Some(id)
            }
            Err(e) => {
                self.note(format!("error {} {name}: {e}", class.prefix()));
                None
            }
        }
    }

    /// 0x2C. Plays a BGM, crossfading from the current one.
    ///
    /// `fade` is in tenths of a second; 0 and 1 mean no fade. The name is
    /// remembered first, even if the file turns out to be missing (the save
    /// file records it). A leading `*` is dropped and means play once;
    /// otherwise the BGM loops forever. The same BGM already playing is left
    /// alone. A missing file only logs and the old BGM keeps playing. With a
    /// fade, the old track fades out while the new one fades in; without,
    /// the old one stops at once.
    ///
    /// With the BGM selector on, the name (after a leading `*`) is looked up
    /// in the selector table first and the mapped name plays instead; a
    /// name without an entry plays unchanged. The requested name is what
    /// is remembered. (Read)
    pub fn bgm_play(&mut self, fade: i32, name: &str) {
        self.bgm_name = Some(name.to_string());
        let mapped = self.selected(name);
        self.play_bgm_file(fade, &mapped);
    }

    /// Plays a BGM by its real name, past the selector: the title screen's
    /// and the BGM room's own plays do not go through it. (Read)
    pub fn bgm_play_direct(&mut self, fade: i32, name: &str) {
        self.bgm_name = Some(name.to_string());
        self.play_bgm_file(fade, name);
    }

    /// The name the selector plays for a requested one (with its `*`).
    fn selected(&mut self, name: &str) -> String {
        if !self.bgm_alt {
            return name.to_string();
        }
        let (star, bare) = match name.strip_prefix('*') {
            Some(rest) => ("*", rest),
            None => ("", name),
        };
        match self.bgm_map.get(bare).cloned() {
            Some(to) => {
                self.note(format!("BGMSelector : {bare} -> {to}"));
                format!("{star}{to}")
            }
            None => name.to_string(),
        }
    }

    /// Replaces the selector table.
    pub fn set_bgm_map(&mut self, map: HashMap<String, String>) {
        self.bgm_map = map;
    }

    /// Turns the selector on or off. A change plays the current BGM again
    /// at once, by its requested name through the selector. (Read)
    pub fn set_bgm_selector(&mut self, on: bool) {
        if self.bgm_alt == on {
            return;
        }
        self.bgm_alt = on;
        if let Some(n) = self.bgm_name.clone() {
            self.bgm_play(0, &n);
        }
    }

    fn play_bgm_file(&mut self, fade: i32, name: &str) {
        self.note(format!("bgm_play {name} fade {fade}"));
        let (file, loops) = match name.strip_prefix('*') {
            Some(rest) => (rest, 0),
            None => (name, -1),
        };
        if let Some(id) = self.bgm[self.bgm_active] {
            let same = self
                .mixer
                .tracks()
                .iter()
                .any(|t| t.id == id && !t.fading_out && t.name == file);
            if same {
                return;
            }
        }
        if self.files.find(Class::Bgm, file).is_none() {
            self.note(format!("missing bgm {file}"));
            return;
        }
        let ms = (fade.max(0) as u32).saturating_mul(100);
        let old = self.bgm[self.bgm_active];
        let other = 1 - self.bgm_active;
        // Read: the new track always goes into the other slot, whose stream
        // is opened anew, so whatever still sits there is cut.
        if let Some(id) = self.bgm[other].take() {
            self.mixer.stop(id);
        }
        if let Some(id) = old {
            if ms > 100 {
                self.mixer.fade_out(id, ms);
            } else {
                self.mixer.stop(id);
            }
        }
        self.bgm[other] = self.start(Class::Bgm, Group::Bgm, file, None, loops, ms);
        self.bgm_active = other;
    }

    /// 0x2D. Fades the BGM out and forgets its name. `fade` is in tenths of
    /// a second; 0 and 1 stop it at once. Harmless when nothing plays.
    pub fn bgm_stop(&mut self, fade: i32) {
        self.bgm_name = None;
        self.note(format!("bgm_stop fade {fade}"));
        if let Some(id) = self.bgm[self.bgm_active] {
            self.mixer
                .fade_out(id, (fade.max(0) as u32).saturating_mul(100));
        }
    }

    /// 0x2E. Starts a looping sound effect (group `bgs`) unless one of that
    /// name is already registered. The name is registered before the file is
    /// tried, so a missing file still counts. No fade.
    pub fn loop_se_start(&mut self, name: &str) {
        if self.loop_se.iter().any(|n| n == name) {
            self.note(format!("loop_se_start {name} again"));
            return;
        }
        self.loop_se.push(name.to_string());
        self.note(format!("loop_se_start {name}"));
        self.start(Class::Se, Group::Bgs, name, None, -1, 0);
    }

    /// 0x2F. `None` (any negative argument) stops every looping effect and
    /// clears the set; a name removes it and stops the tracks of that name.
    pub fn loop_se_stop(&mut self, name: Option<&str>) {
        match name {
            None => {
                self.loop_se.clear();
                self.mixer.stop_group(Group::Bgs);
                self.note("loop_se_stop all".to_string());
            }
            Some(n) => {
                self.loop_se.retain(|x| x != n);
                self.mixer.stop_named(Group::Se, n);
                self.mixer.stop_named(Group::Bgs, n);
                self.note(format!("loop_se_stop {n}"));
            }
        }
    }

    /// 0x32. Plays a sound effect. `repeat` is the loop counter: 0 plays
    /// once, above 0 repeats that many more times, below 0 loops forever.
    /// A negative counter puts the sound in the looping group (`bgs`),
    /// otherwise in `se`. Several effects play at once; none stops another.
    ///
    /// The engine skips this opcode (and 0x3E) while messages are being
    /// skipped; that check belongs to the caller.
    pub fn sound_play(&mut self, name: &str, repeat: i32) {
        self.note(format!("sound_play {name} {repeat}"));
        let group = if repeat >= 0 { Group::Se } else { Group::Bgs };
        self.start(Class::Se, group, name, None, repeat, 0);
    }

    /// The first two UTF-16 units of a voice name packed as the first unit
    /// plus the second shifted left by 16: the engine's key for a looping
    /// voice.
    pub fn voice_prefix(name: &str) -> i32 {
        let mut u = name.encode_utf16();
        let a = u.next().unwrap_or(0) as i32;
        let b = u.next().unwrap_or(0) as i32;
        a | b << 16
    }

    /// 0x30. Starts a looping background voice (kind `bgv`, loops forever).
    /// `extra` is the key the engine files the voice under: the first two
    /// UTF-16 units of the name packed (see `voice_prefix`; Read: the map of
    /// looping voices is keyed by that prefix and holds the name's string
    /// index, and a save keeps both). Read: a voice with a prefix that is in
    /// the map takes over that entry's track (the voice manager keeps one
    /// looping track for each prefix and loads the new file into it), so the
    /// running voice of that prefix stops and the new one starts from the
    /// beginning, whatever its name. Unlike 0x32 there is no skip check.
    pub fn loop_voice_start(&mut self, name: &str, extra: i32, speaker: Option<usize>) {
        let key = Self::voice_prefix(name);
        let old: Vec<String> = self
            .loop_voices
            .iter()
            .filter(|(n, _)| Self::voice_prefix(n) == key)
            .map(|(n, _)| n.clone())
            .collect();
        for n in &old {
            self.mixer.stop_named(Group::Bgv, n);
        }
        match self
            .loop_voices
            .iter_mut()
            .find(|(n, _)| Self::voice_prefix(n) == key)
        {
            Some(entry) => *entry = (name.to_string(), extra),
            None => self.loop_voices.push((name.to_string(), extra)),
        }
        self.note(format!("loop_voice_start {name} {extra}"));
        self.mixer.stop_named(Group::Bgv, name);
        self.start(Class::Voice, Group::Bgv, name, speaker, -1, 0);
    }

    /// 0x31. `None` (any negative argument) stops all looping voices and
    /// clears the map; a name stops that one.
    pub fn loop_voice_stop(&mut self, name: Option<&str>) {
        match name {
            None => {
                self.mixer.stop_group(Group::Bgv);
                self.loop_voices.clear();
                self.note("loop_voice_stop all".to_string());
            }
            Some(n) => {
                // Read: the entry is found by the prefix of the name.
                let key = Self::voice_prefix(n);
                let gone: Vec<String> = self
                    .loop_voices
                    .iter()
                    .filter(|(x, _)| Self::voice_prefix(x) == key)
                    .map(|(x, _)| x.clone())
                    .collect();
                for x in &gone {
                    self.mixer.stop_named(Group::Bgv, x);
                }
                self.mixer.stop_named(Group::Bgv, n);
                self.loop_voices
                    .retain(|(x, _)| Self::voice_prefix(x) != key);
                self.note(format!("loop_voice_stop {n}"));
            }
        }
    }

    /// Pans the message voices and looping voices whose names start with a
    /// prefix, those that play now and later ones.
    pub fn set_voice_pan(&mut self, prefix: i32, pan: f32) {
        self.voice_pans.insert(prefix, pan);
        self.pan_playing(|p| (p == prefix).then_some(pan));
    }

    /// Puts all voices back in the middle.
    pub fn clear_voice_pans(&mut self) {
        self.voice_pans.clear();
        self.pan_playing(|_| Some(0.0));
    }

    fn pan_playing(&mut self, pan: impl Fn(i32) -> Option<f32>) {
        for t in self.mixer.tracks() {
            if matches!(t.group, Group::Voice | Group::Bgv) {
                if let Some(p) = pan(Self::voice_prefix(&t.name)) {
                    self.mixer.set_pan(t.id, p);
                }
            }
        }
    }

    /// The voice of a message (started by the message opcode 0x1D, not by a
    /// sound opcode). Plays once. Returns whether the file was found. The
    /// manager keeps one message track for each name prefix (Read), so a
    /// voice with the prefix of a playing one takes its place; other
    /// voices go on.
    pub fn voice_play(&mut self, name: &str, speaker: Option<usize>) -> bool {
        self.note(format!("voice_play {name}"));
        let key = Self::voice_prefix(name);
        for t in self.mixer.tracks_in(Group::Voice) {
            if Self::voice_prefix(&t.name) == key {
                self.mixer.stop(t.id);
            }
        }
        self.start(Class::Voice, Group::Voice, name, speaker, 0, 0)
            .is_some()
    }

    /// The length of a voice file in milliseconds (cut), from the last
    /// page of the file. Auto mode waits this long after a message.
    pub fn voice_length_ms(&self, name: &str) -> Option<u32> {
        let data = self.files.find(Class::Voice, name)?;
        let secs = crate::decode::duration_secs(&data)?;
        Some((secs * 1000.0) as u32)
    }

    /// The length of a sound effect in milliseconds as the extra window's
    /// gauge takes it when its `play time` is 0: the last page's granule
    /// position over the rate, held as a single float, times 1000, cut down.
    pub fn se_length_ms(&self, name: &str) -> Option<u32> {
        let data = self.files.find(Class::Se, name)?;
        let (granule, rate) = crate::decode::last_granule_and_rate(&data)?;
        let secs = (granule as f64 / rate as f64) as f32;
        Some((f64::from(secs) * 1000.0).floor() as u32)
    }

    /// 0x3E. Only logged. The engine asks the voice manager for a message
    /// voice with a placeholder name (`NN_99999_999`); what that does is not
    /// read yet. Skipped by the engine while skipping messages.
    pub fn preload_voice(&mut self, name: &str) {
        self.note(format!("preload_voice {name}"));
    }

    /// Whether a message voice plays now.
    pub fn voices_playing(&self) -> bool {
        self.mixer.has_group(Group::Voice)
    }

    /// Stops every message voice (skip, auto and message end paths).
    pub fn stop_voices(&mut self) {
        self.mixer.stop_group(Group::Voice);
        self.note("stop_voices".to_string());
    }

    /// Stops the one-shot sound effects (the `se` group).
    pub fn stop_se(&mut self) {
        self.mixer.stop_group(Group::Se);
        self.note("stop_se".to_string());
    }

    /// Stops everything and forgets the BGM name and the looping sets: a
    /// scene reset or a return to the title.
    pub fn reset(&mut self) {
        self.mixer.stop_all();
        self.bgm = [None, None];
        self.bgm_active = 0;
        self.bgm_name = None;
        self.loop_se.clear();
        self.loop_voices.clear();
        self.note("reset".to_string());
    }

    /// What a save file keeps.
    pub fn state(&self) -> SoundState {
        SoundState {
            bgm: self.bgm_name.clone(),
            loop_se: self.loop_se.clone(),
            loop_voices: self.loop_voices.clone(),
        }
    }

    /// Loads a saved state: reset, then the BGM without fade, then each
    /// looping effect, then each looping voice.
    pub fn restore(&mut self, state: &SoundState) {
        self.reset();
        if let Some(n) = &state.bgm {
            self.bgm_play(0, n);
        }
        for n in &state.loop_se {
            self.loop_se_start(n);
        }
        for (n, extra) in &state.loop_voices {
            self.loop_voice_start(n, *extra, None);
        }
    }

    /// The BGM name as the script last set it.
    pub fn bgm_name(&self) -> Option<&str> {
        self.bgm_name.as_deref()
    }

    /// Group and name of every running track, in start order.
    pub fn playing(&self) -> Vec<(Group, String)> {
        self.mixer
            .tracks()
            .into_iter()
            .map(|t| (t.group, t.name))
            .collect()
    }

    /// Running tracks with their amplitudes.
    pub fn tracks(&self) -> Vec<TrackInfo> {
        self.mixer.tracks()
    }

    pub fn time_ms(&self) -> u64 {
        self.mixer.time_ms()
    }

    /// Mixes stereo frames into `out`. Volumes and ducking are refreshed
    /// every 10 ms of output, whatever the buffer size.
    pub fn render(&mut self, out: &mut [f32]) {
        let chunk = u64::from((self.mixer.rate() / 100).max(1));
        let total = out.len() / 2;
        let mut done = 0;
        while done < total {
            self.refresh_bases();
            let left = (chunk - self.mixer.frame() % chunk) as usize;
            let n = (total - done).min(left);
            self.mixer.render(&mut out[done * 2..(done + n) * 2]);
            done += n;
        }
        if let Some(rest) = out.get_mut(total * 2..) {
            rest.fill(0.0);
        }
    }

    /// Starts the sound of a movie (one track; a running one is cut). The
    /// source should already be at the mixer's rate.
    pub fn movie_play(&mut self, src: Box<dyn crate::decode::Source>) {
        self.movie_stop();
        let base = self.volumes.factor(Group::Movie, None, false);
        self.mixer
            .play_source(Group::Movie, "movie", None, src, 0, base, 0);
        self.note("movie_play".to_string());
    }

    /// Stops the sound of a movie.
    pub fn movie_stop(&mut self) {
        self.mixer.stop_group(Group::Movie);
    }

    /// Lets `ms` milliseconds pass, dropping the audio. For headless runs.
    pub fn advance_ms(&mut self, ms: u32) {
        let mut frames = u64::from(self.mixer.rate()) * u64::from(ms) / 1000;
        let mut scratch = vec![0.0f32; 2048];
        while frames > 0 {
            let n = frames.min(1024) as usize;
            self.render(&mut scratch[..n * 2]);
            frames -= n as u64;
        }
    }
}
