use crate::decode::{duration_secs, Decoder, Result, Source};
use crate::files::{Class, GameSounds, MemoryFiles, SoundFiles};
use crate::mixer::{Group, Mixer};
use crate::sound::{Sound, SoundState};
use crate::volume::{db100_to_amp, to_db100, Volumes};
use bsxx_format::bsa;
use bsxx_format::game::GameFiles;
use std::fs;
use std::sync::Arc;

const MONO: &[u8] = include_bytes!("../tests/data/tone-mono.ogg");
const STEREO: &[u8] = include_bytes!("../tests/data/tone-stereo.ogg");

fn arc(b: &[u8]) -> Arc<[u8]> {
    Arc::from(b)
}

/// A constant signal, to read amplitudes straight off the output.
struct Dc {
    rate: u32,
    value: i16,
    blocks: usize,
    sent: usize,
}

impl Dc {
    fn new(rate: u32, value: i16, blocks: usize) -> Dc {
        Dc {
            rate,
            value,
            blocks,
            sent: 0,
        }
    }
}

impl Source for Dc {
    fn channels(&self) -> usize {
        1
    }
    fn rate(&self) -> u32 {
        self.rate
    }
    fn next_block(&mut self) -> Result<Option<Vec<i16>>> {
        if self.sent >= self.blocks {
            return Ok(None);
        }
        self.sent += 1;
        Ok(Some(vec![self.value; 100]))
    }
    fn restart(&mut self) -> Result<()> {
        self.sent = 0;
        Ok(())
    }
}

fn render_ms(m: &mut Mixer, ms: u64) -> Vec<f32> {
    let frames = (u64::from(m.rate()) * ms / 1000) as usize;
    let mut out = vec![0.0; frames * 2];
    m.render(&mut out);
    out
}

#[test]
fn db100_values() {
    assert_eq!(to_db100(1.0), 0);
    assert_eq!(to_db100(2.0), 0);
    assert_eq!(to_db100(0.5), -602);
    assert_eq!(to_db100(0.0), -10000);
    assert_eq!(to_db100(-1.0), -10000);
    assert_eq!(to_db100(f32::NAN), -10000);
    assert_eq!(to_db100(0.0001), -8000);
    assert_eq!(to_db100(1e-6), -10000);
    assert_eq!(db100_to_amp(-10000), 0.0);
    assert_eq!(db100_to_amp(0), 1.0);
    assert!((db100_to_amp(-602) - 0.5).abs() < 1e-3);
}

#[test]
fn decoder_reads_mono_fixture() {
    let mut d = Decoder::new(arc(MONO)).unwrap();
    assert_eq!((d.rate(), d.channels()), (22050, 1));
    let count = |d: &mut Decoder| {
        let mut n = 0;
        while let Some(b) = d.next_block().unwrap() {
            n += b.len();
        }
        n
    };
    let n = count(&mut d);
    assert!((11025 - 2048..=11025 + 2048).contains(&n), "{n}");
    d.restart().unwrap();
    assert_eq!(count(&mut d), n);
    let secs = duration_secs(MONO).unwrap();
    assert!((secs - 0.5).abs() < 0.05, "{secs}");
    let secs = duration_secs(STEREO).unwrap();
    assert!((secs - 0.3).abs() < 0.05, "{secs}");
    let (granule, rate) = crate::decode::last_granule_and_rate(MONO).unwrap();
    assert!((granule as f64 / rate as f64 - 0.5).abs() < 0.05);
    assert!(duration_secs(b"nothing").is_none());
    assert!(crate::decode::last_granule_and_rate(b"nothing").is_none());
    assert!(Decoder::new(arc(b"not ogg at all")).is_err());
}

fn frames_until_gone(m: &mut Mixer, limit_ms: u64) -> u64 {
    let mut frames = 0;
    let mut buf = vec![0.0; 2 * 441];
    while !m.is_empty() && frames < u64::from(m.rate()) * limit_ms / 1000 {
        m.render(&mut buf);
        frames += 441;
    }
    frames
}

#[test]
fn loops_repeat_and_end() {
    let mut once = Mixer::new(44100);
    once.play(Group::Se, "t", None, arc(STEREO), 0, 1.0, 0)
        .unwrap();
    let one = frames_until_gone(&mut once, 5000);
    assert!(once.is_empty());
    assert!((13000..=14500).contains(&one), "{one}");

    let mut twice = Mixer::new(44100);
    twice
        .play(Group::Se, "t", None, arc(STEREO), 1, 1.0, 0)
        .unwrap();
    let two = frames_until_gone(&mut twice, 5000);
    assert!(twice.is_empty());
    assert!(two > one * 19 / 10 && two < one * 21 / 10, "{one} {two}");

    let mut forever = Mixer::new(44100);
    let id = forever
        .play(Group::Bgm, "t", None, arc(STEREO), -1, 1.0, 0)
        .unwrap();
    render_ms(&mut forever, 5000);
    assert!(forever.is_playing(id));
}

#[test]
fn resamples_to_output_rate() {
    let mut m = Mixer::new(44100);
    m.play(Group::Se, "t", None, arc(MONO), 0, 1.0, 0).unwrap();
    let n = frames_until_gone(&mut m, 5000);
    // 0.5 s at 44100 Hz, within a packet and the polling step.
    assert!((21000..=24500).contains(&n), "{n}");
    // The tone is really there.
    let mut m = Mixer::new(44100);
    m.play(Group::Se, "t", None, arc(MONO), 0, 1.0, 0).unwrap();
    let out = render_ms(&mut m, 100);
    assert!(out.iter().any(|s| s.abs() > 0.1));
    for pair in out.chunks(2) {
        assert_eq!(pair[0], pair[1]);
    }
}

#[test]
fn fade_in_steps() {
    let mut m = Mixer::new(1000);
    m.play_source(
        Group::Bgm,
        "dc",
        None,
        Box::new(Dc::new(1000, 16384, usize::MAX)),
        -1,
        1.0,
        500,
    );
    let out = render_ms(&mut m, 700);
    for ms in 0..700usize {
        // A step arrives in a ramp of 10 ms (against clicks).
        if ms % 100 < 12 && ms > 0 {
            continue;
        }
        let want = match ms / 100 {
            k @ 0..=4 => 0.5 * db100_to_amp(to_db100(k as f32 * 0.2)),
            _ => 0.5,
        };
        assert!(
            (out[ms * 2] - want).abs() < 1e-3,
            "{ms}: {} {want}",
            out[ms * 2]
        );
    }
    assert_eq!(out[0], 0.0);
    assert!((out[150 * 2] - 0.5 * 0.2).abs() < 0.01);
}

#[test]
fn fade_out_stops_the_track() {
    let mut m = Mixer::new(1000);
    let id = m.play_source(
        Group::Bgm,
        "dc",
        None,
        Box::new(Dc::new(1000, 16384, usize::MAX)),
        -1,
        1.0,
        0,
    );
    render_ms(&mut m, 50);
    m.fade_out(id, 300);
    assert!(m.is_fading_out(id));
    let out = render_ms(&mut m, 250);
    assert!(m.is_playing(id));
    assert!((out[0] - 0.5).abs() < 1e-3);
    assert!(out[249 * 2] < out[0]);
    // The base is only stored while fading.
    m.set_base(id, 0.1);
    assert!(m.amp(id).unwrap() > 0.1);
    render_ms(&mut m, 100);
    assert!(!m.is_playing(id));
    // 100 ms or less is no fade.
    let id = m.play_source(
        Group::Bgm,
        "dc",
        None,
        Box::new(Dc::new(1000, 16384, 4)),
        -1,
        1.0,
        100,
    );
    assert!(!m.is_fading_out(id));
    m.fade_out(id, 100);
    assert!(!m.is_playing(id));
}

#[test]
fn master_and_base_quantize() {
    let mut m = Mixer::new(1000);
    let id = m.play_source(
        Group::Se,
        "dc",
        None,
        Box::new(Dc::new(1000, 16384, usize::MAX)),
        -1,
        0.5,
        0,
    );
    let want = db100_to_amp(to_db100(0.5));
    assert_eq!(m.amp(id), Some(want));
    m.set_master(0.5);
    assert_eq!(m.amp(id), Some(db100_to_amp(to_db100(0.25))));
    m.set_master(0.0);
    assert_eq!(m.amp(id), Some(0.0));
}

fn files() -> MemoryFiles {
    let mut f = MemoryFiles::new();
    f.insert(Class::Bgm, "bgm02", STEREO);
    f.insert(Class::Bgm, "bgm03", STEREO);
    f.insert(Class::Bgm, "eyecatch", MONO);
    f.insert(Class::Se, "se01", MONO);
    f.insert(Class::Se, "se09201", STEREO);
    f.insert(Class::Se, "se09202", STEREO);
    f.insert(Class::Voice, "01_001", MONO);
    f.insert(Class::Voice, "01_01999_061", STEREO);
    f
}

fn sound() -> Sound {
    Sound::new(Box::new(files()), 44100)
}

fn names(s: &Sound, g: Group) -> Vec<String> {
    s.playing()
        .into_iter()
        .filter(|(x, _)| *x == g)
        .map(|(_, n)| n)
        .collect()
}

#[test]
fn bgm_same_name_does_not_restart() {
    let mut s = sound();
    s.bgm_play(0, "bgm02");
    s.advance_ms(100);
    let id = s.tracks()[0].id;
    s.bgm_play(5, "bgm02");
    assert_eq!(s.tracks().len(), 1);
    assert_eq!(s.tracks()[0].id, id);
    s.bgm_play(0, "bgm03");
    assert_eq!(names(&s, Group::Bgm), ["bgm03"]);
}

#[test]
fn bgm_missing_keeps_old_and_sets_name() {
    let mut s = sound();
    s.bgm_play(0, "bgm02");
    s.bgm_play(5, "bgm99");
    assert_eq!(s.bgm_name(), Some("bgm99"));
    assert_eq!(names(&s, Group::Bgm), ["bgm02"]);
    assert!(s.take_log().iter().any(|l| l == "missing bgm bgm99"));
}

#[test]
fn bgm_star_plays_once() {
    let mut s = sound();
    s.bgm_play(0, "*eyecatch");
    assert_eq!(s.bgm_name(), Some("*eyecatch"));
    assert_eq!(s.tracks()[0].loops, 0);
    assert_eq!(s.tracks()[0].name, "eyecatch");
    s.advance_ms(900);
    assert!(s.playing().is_empty());
    s.bgm_play(0, "bgm02");
    assert_eq!(s.tracks()[0].loops, -1);
}

#[test]
fn bgm_crossfade() {
    let mut s = sound();
    s.bgm_play(0, "bgm02");
    s.advance_ms(200);
    s.bgm_play(5, "bgm03");
    assert_eq!(names(&s, Group::Bgm), ["bgm02", "bgm03"]);
    s.advance_ms(400);
    assert_eq!(names(&s, Group::Bgm), ["bgm02", "bgm03"]);
    let t = s.tracks();
    assert!(t[0].fading_out && !t[1].fading_out);
    s.advance_ms(200);
    assert_eq!(names(&s, Group::Bgm), ["bgm03"]);
    // Without a fade the old one goes at once.
    s.bgm_play(1, "bgm02");
    assert_eq!(names(&s, Group::Bgm), ["bgm02"]);
}

#[test]
fn bgm_stop_clears_name() {
    let mut s = sound();
    s.bgm_stop(5);
    s.bgm_play(0, "bgm02");
    s.bgm_stop(5);
    assert_eq!(s.bgm_name(), None);
    s.advance_ms(300);
    assert_eq!(names(&s, Group::Bgm), ["bgm02"]);
    s.advance_ms(300);
    assert!(names(&s, Group::Bgm).is_empty());
    s.bgm_play(0, "bgm02");
    s.bgm_stop(0);
    assert!(s.playing().is_empty());
}

#[test]
fn loop_se_dedupe_and_stop() {
    let mut s = sound();
    s.loop_se_start("se09201");
    s.loop_se_start("se09201");
    s.loop_se_start("se09202");
    s.loop_se_start("se_missing");
    assert_eq!(names(&s, Group::Bgs), ["se09201", "se09202"]);
    assert_eq!(s.state().loop_se, ["se09201", "se09202", "se_missing"]);
    s.loop_se_stop(Some("se09201"));
    assert_eq!(names(&s, Group::Bgs), ["se09202"]);
    s.loop_se_start("se09201");
    s.sound_play("se01", -1);
    assert_eq!(names(&s, Group::Bgs).len(), 3);
    s.loop_se_stop(None);
    assert!(s.playing().is_empty());
    assert!(s.state().loop_se.is_empty());
}

#[test]
fn sound_play_groups() {
    let mut s = sound();
    s.sound_play("se01", 0);
    s.sound_play("se01", 0);
    s.sound_play("se09201", -1);
    assert_eq!(names(&s, Group::Se), ["se01", "se01"]);
    assert_eq!(names(&s, Group::Bgs), ["se09201"]);
    s.stop_se();
    assert!(names(&s, Group::Se).is_empty());
    assert_eq!(names(&s, Group::Bgs).len(), 1);
}

#[test]
fn voice_prefix_packs_the_first_two_units() {
    assert_eq!(Sound::voice_prefix("01_01999_061"), 0x31 << 16 | 0x30);
    assert_eq!(Sound::voice_prefix("a"), 0x61);
    assert_eq!(Sound::voice_prefix(""), 0);
}

#[test]
fn loop_voice_map() {
    let mut s = sound();
    s.loop_voice_start("01_01999_061", 3, Some(1));
    s.loop_voice_start("01_01999_061", 7, Some(1));
    assert_eq!(s.state().loop_voices, [("01_01999_061".to_string(), 7)]);
    assert_eq!(names(&s, Group::Bgv).len(), 1);
    // Another name with the same two first characters takes the entry over.
    s.loop_voice_start("01_other", 1, None);
    assert_eq!(s.state().loop_voices, [("01_other".to_string(), 1)]);
    // The first voice stopped (the second has no file in this test).
    assert!(names(&s, Group::Bgv).is_empty());
    s.loop_voice_start("02_01999_061", 2, None);
    assert_eq!(s.state().loop_voices.len(), 2);
    // A stop by name finds the entry by the prefix.
    s.loop_voice_stop(Some("02_x"));
    assert_eq!(s.state().loop_voices.len(), 1);
    s.loop_voice_stop(Some("01_01999_061"));
    assert!(s.state().loop_voices.is_empty());
    assert!(names(&s, Group::Bgv).is_empty());
    s.loop_voice_stop(None);
    assert!(s.state().loop_voices.is_empty());
}

#[test]
fn voices_and_lengths() {
    let mut s = sound();
    assert!(s.voice_play("01_001", Some(0)));
    assert!(!s.voice_play("nothing", None));
    assert_eq!(names(&s, Group::Voice), ["01_001"]);
    let ms = s.voice_length_ms("01_001").unwrap();
    assert!((450..=550).contains(&ms), "{ms}");
    assert_eq!(s.voice_length_ms("nothing"), None);
    s.stop_voices();
    assert!(s.playing().is_empty());
    s.preload_voice("01_99999_999");
    assert!(s.take_log().iter().any(|l| l.starts_with("preload_voice")));
}

#[test]
fn a_voice_replaces_the_one_with_its_prefix_only() {
    let mut f = files();
    f.insert(Class::Voice, "01_002", MONO);
    f.insert(Class::Voice, "02_001", MONO);
    let mut s = Sound::new(Box::new(f), 44100);
    assert!(s.voice_play("01_001", None));
    assert!(s.voice_play("02_001", None));
    assert!(s.voice_play("01_002", None));
    let mut n = names(&s, Group::Voice);
    n.sort();
    assert_eq!(n, ["01_002", "02_001"]);
    assert!(s.voices_playing());
    s.stop_voices();
    assert!(!s.voices_playing());
}

#[test]
fn voices_duck_the_bgm() {
    let mut s = sound();
    s.set_volumes(Volumes {
        bgm: 0.8,
        attenuated_bgm: 0.5,
        voice: 1.0,
        speaker_voice: vec![0.25],
        ..Volumes::default()
    });
    s.bgm_play(0, "bgm02");
    s.advance_ms(20);
    let loud = s.tracks()[0].amp;
    assert_eq!(loud, db100_to_amp(to_db100(0.8)));
    s.voice_play("01_001", Some(0));
    s.advance_ms(20);
    let t = s.tracks();
    assert_eq!(t[0].amp, db100_to_amp(to_db100(0.4)));
    assert_eq!(t[1].amp, db100_to_amp(to_db100(0.25)));
    s.advance_ms(700);
    assert_eq!(s.tracks()[0].amp, loud);
}

#[test]
fn state_round_trip() {
    let mut s = sound();
    s.bgm_play(0, "*eyecatch");
    s.loop_se_start("se09201");
    s.loop_voice_start("01_01999_061", 2, None);
    let st = s.state();
    let mut t = sound();
    t.bgm_play(0, "bgm03");
    t.restore(&st);
    assert_eq!(t.state(), st);
    assert_eq!(t.playing(), s.playing());
    t.restore(&SoundState::default());
    assert!(t.playing().is_empty());
    assert_eq!(t.state(), SoundState::default());
    t.reset();
}

fn run_once() -> Vec<f32> {
    let mut s = sound();
    s.bgm_play(0, "bgm02");
    s.loop_se_start("se09201");
    let mut all = Vec::new();
    let mut buf = vec![0.0; 2 * 777];
    for i in 0..40 {
        match i {
            3 => s.bgm_play(5, "bgm03"),
            6 => {
                s.voice_play("01_001", Some(0));
            }
            9 => s.sound_play("se01", 0),
            _ => {}
        }
        s.render(&mut buf);
        all.extend_from_slice(&buf);
    }
    all
}

#[test]
fn rendering_is_deterministic() {
    let a: Vec<u32> = run_once().iter().map(|f| f.to_bits()).collect();
    let b: Vec<u32> = run_once().iter().map(|f| f.to_bits()).collect();
    assert_eq!(a, b);
    assert!(a.iter().any(|&x| f32::from_bits(x) != 0.0));
}

#[test]
fn buffer_size_does_not_matter() {
    let mut a = sound();
    let mut b = sound();
    a.bgm_play(0, "bgm02");
    b.bgm_play(0, "bgm02");
    let mut big = vec![0.0; 2 * 4410];
    a.render(&mut big);
    let mut small = Vec::new();
    let mut buf = vec![0.0; 2 * 441];
    for _ in 0..10 {
        b.render(&mut buf);
        small.extend_from_slice(&buf);
    }
    assert_eq!(big, small);
}

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("bsxx-audio-{}-{name}", std::process::id()))
}

#[test]
fn game_sounds_index() {
    let root = temp("game");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("voice")).unwrap();
    fs::write(root.join("bsxx.dat"), b"x").unwrap();
    let a = bsa::build_v3(&[
        ("se001.ogg", MONO),
        (">sub", b""),
        ("se002.v2.ogg", STEREO),
        ("<", b""),
    ]);
    let b = bsa::build_v3(&[("se001.ogg", STEREO)]);
    fs::write(root.join("se.bsa"), &a).unwrap();
    fs::write(root.join("se2.bsa"), &b).unwrap();
    fs::write(root.join("voice").join("01_001.ogg"), MONO).unwrap();
    fs::write(root.join("readme.txt"), b"hi").unwrap();

    let game = GameFiles::open(&root).unwrap();
    let sounds = GameSounds::scan(&game).unwrap();
    let se: Vec<&str> = sounds.names(Class::Se).collect();
    assert_eq!(se, ["se001", "se002"]);
    assert_eq!(sounds.names(Class::Voice).collect::<Vec<_>>(), ["01_001"]);
    assert_eq!(sounds.names(Class::Bgm).count(), 0);
    // Last scanned wins.
    assert_eq!(&*sounds.find(Class::Se, "se001").unwrap(), STEREO);
    assert_eq!(sounds.source_of(Class::Se, "se001"), Some("se2.bsa"));
    assert_eq!(&*sounds.find(Class::Se, "se002").unwrap(), STEREO);
    assert_eq!(&*sounds.find(Class::Voice, "01_001").unwrap(), MONO);
    assert_eq!(
        sounds.source_of(Class::Voice, "01_001"),
        Some("voice/01_001.ogg")
    );
    // Keys are cut at the first dot and compared exactly.
    assert!(sounds.find(Class::Se, "SE001").is_none());
    assert!(sounds.find(Class::Se, "se001.ogg").is_none());
    assert!(sounds.find(Class::Bgm, "se001").is_none());
    // A second read comes from the cache and agrees.
    assert_eq!(&*sounds.find(Class::Se, "se001").unwrap(), STEREO);

    let mut s = Sound::new(Box::new(sounds), 44100);
    s.sound_play("se001", 0);
    assert_eq!(names(&s, Group::Se), ["se001"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn game_sounds_mod_after_bsa() {
    let root = temp("mod");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("bsxx.dat"), b"x").unwrap();
    fs::write(
        root.join("bgm_ex.mod"),
        bsa::build_v3(&[("bgm01.ogg", STEREO)]),
    )
    .unwrap();
    fs::write(
        root.join("BGM.BSA"),
        bsa::build_v3(&[("bgm01.ogg", MONO), ("bgm02.ogg", MONO)]),
    )
    .unwrap();
    let game = GameFiles::open(&root).unwrap();
    let sounds = GameSounds::scan(&game).unwrap();
    assert_eq!(&*sounds.find(Class::Bgm, "bgm01").unwrap(), STEREO);
    assert_eq!(&*sounds.find(Class::Bgm, "bgm02").unwrap(), MONO);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_volume_step_and_a_stop_are_ramped() {
    let mut m = Mixer::new(44100);
    m.play_source(
        Group::Bgm,
        "dc",
        None,
        Box::new(Dc::new(44100, 16384, usize::MAX)),
        -1,
        1.0,
        0,
    );
    let first = render_ms(&mut m, 20);
    assert!((first[0] - 0.5).abs() < 1e-3);
    m.set_master(0.0);
    let down = render_ms(&mut m, 30);
    let worst = down
        .chunks(2)
        .zip(down.chunks(2).skip(1))
        .map(|(a, b)| (b[0] - a[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(worst < 0.005, "{worst}");
    assert!(down.last().unwrap().abs() < 1e-6);
    // A stop runs the gain down instead of cutting.
    m.set_master(1.0);
    let _ = render_ms(&mut m, 30);
    m.stop_all();
    let tail = render_ms(&mut m, 30);
    assert!(tail[0] > 0.3 && tail[0] < 0.5);
    assert!(tail.last().unwrap().abs() < 1e-6);
    assert!(m.is_empty());
}

#[test]
fn a_loud_mix_bends_instead_of_cutting() {
    let mut m = Mixer::new(1000);
    for _ in 0..2 {
        m.play_source(
            Group::Bgm,
            "dc",
            None,
            Box::new(Dc::new(1000, 16384, usize::MAX)),
            -1,
            1.0,
            0,
        );
    }
    let out = render_ms(&mut m, 10);
    assert!(out[0] > 0.95 && out[0] < 1.0);
}

#[test]
fn a_voice_pan_silences_the_far_side() {
    let mut s = sound();
    let prefix = Sound::voice_prefix("01_001");
    s.set_voice_pan(prefix, -1.0);
    assert!(s.voice_play("01_001", None));
    let peaks = |s: &mut Sound| {
        let mut out = vec![0.0f32; 44100 / 10 * 2];
        s.render(&mut out);
        let peak = |side: usize| {
            out[side..]
                .iter()
                .step_by(2)
                .fold(0.0f32, |m, v| m.max(v.abs()))
        };
        (peak(0), peak(1))
    };
    let (l, r) = peaks(&mut s);
    assert!(l > 0.0 && r == 0.0, "{l} {r}");
    // A change reaches the voice that plays.
    s.set_voice_pan(prefix, 1.0);
    let (l, r) = peaks(&mut s);
    assert!(l == 0.0 && r > 0.0, "{l} {r}");
    s.clear_voice_pans();
    let (l, r) = peaks(&mut s);
    assert!(l > 0.0 && l == r, "{l} {r}");
}
