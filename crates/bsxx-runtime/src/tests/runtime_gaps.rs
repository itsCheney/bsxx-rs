//! The name macros, the message face, the view's look-at mode and the
//! `is animeted` command, on tiny synthetic data.

use super::*;

fn utf16z_bytes(s: &str) -> Vec<u8> {
    utf16z(s)
}

fn ini(given: &str, family: &str) -> Vec<u8> {
    ["ID@X", "title", given, family]
        .iter()
        .flat_map(|s| utf16z_bytes(s))
        .collect()
}

fn messages(s: &mut Session) -> Vec<(Option<String>, String)> {
    let mut out = Vec::new();
    loop {
        let stop = s.run_until_blocked(10_000).unwrap();
        for e in s.take_events() {
            if let Event::Message { name, text } = e {
                out.push((name, text));
            }
        }
        if stop != Stop::Message {
            break;
        }
        s.click();
    }
    out
}

#[test]
fn name_macros_are_replaced_in_text_and_speaker() {
    let mut a = Asm::new();
    a.message_with("hi \\A\\B\\n!", "\\B", None);
    a.message("plain \\n \\x");
    a.quit();
    let mut m = MemAssets::new();
    m.files.insert("bsxx.ini".into(), ini("Taro", "Yamada"));
    let mut s = session(&a, m);
    let got = messages(&mut s);
    assert_eq!(
        got,
        vec![
            (Some("Taro".to_string()), "hi YamadaTaro\\n!".to_string()),
            (None, "plain \\n \\x".to_string()),
        ]
    );
    assert_eq!(s.message.as_ref().unwrap().1, "plain \\n \\x");
}

#[test]
fn name_macros_use_the_defaults_without_an_ini() {
    let mut a = Asm::new();
    a.message_with("\\B", "\\A", None);
    a.quit();
    let mut s = session(&a, MemAssets::new());
    let got = messages(&mut s);
    assert_eq!(got[0].1, "名前");
    assert_eq!(got[0].0.as_deref(), Some("苗字"));
}

const FACE_CFG: &str = "[default font]\nsize = 12\nwidth = 10\nheight = 12\nline length = 5\n\
eudcfontface = none.ttf\n[message window]\nbase window = base\nbase pos = 0, 2\nspeed = 100\n\
text = 1, 1, 6, 3\nface pos = 1, 1\n";

fn face_session() -> Session {
    let mut a = Asm::new();
    a.engine(0x26, &[I(0), I(1)]);
    a.message_with("", "n", Some("face1"));
    a.message_with("", "n", None);
    a.message_with("", "n", Some("nothere"));
    a.quit();
    let mut m = MemAssets::new();
    m.files
        .insert("bsxx.cfg".into(), FACE_CFG.as_bytes().to_vec());
    m.add("base", solid(W, 2, [255, 0, 0, 255]));
    m.add("face1", solid(2, 1, [0, 0, 255, 255]));
    session(&a, m)
}

#[test]
fn the_face_sits_at_face_pos_on_the_window_and_goes_with_the_message() {
    let mut s = face_session();
    // A white colour leaves the picture's own colours.
    s.options.window_color = [255; 4];
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    let c = s.snapshot();
    // The window is at y 2; the face at (1, 1) from its corner.
    assert!(px(&c, 1, 3)[2] > 240 && px(&c, 1, 3)[0] < 10);
    assert!(px(&c, 2, 3)[2] > 240);
    assert!(px(&c, 3, 3)[0] > 240);
    assert!(px(&c, 1, 2)[0] > 240);
    // The next message has none.
    s.click();
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(px(&s.snapshot(), 1, 3)[0] > 240);
    // A face that is not found leaves the window plain and is reported.
    s.click();
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(px(&s.snapshot(), 1, 3)[0] > 240);
    assert!(s
        .take_events()
        .iter()
        .any(|e| matches!(e, Event::Unsupported(t) if t.contains("face"))));
}

#[test]
fn a_face_is_drawn_again_after_a_load() {
    let mut s = face_session();
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    let mut t = face_session();
    t.vm.pc = s.vm.pc;
    t.vm.message_ring = s.vm.message_ring.clone();
    t.after_load(&[0, 0, 0]);
    assert!(px(&t.snapshot(), 1, 3)[2] > 240);
}

fn animated(cfg: &str, n: i32, tweak: impl FnOnce(&mut Session)) -> i32 {
    let mut a = Asm::new();
    a.variables.push("result".into());
    a.engine(0x37, &[S(&format!("is animeted #result , {n}"))]);
    a.quit();
    let mut m = MemAssets::new();
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    let mut s = session(&a, m);
    s.vm.variables = vec![7; 4];
    tweak(&mut s);
    s.run_until_blocked(1000).unwrap();
    s.vm.variables[0]
}

#[test]
fn is_animeted_answers_from_the_action_switches() {
    let cfg = "[main window]\nforced anime level = 5\n";
    // All switches on: animated.
    assert_eq!(animated(cfg, 1, |_| {}), 1);
    // The bit of that level off: not animated, but only below the forced
    // level.
    let off = |s: &mut Session| {
        s.options.effects = crate::screens::config::FX_ALL;
        s.options.layer_actions = !(1 << 1);
    };
    assert_eq!(animated(cfg, 1, off), 0);
    assert_eq!(animated(cfg, 2, off), 1);
    assert_eq!(animated(cfg, 7, |s| s.options.layer_actions = 0), 1);
    // The master switch off cuts every level below the forced one.
    assert_eq!(animated(cfg, 3, |s| s.options.effects = 0), 0);
    assert_eq!(animated(cfg, 5, |s| s.options.effects = 0), 1);
    // Level 0 is also cut while skipping.
    assert_eq!(animated(cfg, 0, |_| {}), 1);
    assert_eq!(animated(cfg, 0, |s| s.skip = true), 0);
    // A negative level is never below the forced one.
    assert_eq!(animated(cfg, -1, |s| s.options.effects = 0), 1);
}

#[test]
fn is_animeted_forced_level_defaults_to_one() {
    assert_eq!(animated("", 0, |s| s.options.layer_actions = 0), 0);
    assert_eq!(animated("", 1, |s| s.options.layer_actions = 0), 1);
}

fn view_session(cfg: &str, tail: impl FnOnce(&mut Asm)) -> Session {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x1E, &[S("bu01u0011a11"), I(3)]);
    tail(&mut a);
    a.quit();
    let mut m = MemAssets::new();
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    m.scripts.insert(
        "camera_position".into(),
        b"{ bg: [30, 20], flat: [0, 0], bu01ua: [\"40\", 25.5] }".to_vec(),
    );
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    session(&a, m)
}

const CAMERA_CFG: &str = "[main window]\ncamera pos db = camera_position\n";

#[test]
fn view_mode_zero_looks_at_the_anchor_of_a_layer() {
    let mut s = view_session(CAMERA_CFG, |a| {
        a.engine(0x2A, &[I(0), I(0), I(0), I(0)]);
    });
    s.run_until_blocked(1000).unwrap();
    // A plain picture has no name to look up, whatever the table lists.
    assert_eq!(s.view_offset(), (0, 0));
    // A character picture is looked up by its six character key (read
    // from the end here).
    let mut s = view_session(CAMERA_CFG, |a| {
        a.engine(0x2A, &[I(0), I(0), I(-1), I(0)]);
    });
    s.run_until_blocked(1000).unwrap();
    assert_eq!(s.view_offset(), (-40, -25));
}

#[test]
fn view_mode_zero_without_an_entry_or_a_layer_goes_to_the_origin() {
    // A listed origin is dropped, a missing layer has no name.
    let mut s = view_session(CAMERA_CFG, |a| {
        a.engine(0x2A, &[I(1), I(0), I(5), I(5)]);
        a.engine(0x2A, &[I(0), I(0), I(9), I(0)]);
    });
    s.run_until_blocked(1000).unwrap();
    assert_eq!(s.view_offset(), (0, 0));
    // No table in the cfg: every anchor is the origin.
    let mut s = view_session("", |a| {
        a.engine(0x2A, &[I(1), I(0), I(5), I(5)]);
        a.engine(0x2A, &[I(0), I(0), I(0), I(0)]);
    });
    s.run_until_blocked(1000).unwrap();
    assert_eq!(s.view_offset(), (0, 0));
}

#[test]
fn view_mode_zero_waits_for_the_move_when_asked() {
    let mut s = view_session(CAMERA_CFG, |a| {
        a.engine(0x2A, &[I(0), I(10), I(-1), I(1)]);
    });
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Time);
    assert_eq!(s.wait, Wait::Effects);
    // Without the flag the script goes on.
    let mut s = view_session(CAMERA_CFG, |a| {
        a.engine(0x2A, &[I(0), I(10), I(-1), I(0)]);
    });
    assert_ne!(s.run_until_blocked(100).unwrap(), Stop::Time);
}
