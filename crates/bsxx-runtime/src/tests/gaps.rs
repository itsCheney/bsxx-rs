//! Button frames, auto save, reset, character layers and the old named
//! commands, on tiny synthetic data.

use super::*;
use crate::screens::Input;
use std::path::PathBuf;

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bsxx-gaps-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// Three 2x2 frames: red, green, blue from the top.
fn strip3() -> Picture {
    let mut p = solid(2, 6, [255, 0, 0, 255]);
    for (k, c) in [(1usize, [0u8, 255, 0, 255]), (2, [0, 0, 255, 255])] {
        for px in p.parts[0].rgba[k * 16..(k + 1) * 16].chunks_exact_mut(4) {
            px.copy_from_slice(&c);
        }
    }
    p
}

#[test]
fn a_button_value_may_name_the_frame_count() {
    let cfg = "[button object]\nb3 = 7, 3\nb1 = 8, 0\nb2 = 9\n\n[custom map phase]\nresult = #select_value\nno auto save = 1\n";
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    m.add("b3", strip3());
    m.add("b1", strip3());
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    let mut a = Asm::new();
    a.variables.push("select_value".into());
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x1F, &[S("b3"), I(0xA0), I(1), I(0)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x37, &[S("custom map")]);
    a.quit();
    let mut s = session(&a, m);
    s.vm.variables = vec![0; 4];
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    // Cells of height 2: red on top; the whole cell is the mask.
    assert!(is_color(px(&s.snapshot(), 1, 0), 0));
    s.input(Input::Move(2, 1));
    assert_eq!(s.vm.variables[0], 7);
    assert!(is_color(px(&s.snapshot(), 1, 0), 1));
    // Read: a frame the script set stays while the hover state does not
    // change, and the pointer entering or leaving writes frame 1 or 0.
    let p = s.layers.find_name("b3").unwrap();
    s.layers.slots[p].frame = 2;
    s.input(Input::Move(1, 1));
    assert_eq!(s.layers.slots[p].frame, 2);
    s.commit(0, 0, None);
    assert!(is_color(px(&s.snapshot(), 1, 0), 2));
    s.input(Input::Move(7, 5));
    assert_eq!(s.layers.slots[p].frame, 0);
    // The cell is 2 pixels high: below it is no hit.
    s.vm.variables[0] = 0;
    s.input(Input::Move(1, 3));
    assert_eq!(s.vm.variables[0], 0);
}

#[test]
fn a_frame_past_the_end_of_a_button_strip_is_not_applied() {
    let cfg =
        "[button object]\nb2 = 9\n\n[custom map phase]\nresult = #select_value\nno auto save = 1\n";
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    m.add("b2", strip3());
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    let mut a = Asm::new();
    a.variables.push("select_value".into());
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x1F, &[S("b2"), I(0xA0), I(1), I(0)]);
    a.engine(0x23, &[I(1), I(7), I(1)]);
    a.engine(0x23, &[I(1), I(7), I(2)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.message("m");
    let mut s = session(&a, m);
    s.vm.variables = vec![0; 4];
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    let p = s.layers.find_name("b2").unwrap();
    // Two frames: 2 is past the end and leaves the 1 the script set.
    assert_eq!(s.layers.slots[p].frame, 1);
}

fn is_color(p: [u8; 4], k: usize) -> bool {
    p[k] > 200 && p[(k + 1) % 3] == 0 && p[(k + 2) % 3] == 0
}

#[test]
fn auto_save_writes_slot_zero_unless_switched_off() {
    let dir = temp_dir("auto");
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x37, &[S("auto save")]);
    a.quit();
    let assets = || {
        let mut m = MemAssets::new();
        m.add("bg", solid(W, H, [0, 0, 0, 255]));
        m.files.insert(
            "bsxx.cfg".into(),
            b"[main window]\nthumbnail ratio = 0.5\n".to_vec(),
        );
        m
    };
    let mut s = session(&a, assets());
    s.options.save_dir = Some(dir.clone());
    s.run_until_blocked(1000).unwrap();
    assert!(dir.join("no000").exists());
    assert!(!s.unsupported.keys().any(|k| k.contains("system")));
    let _ = std::fs::remove_dir_all(&dir);

    let mut s = session(&a, assets());
    s.options.save_dir = Some(dir.clone());
    s.replay = Some(crate::session::Replay {
        queue: Default::default(),
        below: Vec::new(),
    });
    s.run_until_blocked(1000).unwrap();
    assert!(!dir.join("no000").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reset_clears_the_screen_and_goes_to_the_title() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x1F, &[S("tag"), I(2), I(1), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.message("one");
    a.code.push(0x00);
    a.label("title");
    a.message("title");
    a.quit();
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [9, 9, 9, 255]));
    m.add("tag", solid(2, 2, [200, 0, 0, 255]));
    let mut s = session(&a, m);
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    s.windows = [true; 4];
    s.vm.variables = vec![3; 4];
    assert!(s.click());
    // The VM stands at `title` and a fade to the empty screen runs.
    assert_eq!(s.run_until_blocked(5000).unwrap(), Stop::Message);
    let ev = s.take_events();
    assert!(ev.iter().any(|e| matches!(e, Event::Reset)));
    assert!(ev
        .iter()
        .any(|e| matches!(e, Event::Message { text, .. } if text == "title")));
    // Only the message that was just shown has its window on again.
    assert_eq!(s.windows, [true, false, false, false]);
    assert!(s.layers.slots.iter().all(|l| l.is_free()));
    assert!(s.vm.variables.iter().all(|&v| v == 0));
    assert!(s.unsupported.is_empty(), "{:?}", s.unsupported);
    s.advance(2000).unwrap();
    assert_eq!(px(&s.snapshot(), 0, 0)[..3], [0, 0, 0]);
}

#[test]
fn a_reset_without_a_title_label_stays_at_boot() {
    let mut a = Asm::new();
    a.message("first");
    a.code.push(0x00);
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(s.click());
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(s.unsupported.keys().any(|k| k.starts_with("reset")));
}

#[test]
fn a_character_layer_is_one_per_character_and_takes_the_position() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x1F, &[S("bu01f0011a11"), I(3), I(-3), I(0)]);
    a.engine(0x1F, &[S("bu02f0011a11"), I(3), I(1), I(0)]);
    a.engine(0x1F, &[S("bu01f0011b11"), I(3), I(2), I(1)]);
    a.engine(0x1F, &[S("xx"), I(0xE0), I(5), I(5)]);
    a.engine(0x1F, &[S("xx"), I(0xE1), I(5), I(5)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.quit();
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    let mut s = session(&a, m);
    s.run_until_blocked(1000).unwrap();
    let bu: Vec<_> = s.layers.slots.iter().filter(|l| l.kind == 3).collect();
    assert_eq!(bu.len(), 2);
    assert_eq!((bu[0].x, bu[0].y), (2, 1));
    assert_eq!(bu[0].name, "bu01f0011b11");
    assert_eq!((bu[1].x, bu[1].y), (1, 0));
    assert!(s
        .layers
        .slots
        .iter()
        .all(|l| l.kind != 0xE0 && l.kind != 0xE1));
    assert!(
        !s.unsupported.keys().any(|k| k.contains("image_load_ex")),
        "{:?}",
        s.unsupported
    );
}

#[test]
fn a_movie_ends_at_once_or_after_the_set_time() {
    let mut a = Asm::new();
    a.engine(0x37, &[S("op")]);
    a.message("after");
    a.engine(0x37, &[S("staffroll")]);
    a.quit();
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(s.unsupported.is_empty());
    let ev = s.take_events();
    assert!(ev
        .iter()
        .any(|e| matches!(e, Event::System(t) if t == "movie op")));
    s.options.movie_ms = 700;
    assert!(s.click());
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Time);
    assert_eq!(s.run_until_blocked(5000).unwrap(), Stop::Quit);
}

#[test]
fn a_click_or_a_key_stops_a_movie() {
    let mut a = Asm::new();
    a.engine(0x37, &[S("op")]);
    a.quit();
    for key in [false, true] {
        let mut s = session(&a, MemAssets::new());
        s.options.movie_ms = 60_000;
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Time);
        assert!(matches!(s.wait, Wait::Movie(_)));
        if key {
            s.input(Input::Key(crate::screens::KeyCode::Enter));
        } else {
            assert!(s.click());
        }
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Quit);
    }
}

#[test]
fn rates_go_into_the_variable() {
    let cfg = "[bustup setting]\nmax strip = 4\n\
        ch1 max wear no = 3\nch1 displayed wear = 1\n\
        ch2 max wear no = 1\nch2 displayed wear = 1\n";
    let mut a = Asm::new();
    a.variables.push("rate".into());
    a.variables.push("other".into());
    a.engine(0x37, &[S("達成率 #rate,strip")]);
    a.engine(0x37, &[S("達成率 #other , bogus")]);
    a.engine(0x37, &[S("達成率 #nowhere,cg")]);
    a.quit();
    let mut m = MemAssets::new();
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    let mut s = session(&a, m);
    s.vm.variables = vec![0, 5, 0, 0];
    s.run_until_blocked(1000).unwrap();
    // Six costumes, four seen.
    assert_eq!(s.vm.variables[0], 66);
    assert_eq!(s.vm.variables[1], 0);
    assert!(s.unsupported.keys().any(|k| k.contains("nowhere")));
}

#[test]
fn set_and_get_scene() {
    let chart = "{ page: [ { block: [ { id:0x01000000, pos:[0,0], label:\"a\" }, \
        { id:0x01000300, pos:[0,0], label:\"b\" } ] } ] }";
    let mut a = Asm::new();
    a.variables.push("w".into());
    a.variables.push("v".into());
    a.engine(0x37, &[S("get scene A3,#v")]);
    a.engine(0x37, &[S("set scene A3")]);
    a.engine(0x37, &[S("get scene A3 , #w")]);
    a.engine(0x37, &[S("get scene Eb,#v")]);
    a.quit();
    let mut m = MemAssets::new();
    m.files.insert(
        "bsxx.cfg".into(),
        b"[main window]\nchart db = chart\n".to_vec(),
    );
    m.scripts
        .insert("chart.db".into(), chart.as_bytes().to_vec());
    let mut s = session(&a, m);
    s.vm.variables = vec![0, 9, 0, 0];
    s.run_until_blocked(1000).unwrap();
    assert_eq!(s.vm.variables[0], 3);
    assert_eq!(s.vm.variables[1], 0);
    assert!(!s.unsupported.keys().any(|k| k.contains("scene")));
}

#[test]
fn picture_kinds_reuse_a_slot_by_name_and_place_it() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.quit();
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    m.add("strip", solid(2, 2, [9, 0, 0, 255]));
    m.add("other", solid(2, 2, [0, 9, 0, 255]));
    let mut s = session(&a, m);
    s.load_layer(1, "bg", 0, 0);
    for kind in [2, 0xB, 0xF, 0x10, 0x11, 0x12] {
        s.load_layer(kind, "strip", 5, 6);
        s.load_layer(kind, "other", 1, 1);
        let at = s.layers.find_name("strip").unwrap();
        assert_eq!((s.layers.slots[at].x, s.layers.slots[at].y), (5, 6));
        // Loading it again moves it to the tail and to the new place; the
        // plain load of 0x1E uses 0, 0.
        s.load_layer(kind, "strip", 7, 8);
        let at = s.layers.find_name("strip").unwrap();
        assert_eq!(at, s.layers.slots.len() - 1);
        assert_eq!((s.layers.slots[at].x, s.layers.slots[at].y), (7, 8));
        s.load_layer(kind, "strip", 0, 0);
        assert_eq!(
            s.layers.slots.iter().filter(|l| l.name == "strip").count(),
            1
        );
        s.layers.clear();
        s.load_layer(1, "bg", 0, 0);
    }
    // Kinds 2 and 0xF never look up `reserved` or a name that starts with `|`.
    s.load_layer(2, "reserved", 0, 0);
    s.load_layer(2, "reserved", 0, 0);
    assert_eq!(
        s.layers
            .slots
            .iter()
            .filter(|l| l.name == "reserved")
            .count(),
        2
    );
}

#[test]
fn a_layer_action_is_instant_by_action_level_skip_and_switch() {
    let build = || {
        let mut a = Asm::new();
        a.engine(0x1E, &[S("red"), I(2)]);
        a.engine(0x23, &[I(0), I(0), I(10), I(100), I(0)]);
        a.quit();
        let mut m = MemAssets::new();
        m.add("red", solid(2, 2, [255, 0, 0, 255]));
        session(&a, m)
    };
    // Level 0 is under the forced level (1): skip finishes the move at once.
    let mut s = build();
    s.skip = true;
    s.frame().unwrap();
    s.frame().unwrap();
    assert!(!s.tasks.running());
    assert_eq!(s.layers.slots[0].x, 100);
    // Without skip it runs.
    let mut s = build();
    s.frame().unwrap();
    s.frame().unwrap();
    assert!(s.tasks.running());
    // A script level of 1 is not under the forced level: skip does not matter.
    let mut s = build();
    s.skip = true;
    s.action_level = 1;
    s.frame().unwrap();
    s.frame().unwrap();
    assert!(s.tasks.running());
    // The user's switch for level 0 off finishes it too.
    let mut s = build();
    s.options.layer_actions &= !1;
    s.frame().unwrap();
    s.frame().unwrap();
    assert!(!s.tasks.running());
    // `ActionType` sets the level, a commit sets it back.
    let mut s = build();
    assert!(s.old_command("ActionType 3"));
    assert_eq!(s.action_level, 3);
    s.commit(0, 0, None);
    assert_eq!(s.action_level, 0);
}

/// A movie of `len` ms whose frame is a flat colour that changes every
/// 100 ms, with a constant tone for sound.
struct FakeMovie {
    len: u64,
    at: u64,
    frame: Vec<u8>,
}

struct Tone(u32);

impl bsxx_audio::decode::Source for Tone {
    fn channels(&self) -> usize {
        2
    }
    fn rate(&self) -> u32 {
        self.0
    }
    fn next_block(&mut self) -> bsxx_audio::Result<Option<Vec<i16>>> {
        Ok(Some(vec![8000; 2 * 480]))
    }
    fn restart(&mut self) -> bsxx_audio::Result<()> {
        Ok(())
    }
}

impl crate::movie::MovieDecoder for FakeMovie {
    fn size(&self) -> (u32, u32) {
        (4, 2)
    }
    fn duration_ms(&self) -> u64 {
        self.len
    }
    fn advance_to_ms(&mut self, ms: u64) -> bool {
        let old = self.at;
        self.at = ms / 100;
        let v = (self.at as u8).wrapping_mul(10).wrapping_add(10);
        for px in self.frame.chunks_exact_mut(4) {
            px.copy_from_slice(&[v, 0, 0, 255]);
        }
        old != self.at || ms == 0
    }
    fn rgba(&self) -> Option<&[u8]> {
        Some(&self.frame)
    }
    fn ended(&self) -> bool {
        // A movie of length 0 runs for half a second of frames.
        self.len == 0 && self.at != u64::MAX && self.at >= 5
    }
    fn audio(&mut self, rate: u32) -> Option<Box<dyn bsxx_audio::decode::Source>> {
        Some(Box::new(Tone(rate)))
    }
}

fn movie_session(len: u64) -> Session {
    let mut a = Asm::new();
    a.engine(0x37, &[S("op")]);
    a.message("after");
    a.quit();
    let mut s = session(&a, MemAssets::new());
    s.movie_loader = Some(Box::new(move |_, path| {
        assert_eq!(path, "movie/op.mpg");
        Some(Box::new(FakeMovie {
            len,
            at: u64::MAX,
            frame: vec![0; 4 * 2 * 4],
        }))
    }));
    s
}

#[test]
fn a_movie_shows_its_frames_and_ends_with_its_length() {
    let mut s = movie_session(1000);
    assert_eq!(s.run_until_blocked(300).unwrap(), Stop::Time);
    assert!(matches!(s.wait, Wait::Movie(_)));
    let c = s.snapshot();
    // Fitted into the game size: the colour of the frame at 300 ms.
    let px = &c.rgba[(c.rgba.len() / 2) & !3..][..4];
    let start = s.movie.as_ref().unwrap().start_ms;
    let v = ((s.now_ms - start) / 100) as u8 * 10 + 10;
    assert_eq!(px, [v, 0, 0, 255]);
    let first = c.rgba.clone();
    s.advance(200).unwrap();
    assert_ne!(s.snapshot().rgba, first);
    assert_eq!(s.run_until_blocked(2000).unwrap(), Stop::Message);
    assert!(s.movie.is_none());
}

#[test]
fn a_movie_of_unknown_length_plays_until_the_decoder_ends() {
    let mut s = movie_session(0);
    assert_eq!(s.run_until_blocked(300).unwrap(), Stop::Time);
    assert!(s.movie.is_some());
    assert_eq!(s.run_until_blocked(2000).unwrap(), Stop::Message);
    assert!(s.movie.is_none());
}

#[test]
fn a_click_ends_a_playing_movie_and_the_scene_returns() {
    let mut s = movie_session(60_000);
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Time);
    assert!(s.movie.is_some());
    assert!(s.click());
    assert!(s.movie.is_none());
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
}

#[test]
fn movie_sound_goes_into_the_mix_and_stops_with_it() {
    let mut s = movie_session(500);
    let files = bsxx_audio::MemoryFiles::new();
    s.set_sound(bsxx_audio::Sound::new(Box::new(files), 48_000));
    s.capture_audio(true);
    assert_eq!(s.run_until_blocked(2000).unwrap(), Stop::Message);
    s.advance(100).unwrap();
    let pcm = s.take_audio();
    let loud = |from: usize, to: usize| pcm[from..to].iter().any(|&v| v != 0);
    let rate = 48_000usize;
    assert!(loud(2 * rate / 10, 2 * rate / 5), "silent during the movie");
    assert!(pcm[pcm.len() - 2 * 1000..].iter().all(|&v| v == 0));
    assert!(s.sound().unwrap().tracks().is_empty());
}
