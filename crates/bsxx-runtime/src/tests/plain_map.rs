//! The plain map phase (`system "map"`), on tiny synthetic data: a screen
//! of 8 x 6 pixels, two places (left and right half), three characters.

use super::*;
use crate::picture::{HitMask, IndexMap};
use crate::screens::{Input, KeyCode};

const BLUE: [u8; 4] = [0, 0, 255, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// Whether a pixel is the colour, give or take what the alpha blend of a
/// solid picture loses.
fn is(p: [u8; 4], c: [u8; 4]) -> bool {
    p.iter().zip(c).all(|(&a, b)| a.abs_diff(b) <= 3)
}

fn cfg(extra: &str) -> String {
    format!(
        "[map phase]\noutsource = map.dat\nbase = base\nbase over = over\nbase on = on\n\
         hit table = hit\nplase_1 = pl, 1, 0, 0\nplase_2 = pl, 1, 0, 0\n\
         next time = nt, 4, 0, 5\ndate = #day\nday sp border = 1000\n\
         time range0 = 1, 1\nbase by time0 = base2\nbase over by time0 = over\n\
         base on by time0 = on\n{extra}"
    )
}

/// A map.dat: time zones 0 and 1; places 0 (at 0,0) and 1 (at 4,0); the
/// characters are 1 (place 1 at both times), 2 (place 1 at time 0, place 2
/// at time 1) and 3 (place 2).
fn map_dat() -> Vec<u8> {
    let mut v = b"BSX MAP INFO r3\0#time\0".to_vec();
    v.push(2);
    v.extend(0i32.to_le_bytes());
    v.extend(1i32.to_le_bytes());
    v.push(2);
    v.extend(b"null\0ic\0");
    v.push(2);
    for x in [0i16, 4] {
        v.push(0);
        v.extend(x.to_le_bytes());
        v.extend(0i16.to_le_bytes());
        // row 1: one offset; row 2: two offsets
        v.push(3);
        for (dx, dy) in [(0, 0), (0, 2), (2, 2)] {
            v.extend(i32::to_le_bytes(dx));
            v.extend(i32::to_le_bytes(dy));
        }
    }
    v.push(3);
    for (var, cells) in [
        ("1", [[1u8, 2], [1, 2]]),
        ("2", [[1, 2], [2, 2]]),
        ("3", [[2, 2], [2, 2]]),
    ] {
        v.extend(format!("#lv{var}\0#gone{var}\0").bytes());
        v.push(2);
        v.extend(0i32.to_le_bytes());
        v.push(2);
        v.extend(cells.concat());
        v.extend(100i32.to_le_bytes());
        v.push(0);
    }
    v.push(2);
    v.extend(b"#result\0#other\0");
    v
}

fn assets(extra: &str) -> MemAssets {
    let mut m = MemAssets::new();
    m.add("bg", solid(W, H, [9, 9, 9, 255]));
    m.add("base", solid(W, H, BLUE));
    m.add("base2", solid(W, H, [0, 90, 90, 255]));
    m.add("over", solid(W, H, RED));
    m.add("on", solid(W, H, GREEN));
    m.add("pl", solid(1, 1, WHITE));
    // Two frames of 1 x 1: yellow, cyan.
    let mut ic = solid(1, 2, [255, 255, 0, 255]);
    ic.parts[0].rgba[4..].copy_from_slice(&[0, 255, 255, 255]);
    m.add("ic", ic);
    m.add("nt", solid(1, 4, [1, 2, 3, 255]));
    // Left half is place 0, right half place 1.
    let idx = (0..W * H).map(|i| u8::from(i % W >= 4)).collect();
    m.index_maps.insert(
        "hit".into(),
        IndexMap {
            width: W,
            height: H,
            idx,
        },
    );
    m.masks.insert(
        "nt_hit".into(),
        HitMask {
            width: 1,
            height: 1,
            hit: vec![true],
        },
    );
    m.files.insert("map.dat".into(), map_dat());
    m.files.insert("bsxx.cfg".into(), cfg(extra).into_bytes());
    m
}

fn script() -> Asm {
    let mut a = Asm::new();
    for v in [
        "time", "day", "result", "other", "lv1", "gone1", "lv2", "gone2", "lv3", "gone3",
    ] {
        a.variables.push(v.into());
    }
    a.engine(0x1E, &[S("bg"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x37, &[S("map")]);
    a.message("after");
    a.quit();
    a
}

const TIME: usize = 0;
const DAY: usize = 1;
const RESULT: usize = 2;
const OTHER: usize = 3;

fn mapped(extra: &str) -> Session {
    let mut s = session(&script(), assets(extra));
    s.vm.variables = vec![0; 12];
    s.vm.variables[RESULT] = 77;
    s.vm.variables[OTHER] = 77;
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    s
}

fn click(s: &mut Session, x: i32, y: i32) {
    s.input(Input::Move(x, y));
    s.input(Input::Down(x, y));
    s.input(Input::Up(x, y));
}

#[test]
fn the_phase_begins_with_minus_one_and_a_fade() {
    let mut s = mapped("");
    assert!(s.plain_map_active());
    assert!(!s.map_active());
    assert_eq!(s.vm.variables[RESULT], -1);
    assert_eq!(s.vm.variables[OTHER], -1);
    // The fade starts from the scene and ends on the map.
    assert!(is(px(&s.snapshot(), 2, 2), [9, 9, 9, 255]));
    s.advance(600).unwrap();
    assert!(is(px(&s.snapshot(), 2, 2), BLUE));
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Map);
}

#[test]
fn the_place_under_the_pointer_is_lit_and_shows_its_characters() {
    let mut s = mapped("");
    s.advance(600).unwrap();
    // At time 0 characters 1 and 2 stand at place 1 (the left half).
    s.input(Input::Move(1, 3));
    let c = s.snapshot();
    assert!(is(px(&c, 1, 4), RED));
    assert!(is(px(&c, 6, 4), BLUE));
    // The place's picture at (0, 0); the icons at the offsets of row 2.
    assert!(is(px(&c, 0, 0), WHITE));
    assert!(is(px(&c, 0, 2), [255, 255, 0, 255]));
    assert!(is(px(&c, 2, 2), [255, 255, 0, 255]));
    // Leaving puts the base back.
    s.input(Input::Move(5, 5));
    assert!(is(px(&s.snapshot(), 1, 4), BLUE));
    assert_eq!(s.vm.variables[RESULT], -1);
}

#[test]
fn a_place_with_nobody_does_nothing() {
    let mut s = session(&script(), assets(""));
    s.vm.variables = vec![0; 12];
    // Character 3, the only one on the right half, is gone.
    s.vm.variables[9] = 1;
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    s.advance(600).unwrap();
    click(&mut s, 5, 3);
    assert!(s.plain_map_active());
    // The place is lit all the same.
    assert!(is(px(&s.snapshot(), 6, 4), RED));
}

#[test]
fn the_choice_is_lit_by_on_and_a_click_on_the_icon_ends_the_phase() {
    let mut s = mapped("");
    s.advance(600).unwrap();
    // The right half: character 3 alone, not a forced selection.
    click(&mut s, 5, 3);
    assert!(s.plain_map_active());
    assert_eq!(s.vm.variables[RESULT], -1);
    s.input(Input::Move(5, 5));
    assert!(is(px(&s.snapshot(), 6, 4), [0, 255, 0, 255]));
    // The icon sits at the place's offset (0, 0); lit while pointed at.
    s.input(Input::Move(4, 0));
    assert!(is(px(&s.snapshot(), 4, 0), [0, 255, 255, 255]));
    // A click elsewhere on the place does nothing.
    click(&mut s, 6, 4);
    assert!(s.plain_map_active());
    click(&mut s, 4, 0);
    assert!(!s.plain_map_active());
    assert_eq!(s.vm.variables[RESULT], 3);
    assert_eq!(s.vm.variables[OTHER], -1);
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
}

#[test]
fn the_back_key_leaves_the_choice_and_the_second_icon_is_character_two() {
    let mut s = mapped("");
    s.advance(600).unwrap();
    click(&mut s, 1, 3);
    // Two characters: the icons are at (0, 2) and (2, 2).
    s.input(Input::Key(KeyCode::Other(0x42)));
    // Back at the places: the lit place follows the pointer again.
    s.input(Input::Move(1, 3));
    assert!(is(px(&s.snapshot(), 1, 4), RED));
    click(&mut s, 1, 3);
    click(&mut s, 3, 5);
    assert!(
        s.plain_map_active(),
        "a click away from the icons is nothing"
    );
    click(&mut s, 2, 2);
    assert!(!s.plain_map_active());
    assert_eq!(s.vm.variables[RESULT], 2);
}

#[test]
fn the_right_button_leaves_the_choice_like_the_back_key() {
    let mut s = mapped("");
    s.advance(600).unwrap();
    click(&mut s, 1, 3);
    s.input(Input::RightDown(1, 3));
    s.input(Input::Move(1, 3));
    assert!(s.plain_map_active());
    assert!(is(px(&s.snapshot(), 1, 4), RED));
    // Another key does not.
    click(&mut s, 1, 3);
    s.input(Input::Key(KeyCode::Other(0x43)));
    s.input(Input::Move(1, 3));
    assert!(is(px(&s.snapshot(), 1, 4), GREEN));
}

#[test]
fn an_icon_picture_that_is_not_found_fails_the_begin() {
    let mut m = assets("");
    m.pictures.remove("ic");
    let mut s = session(&script(), m);
    s.vm.variables = vec![0; 12];
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(!s.plain_map_active());
    assert!(s.unsupported.keys().any(|k| k.contains("icon picture")));
}

#[test]
fn a_forced_selection_takes_a_single_character_at_once() {
    let mut s = {
        let mut t = session(&script(), assets("forsed selection = 1\n"));
        t.vm.variables = vec![0; 12];
        assert_eq!(t.run_until_blocked(1000).unwrap(), Stop::Map);
        t
    };
    // The right half holds character 3 alone.
    click(&mut s, 5, 3);
    assert!(!s.plain_map_active());
    assert_eq!(s.vm.variables[RESULT], 3);
}

#[test]
fn the_gone_variable_and_the_stage_take_a_character_off_the_map() {
    let mut s = {
        let mut t = session(&script(), assets("forsed selection = 1\n"));
        t.vm.variables = vec![0; 12];
        t.vm.variables[TIME] = 1;
        // Character 1 is gone; character 2 (place 2 at time 1) is not, and
        // character 3's story is over (100 or more).
        t.vm.variables[5] = 1;
        t.vm.variables[8] = 100;
        assert_eq!(t.run_until_blocked(1000).unwrap(), Stop::Map);
        t
    };
    // Place 0 is empty now.
    click(&mut s, 1, 3);
    assert!(s.plain_map_active());
    // Place 1 has character 2 alone.
    click(&mut s, 6, 3);
    assert!(!s.plain_map_active());
    assert_eq!(s.vm.variables[RESULT], 2);
}

#[test]
fn the_next_time_button_ends_the_phase_without_a_choice() {
    let mut s = mapped("");
    s.auto = true;
    s.advance(600).unwrap();
    s.input(Input::Move(0, 5));
    // Frame 1 (lit) of the button strip.
    assert!(is(px(&s.snapshot(), 0, 5), [1, 2, 3, 255]));
    click(&mut s, 0, 5);
    assert!(!s.plain_map_active());
    assert_eq!(s.vm.variables[RESULT], -1);
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
}

#[test]
fn skip_and_auto_are_stored_and_come_back() {
    let mut s = session(&script(), assets(""));
    s.vm.variables = vec![0; 12];
    s.auto = true;
    s.skip = false;
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    assert!(!s.auto);
    click(&mut s, 0, 5);
    assert!(s.auto);
}

#[test]
fn the_time_of_day_picks_the_base() {
    let mut s = session(&script(), assets(""));
    s.vm.variables = vec![0; 12];
    s.vm.variables[TIME] = 1;
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    s.advance(600).unwrap();
    assert!(is(px(&s.snapshot(), 2, 2), [0, 90, 90, 255]));
}

#[test]
fn the_day_is_drawn_as_digits() {
    let digits = "day no = digits, 10, 7, 0\nday no offset = -2\n";
    let mut m = assets(digits);
    // Ten frames of 1 x 1; frame k is (10 * k, 0, 0).
    let mut d = solid(1, 10, [0, 0, 0, 255]);
    for k in 0..10usize {
        d.parts[0].rgba[k * 4] = (10 * k) as u8;
    }
    m.add("digits", d);
    let mut s = session(&script(), m);
    s.vm.variables = vec![0; 12];
    s.vm.variables[DAY] = 12;
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    s.advance(600).unwrap();
    let c = s.snapshot();
    // The ones digit at x = 7, the tens digit two to the left.
    assert!(is(px(&c, 7, 0), [20, 0, 0, 255]));
    assert!(is(px(&c, 5, 0), [10, 0, 0, 255]));
    // A multiple of the border draws the special picture instead (none
    // here), so no digits.
    s.vm.variables[DAY] = 1000;
    assert!(is(px(&s.snapshot(), 7, 0), BLUE));
}

#[test]
fn a_map_that_cannot_be_set_up_lets_the_script_go_on() {
    // No map.dat.
    let mut m = assets("");
    m.files.remove("map.dat");
    let mut s = session(&script(), m);
    s.vm.variables = vec![0; 12];
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(s.unsupported.keys().any(|k| k.contains("map.dat")));
    // A time of day that map.dat does not list.
    let mut s = session(&script(), assets(""));
    s.vm.variables = vec![0; 12];
    s.vm.variables[TIME] = 5;
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(!s.plain_map_active());
}

#[test]
fn a_system_button_that_cannot_work_keeps_the_phase() {
    // The quick save needs the save folder; without it the button is
    // refused and the map stays.
    let mut s = session(&script(), assets("qsave button = nt, 4, 0, 4\n"));
    s.vm.variables = vec![0; 12];
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Map);
    click(&mut s, 0, 4);
    assert!(s.plain_map_active());
    assert!(s.unsupported.keys().any(|k| k.contains("save folder")));
}
