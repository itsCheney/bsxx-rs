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
    // The script shows the dim frame; moving over it leaves it.
    let p = s.layers.find_name("b3").unwrap();
    s.layers.slots[p].frame = 2;
    s.input(Input::Move(1, 1));
    s.input(Input::Move(7, 5));
    assert_eq!(s.layers.slots[p].frame, 2);
    s.commit(0, 0, None);
    assert!(is_color(px(&s.snapshot(), 1, 0), 2));
    // The cell is 2 pixels high: below it is no hit.
    s.vm.variables[0] = 0;
    s.input(Input::Move(1, 3));
    assert_eq!(s.vm.variables[0], 0);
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
    assert_eq!(s.windows, [false; 4]);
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
