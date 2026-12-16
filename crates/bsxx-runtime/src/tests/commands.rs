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
