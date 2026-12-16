//! Hiding the windows with the right button, the status screen's ways in,
//! and the view shift of tall character pictures. Synthetic pictures.

use super::*;
use crate::screens::{Input, KeyCode};

const CFG: &str = "[status screen]\nlayout = lay\n\
    [free-sight screen]\nmode = 1\nfixed position = 1+4, 2+4, 3+4\n";
const LAYOUT: &str = "{ base: \"sbase\" layout: { inventory: { base: \"sbase\" slot: [] } } }";

fn session_with(cfg: &str, layout: bool) -> Session {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.label("prologue");
    a.message("one");
    a.message("two");
    a.quit();
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    m.add("sbase", solid(W, H, [0, 0, 9, 255]));
    m.add("bu01u0011a", solid(W, 3 * H, [7, 0, 0, 255]));
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    if layout {
        m.add_script("lay", LAYOUT);
    }
    session(&a, m)
}

fn at_message(cfg: &str, layout: bool) -> Session {
    let mut s = session_with(cfg, layout);
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    s
}

#[test]
fn the_right_button_hides_the_windows_until_a_click() {
    let mut s = at_message(CFG, true);
    assert!(!s.windows_hidden());
    s.input(Input::RightDown(1, 1));
    assert!(s.windows_hidden());
    // A click only shows them again, and the message stays.
    assert!(s.click());
    assert!(!s.windows_hidden());
    assert_eq!(s.wait, Wait::Message);
    // Tab does the same as the button; a second one shows them.
    s.input(Input::Key(KeyCode::Tab));
    assert!(s.windows_hidden());
    s.input(Input::Key(KeyCode::Tab));
    assert!(!s.windows_hidden());
    // The next click ends the message.
    assert!(s.click());
    assert_eq!(s.wait, Wait::None);
}

#[test]
fn the_right_button_stops_auto_and_skip_first() {
    let mut s = at_message(CFG, true);
    s.auto = true;
    s.input(Input::RightDown(1, 1));
    assert!(!s.auto);
    assert!(!s.windows_hidden());
    s.input(Input::RightDown(1, 1));
    assert!(s.windows_hidden());
}

#[test]
fn the_right_button_clears_skip_and_still_hides() {
    let mut s = at_message(CFG, true);
    s.skip = true;
    s.input(Input::RightDown(1, 1));
    assert!(!s.skip);
    assert!(s.windows_hidden());
}

#[test]
fn a_click_at_a_message_stops_auto_and_does_not_advance() {
    let mut s = at_message(CFG, true);
    s.auto = true;
    s.skip = true;
    assert!(s.click());
    assert!(!s.auto && !s.skip);
    assert_eq!(s.wait, Wait::Message);
    assert!(s.click());
    assert_eq!(s.wait, Wait::None);
}

#[test]
fn f6_opens_the_status_screen() {
    let mut s = at_message(CFG, true);
    s.input(Input::Key(KeyCode::Other(0x75)));
    assert_eq!(s.screen_names(), ["status"]);
    // The screen covers the scene and the right button closes it.
    assert!(px(&s.snapshot(), 1, 1)[2].abs_diff(9) <= 1);
    s.input(Input::RightDown(1, 1));
    assert!(s.screen_names().is_empty());
}

#[test]
fn f6_without_a_layout_only_hides_the_windows() {
    let mut s = at_message(CFG, false);
    s.auto = true;
    s.input(Input::Key(KeyCode::Other(0x75)));
    assert!(s.screen_names().is_empty());
    assert!(s.windows_hidden());
    assert!(!s.auto);
    assert!(s.click());
    assert!(!s.windows_hidden());
}

#[test]
fn the_status_key_needs_a_wait_and_no_replay() {
    let mut s = session_with(CFG, true);
    s.input(Input::Key(KeyCode::Other(0x75)));
    assert!(s.screen_names().is_empty() && !s.windows_hidden());
}

#[test]
fn the_view_moves_tall_pictures_only() {
    let mut s = session_with(CFG, false);
    s.load_layer(1, "bg", 0, 0);
    s.load_layer(3, "bu01u0011a11", 0, 0);
    s.commit(0, 0, None);
    let tall = s.layers.find_name("bu01u0011a11").unwrap();
    let bg = s.layers.find_name("bg").unwrap();
    // Face preset (the default): the screen height minus the fixed value.
    s.apply_tall_view();
    assert_eq!(s.layers.slots[tall].view_y, H as i32 - 5);
    assert_eq!(s.layers.slots[bg].view_y, 0);
    s.options.dress.view[1] = 2;
    s.apply_tall_view();
    assert_eq!(s.layers.slots[tall].view_y, H as i32 - 7);
    // The free position scrolls by a share of the picture's extra height.
    s.options.dress.view = [0.5f32.to_bits(), 3];
    s.apply_tall_view();
    assert_eq!(s.layers.slots[tall].view_y, -(H as i32));
    // The product is floored (12 * 0.3 = 3.6 gives 3).
    s.options.dress.view = [0.3f32.to_bits(), 3];
    s.apply_tall_view();
    assert_eq!(s.layers.slots[tall].view_y, -3);
    // Without the mode nothing moves.
    let mut t = session_with("[free-sight screen]\nmode = 0\n", false);
    t.load_layer(3, "bu01u0011a11", 0, 0);
    t.apply_tall_view();
    assert_eq!(t.layers.slots[0].view_y, 0);
}

#[test]
fn a_character_line_replaces_the_default_view_positions() {
    let cfg = "[free-sight screen]\nmode = 1\nfixed position = 1, 2, 3\n\
        fixed position01a = 10, 20, 30\nfixed position01c = 40, 50, 60\n";
    let mut s = session_with(cfg, false);
    s.load_layer(3, "bu01u0011a11", 0, 0);
    let t = s.layers.find_name("bu01u0011a11").unwrap();
    s.apply_tall_view();
    assert_eq!(s.layers.slots[t].view_y, H as i32 - 10);
    s.options.dress.view[1] = 2;
    s.apply_tall_view();
    assert_eq!(s.layers.slots[t].view_y, H as i32 - 30);
    // A letter outside the pose signature is not read, so the default
    // applies.
    let cfg = "[free-sight screen]\nmode = 1\nfixed position = 1, 2, 3\n\
        fixed position01d = 40, 50, 60\npose signature = ab\n";
    let mut s = session_with(cfg, false);
    s.load_layer(3, "bu01u0011d11", 0, 0);
    s.apply_tall_view();
    let t = s.layers.find_name("bu01u0011d11").unwrap();
    assert_eq!(s.layers.slots[t].view_y, H as i32 - 1);
}

#[test]
fn status_slots_follow_the_hash_variables() {
    let mut a = Asm::new();
    a.variables.push("#status_ch01".into());
    a.label("prologue");
    a.message("one");
    a.quit();
    let mut m = MemAssets::new();
    m.add("sbase", solid(W, H, [0, 0, 0, 0]));
    m.add("slot", solid(W, H, [0, 90, 0, 255]));
    m.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    m.add_script(
        "lay",
        "{ layout: { inventory: { base: \"sbase\" slot: [\
         { name:\"slot\", pos:[0,0], condition:\"#status_ch01 == 2\" } ] } } }",
    );
    let mut s = session(&a, m);
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    s.input(Input::Key(KeyCode::Other(0x75)));
    assert_eq!(s.screen_names(), ["status"]);
    assert_eq!(px(&s.snapshot(), 1, 1)[1], 0);
    s.vm.variables[0] = 2;
    assert!(px(&s.snapshot(), 1, 1)[1].abs_diff(90) <= 1);
}

fn windows_session(cfg: &str, script: impl FnOnce(&mut Asm)) -> Session {
    let mut a = Asm::new();
    script(&mut a);
    a.quit();
    let mut m = MemAssets::new();
    m.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    session(&a, m)
}

#[test]
fn a_message_shows_the_hidden_message_window_and_its_followers() {
    let cfg = "[follow window view]\nmesg = game\n";
    let mut s = windows_session(cfg, |a| {
        for w in 0..3 {
            a.engine(0x26, &[I(w), I(0)]);
        }
        a.message("one");
    });
    assert_eq!(s.windows, [false; 4]);
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    // The information window is not a follower and stays hidden.
    assert_eq!(s.windows, [true, true, false, false]);
}

#[test]
fn window_show_carries_the_followers_along() {
    let cfg = "[follow window view]\nmesg = game\n";
    let mut s = windows_session(cfg, |a| {
        a.engine(0x26, &[I(0), I(1)]);
        a.engine(0x26, &[I(2), I(1)]);
        a.engine(0x26, &[I(0), I(0)]);
        a.message("one");
    });
    // Run to the end of the script: the message shows the pair again.
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert_eq!(s.windows, [true, true, true, false]);

    // Without the section a message still shows its own window only.
    let mut s = windows_session("", |a| {
        a.engine(0x26, &[I(1), I(1)]);
        a.message("one");
    });
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert_eq!(s.windows, [true, true, false, false]);
}
