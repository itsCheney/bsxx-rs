//! Named commands (`random bg`, `random`, `store flags`, `restore flags`,
//! `実績解除`), on tiny synthetic data.

use super::*;

const CFG: &str = "[main window]\nbg signature = bg[0-9]{2}[a-z]\nachievement db = achievement\n";

fn assets() -> MemAssets {
    let mut m = MemAssets::new();
    for (n, c) in [
        ("bg01a", [255, 0, 0, 255]),
        ("bg02b", [0, 255, 0, 255]),
        ("bg03", [0, 0, 255, 255]),
        ("bg02bx", [9, 9, 9, 255]),
        ("other", [9, 9, 9, 255]),
    ] {
        m.add(n, solid(W, H, c));
    }
    m.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    m.add_script(
        "achievement",
        "{ \"ID00\": { \"secret\": FALSE, \"name\": \"first\" }, \"ID01\": { \"name\": \"second\" } }",
    );
    m
}

#[test]
fn random_bg_picks_a_name_the_signature_matches() {
    let mut a = Asm::new();
    for _ in 0..40 {
        a.engine(0x37, &[S("random bg")]);
    }
    a.quit();
    let mut s = session(&a, assets());
    s.run_until_blocked(1000).unwrap();
    // Only `bg01a` and `bg02b` fit; with two names the pick is the first
    // except on the largest draw, so the layer is one of them.
    let name = s.layers.slots[0].name.clone();
    assert!(name == "bg01a" || name == "bg02b", "{name}");
    assert_eq!(s.layers.slots[0].kind, 1);
}

#[test]
fn random_bg_without_names_does_nothing() {
    let mut m = assets();
    m.files
        .insert("bsxx.cfg".into(), b"[main window]\n".to_vec());
    let mut a = Asm::new();
    a.engine(0x37, &[S("random bg")]);
    a.quit();
    let mut s = session(&a, m);
    s.run_until_blocked(1000).unwrap();
    assert!(s.layers.slots.is_empty());
}

#[test]
fn random_fills_a_variable_up_to_the_number() {
    let mut a = Asm::new();
    a.variables.push("r".into());
    for _ in 0..30 {
        a.engine(0x37, &[S("random #r, 3")]);
    }
    a.quit();
    let mut s = session(&a, assets());
    s.vm.variables = vec![-1; 4];
    s.run_until_blocked(1000).unwrap();
    assert!((0..=3).contains(&s.vm.variables[0]));
}

#[test]
fn store_and_restore_flags_keep_skip_and_auto() {
    let mut a = Asm::new();
    a.engine(0x37, &[S("store flags")]);
    a.engine(0x37, &[S("restore flags")]);
    a.quit();
    let mut s = session(&a, assets());
    s.skip = true;
    s.auto = true;
    s.run_until_blocked(1000).unwrap();
    assert!(s.skip && s.auto);

    let mut a = Asm::new();
    a.engine(0x37, &[S("store flags")]);
    a.message("m");
    let mut s = session(&a, assets());
    s.skip = true;
    s.auto = true;
    s.run_until_blocked(1000).unwrap();
    // Storing clears both.
    assert!(!s.skip && !s.auto);
}

#[test]
fn an_achievement_unlocks_once() {
    let mut a = Asm::new();
    a.engine(0x37, &[S("実績解除 ID01")]);
    a.engine(0x37, &[S("実績解除 ID01")]);
    a.engine(0x37, &[S("実績解除 ID00")]);
    a.engine(0x37, &[S("実績解除 ID99")]);
    a.quit();
    let mut s = session(&a, assets());
    s.run_until_blocked(1000).unwrap();
    assert_eq!(s.achievements(), ["ID01".to_string(), "ID00".to_string()]);
    let seen: Vec<_> = s
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Achievement { id, name } => Some((id, name)),
            _ => None,
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("ID01".to_string(), "second".to_string()),
            ("ID00".to_string(), "first".to_string())
        ]
    );
}

#[test]
fn an_achievement_shows_a_notice() {
    let run = |effects: bool| {
        let mut m = assets();
        let cfg =
            format!("{CFG}[notice]\nbase = note\nbase pos = 1, 0\ndisplay time = 1000\nmax = 1\n");
        m.files.insert("bsxx.cfg".into(), cfg.into_bytes());
        m.add("note", solid(1, 1, [255, 255, 255, 255]));
        let mut a = Asm::new();
        a.engine(0x37, &[S("実績解除 ID01")]);
        a.message("m");
        let mut s = session(&a, m);
        if !effects {
            s.options.effects &= !crate::screens::config::FX_ALL;
        }
        use bsxx_audio::{Class, MemoryFiles, Sound};
        const TONE: &[u8] = include_bytes!("../../../bsxx-audio/tests/data/tone-mono.ogg");
        let mut f = MemoryFiles::new();
        f.insert(Class::Se, "achievement", TONE);
        s.set_sound(Sound::new(Box::new(f), 8000));
        let at = |s: &mut Session, ms: u64| {
            s.advance(ms).unwrap();
            let c = s.snapshot();
            (c.rgba[4], c.rgba[0])
        };
        let a = at(&mut s, 128);
        let b = at(&mut s, 400);
        let c = at(&mut s, 1000);
        (a, b, c)
    };
    let (a, b, c) = run(true);
    assert!((60..200).contains(&a.0), "{a:?}");
    assert!(b.0 >= 253 && b.1 == 0, "{b:?}");
    assert_eq!(c, (0, 0));
    assert_eq!(run(false).1, (0, 0));
}

#[test]
fn achievements_go_through_common_dat() {
    let mut a = Asm::new();
    a.engine(0x37, &[S("実績解除 ID01")]);
    a.quit();
    let mut s = session(&a, assets());
    s.run_until_blocked(1000).unwrap();
    // every database entry is written, in file order, locked ones as 0
    let c = s.save_common();
    let list: Vec<(Vec<u8>, u32)> = c
        .unlock
        .clone()
        .unwrap()
        .into_iter()
        .map(|e| (e.name, e.value))
        .collect();
    assert_eq!(list, [(b"ID00".to_vec(), 0), (b"ID01".to_vec(), 1)]);
    let bytes = c.write();
    let layout = s.common_layout_for(&bytes).unwrap();
    assert!(layout.unlock);
    let back = bsxx_format::save::CommonSave::read(&bytes, &layout).unwrap();
    // load: only value 1 counts, unknown ids are dropped, the last wins
    let mut c2 = back.clone();
    let u = c2.unlock.as_mut().unwrap();
    u[0].value = 1;
    u[1].value = 2;
    u.push(bsxx_format::save::UnlockEntry {
        name: b"ID99".to_vec(),
        value: 1,
    });
    let mut t = session(&a, assets());
    t.load_common(&c2).unwrap();
    assert_eq!(t.achievements(), ["ID00".to_string()]);
    t.load_common(&back).unwrap();
    assert_eq!(t.achievements(), ["ID01".to_string()]);
}

#[test]
fn the_bgm_selector_swaps_the_name_and_restarts_the_track() {
    use bsxx_audio::{Class, MemoryFiles, Sound};
    const TONE: &[u8] = include_bytes!("../../../bsxx-audio/tests/data/tone-mono.ogg");
    let mut m = assets();
    m.files.insert(
        "bsxx.cfg".into(),
        format!("{CFG}bgmselect db = bgm_select\n").into_bytes(),
    );
    m.add_script(
        "bgm_select",
        "{ set: [ ;\tmode0, mode1\n [\"bgm07\", \"bgm13\"] [\"bgm08\"] [\"bgm09\", 5] ] }",
    );
    let mut a = Asm::new();
    a.engine(0x2C, &[I(0), S("bgm07")]);
    a.message("x");
    let mut s = session(&a, m);
    let mut f = MemoryFiles::new();
    for n in ["bgm07", "bgm13"] {
        f.insert(Class::Bgm, n, TONE);
    }
    s.set_sound(Sound::new(Box::new(f), 8000));
    s.run_until_blocked(1000).unwrap();
    let playing = |s: &Session| {
        s.sound()
            .unwrap()
            .mixer()
            .tracks()
            .iter()
            .filter(|t| !t.fading_out)
            .map(|t| t.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(playing(&s), ["bgm07"]);
    // The config screen stores the selector and pushes it: the same
    // request now plays the mapped name, the requested one stays saved.
    s.options.bgm_selector = 1;
    let o = s.options.clone();
    crate::screens::config::push_volumes(&o, s.sound_mut().unwrap());
    assert_eq!(playing(&s), ["bgm13"]);
    assert_eq!(s.sound().unwrap().bgm_name(), Some("bgm07"));
    // A name without a usable entry plays unchanged.
    s.sound_mut().unwrap().bgm_play(0, "bgm08");
    assert_eq!(s.sound().unwrap().bgm_name(), Some("bgm08"));
    s.options.bgm_selector = 0;
    let o = s.options.clone();
    crate::screens::config::push_volumes(&o, s.sound_mut().unwrap());
    assert_eq!(playing(&s), ["bgm13"]);
}

#[test]
fn a_background_colours_the_characters() {
    let make = || {
        let mut m = assets();
        let cfg = "[main window]\n[bu color adjustment]\nbg01a = *0xff80ff00\n";
        m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
        m.add("bu01f0011a", solid(W, H, [200, 100, 50, 255]));
        m
    };
    fn bu(a: &mut Asm) {
        a.engine(0x1E, &[S("bu01f0011a11"), I(3)]);
    }
    let run = |a: &Asm| {
        let mut s = session(a, make());
        s.run_until_blocked(1000).unwrap();
        let p = s.layers.slots[1].picture.clone().unwrap();
        (
            p.parts[0].rgba[..4].to_vec(),
            s.save_slot().layers.unwrap().colour,
        )
    };
    // the background's own colour
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg01a"), I(1)]);
    bu(&mut a);
    a.quit();
    let (px, saved) = run(&a);
    assert_eq!(px, [100, 99, 0, 255]);
    assert_eq!(saved.background, ('*' as u32, 0xff80_ff00));
    // the script's wins, and stays over the next background
    let mut a = Asm::new();
    a.engine(0x37, &[S("color adjustment +0xff010203")]);
    a.engine(0x1E, &[S("bg01a"), I(1)]);
    bu(&mut a);
    a.quit();
    assert_eq!(run(&a).0, [200, 101, 52, 255]);
    // off, and a background without an entry
    for (cmd, bg) in [
        ("color adjustment off", "bg01a"),
        ("color adjustment on", "bg03"),
    ] {
        let mut a = Asm::new();
        a.engine(0x37, &[S(cmd)]);
        a.engine(0x1E, &[S(bg), I(1)]);
        bu(&mut a);
        a.quit();
        assert_eq!(run(&a).0, [200, 100, 50, 255]);
    }
}

#[test]
fn sync_shows_messages_together() {
    let mut a = Asm::new();
    a.engine(0x37, &[S("sync 2")]);
    a.message("one");
    a.message("two");
    a.message("three");
    let mut s = session(&a, assets());
    s.run_until_blocked(1000).unwrap();
    // The first does not wait; the group waits at its last.
    let texts = |s: &mut Session| -> Vec<String> {
        s.take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Message { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    };
    assert_eq!(texts(&mut s), ["one", "two"]);
    assert_eq!(s.wait, Wait::Message);
    s.click();
    s.run_until_blocked(1000).unwrap();
    assert_eq!(texts(&mut s), ["three"]);
    assert_eq!(s.wait, Wait::Message);
}

#[test]
fn layer_count_and_clear_commands() {
    let mut a = Asm::new();
    a.variables.push("r".into());
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x24, &[I(0), I(0), I(0)]);
    a.engine(0x24, &[I(1), I(0), I(0)]);
    a.engine(0x37, &[S("get object count #r")]);
    a.engine(0x37, &[S("clear object 2 - 1")]);
    a.engine(0x37, &[S("clear object 0")]);
    a.engine(0x37, &[S("forced LayerAction")]);
    a.message("m");
    let mut s = session(&a, assets());
    s.vm.variables = vec![-1; 4];
    s.run_until_blocked(1000).unwrap();
    assert_eq!(s.vm.variables[0], 3);
    assert_eq!(s.layers.len(), 1);
    assert_eq!(s.action_level, 1);
}

#[test]
fn pcall_gives_a_label_its_values() {
    let mut a = Asm::new();
    a.variables.push("r".into());
    a.engine(0x37, &[S("pcall sub 2 + 3")]);
    a.message("back");
    a.quit();
    a.label("sub");
    a.message("called");
    a.code.push(0x0A);
    let mut m = assets();
    let cfg = "[pcall parameter]\nsub = #r\n";
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    let mut s = session(&a, m);
    s.vm.variables = vec![-1; 4];
    s.run_until_blocked(1000).unwrap();
    assert_eq!(s.vm.variables[0], 5);
    assert_eq!(s.message.as_ref().unwrap().1, "called");
    s.click();
    s.run_until_blocked(1000).unwrap();
    assert_eq!(s.message.as_ref().unwrap().1, "back");
}

#[test]
fn pan_keeps_one_side_per_character() {
    let mut a = Asm::new();
    a.engine(0x37, &[S("pan L02")]);
    a.engine(0x37, &[S("pan R01")]);
    a.engine(0x37, &[S("pan R02")]);
    a.engine(0x37, &[S("pan X02")]);
    a.message("m");
    a.engine(0x37, &[S("pan off")]);
    a.message("n");
    let mut s = session(&a, assets());
    s.run_until_blocked(1000).unwrap();
    let key = |t: &str| {
        let u: Vec<u16> = t.encode_utf16().collect();
        [u[0], u[1]]
    };
    assert_eq!(s.pans, [(key("01"), 1.0), (key("02"), 1.0)]);
    s.click();
    s.run_until_blocked(1000).unwrap();
    assert!(s.pans.is_empty());
}
