//! The game menu buttons and the information window, with synthetic
//! pictures.

use super::*;
use crate::screens::Input;

const CFG: &str = "[system button]\nauto ex = abtn, 4, 1, 2, game\n\
    hold menu = hbtn, 4, 3, 2, game\n\
    [game menu]\nbase pos = 0, 2\nsync button pos = 1\n\
    [information window]\nbase = ibase\nbase pos = 0, 0\n\
    date = #day\nday no = dno, 10, 1, 0\nday no offset = -2\n";

fn menu_session() -> Session {
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    m.add("ibase", solid(2, 1, [0, 0, 9, 255]));
    m.add("abtn", solid(2, 8, [1, 1, 1, 255]));
    m.add("hbtn", solid(2, 8, [2, 2, 2, 255]));
    m.add("dno", solid(2, 20, [3, 3, 3, 255]));
    m.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    let mut a = Asm::new();
    a.label("prologue");
    a.quit();
    let mut s = session(&a, m);
    s.windows[1] = true;
    s
}

#[test]
fn buttons_toggle_auto_and_hold() {
    let mut s = menu_session();
    assert!(s.menu_hit(1, 2 + 2));
    assert!(!s.menu_hit(6, 6));
    // Auto: the press is the click.
    s.input(Input::Down(1, 4));
    s.input(Input::Up(1, 4));
    assert!(s.auto);
    s.input(Input::Down(1, 4));
    s.input(Input::Up(1, 4));
    assert!(!s.auto);
    // A press elsewhere does nothing, and neither does a release.
    s.input(Input::Down(6, 6));
    s.input(Input::Up(1, 4));
    assert!(!s.auto);
    // Hold starts on and goes off.
    assert_eq!(s.menu_lamps()[2], 1);
    s.input(Input::Down(3, 4));
    s.input(Input::Up(3, 4));
    assert_eq!(s.menu_lamps()[2], 0);
}

#[test]
fn hidden_menu_has_no_buttons() {
    let mut s = menu_session();
    s.windows[1] = false;
    assert!(!s.menu_hit(1, 4));
}

#[test]
fn kind_two_loaded_with_a_place() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x1F, &[S("strip"), I(2), I(3), I(2)]);
    a.label("prologue");
    a.quit();
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [0, 0, 0, 255]));
    m.add("strip", solid(2, 1, [9, 9, 9, 255]));
    let mut s = session(&a, m);
    s.run_until_blocked(1000).ok();
    let p = s.layers.find_name("strip").expect("layer");
    assert_eq!((s.layers.slots[p].x, s.layers.slots[p].y), (3, 2));
}
