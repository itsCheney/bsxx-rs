//! Gauge tests on tiny pictures built in code.

use super::*;
use crate::picture::{MemAssets, Part, Picture, BLEND_ALPHA};
use crate::windows::DrawState;

const CFG: &str = "[extra window]\nbase = xbase\nbase pos = 8, 20\nsync button pos = 1\n\
desire = #a, #b\nsound = ping\nmax value = 150\nplay time = 500\n\
number font = digits, 10\nunit = unit, 2\n\
info1 = ic1, 1, 0, 2\ninfo1 bar = bar, 1, 46, 4\n\
info2 = ic2, 1, 0, 12\ninfo2 bar = bar, 1, 46, 14\n";

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const YELLOW: [u8; 4] = [255, 255, 0, 255];
const CYAN: [u8; 4] = [0, 255, 255, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// Frames of `w` x `fh` stacked vertically, one colour each.
fn strip(w: u32, fh: u32, colours: &[[u8; 4]]) -> Picture {
    let rgba: Vec<u8> = colours
        .iter()
        .flat_map(|c| c.repeat((w * fh) as usize))
        .collect();
    let h = fh * colours.len() as u32;
    Picture {
        width: w,
        height: h,
        parts: vec![Part {
            x: 0,
            y: 0,
            width: w,
            height: h,
            rgba,
            blend: BLEND_ALPHA,
            opacity: 255,
        }],
    }
}

/// The colour of digit `k` in the number font.
fn digit(k: u8) -> [u8; 4] {
    [100 + k * 10, 20, 20, 255]
}

fn windows_with(cfg: &str) -> Windows {
    let mut a = MemAssets::new();
    a.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    a.add("xbase", Picture::solid(120, 40, BLUE));
    a.add("ic1", Picture::solid(6, 6, GREEN));
    a.add("ic2", Picture::solid(6, 6, YELLOW));
    // 40 wide: the left half is red, the right half is not (to see which
    // side is cut).
    let mut bar = Picture::solid(40, 4, RED);
    for row in bar.parts[0].rgba.chunks_exact_mut(160) {
        for px in row[80..].chunks_exact_mut(4) {
            px.copy_from_slice(&[255, 128, 0, 255]);
        }
    }
    a.add("bar", bar);
    a.add("unit", strip(12, 3, &[YELLOW, CYAN]));
    let colours: Vec<[u8; 4]> = (0..10).map(digit).collect();
    a.add("digits", strip(8, 3, &colours));
    Windows::load(&mut a, (200, 100), Vec::new()).unwrap().0
}

fn windows() -> Windows {
    windows_with(CFG)
}

fn state(now: u64) -> DrawState<'static> {
    DrawState {
        now_ms: now,
        waiting_click: false,
        selecting: false,
        auto: false,
        shown: [false, false, false, true],
        buttons: &[],
        lamps: [0; 2],
        hold: [true; 4],
        counters: &[],
        day: None,
        time: None,
        window_color: [255; 4],
    }
}

fn draw(w: &Windows, now: u64) -> Canvas {
    let mut c = Canvas::new(200, 100);
    w.draw(&mut c, &state(now));
    c
}

fn px(c: &Canvas, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * c.width + x) * 4) as usize;
    c.rgba[i..i + 4].try_into().unwrap()
}

/// Opaque pixels drawn by the layer blend come out a little under 255.
fn is(p: [u8; 4], want: [u8; 4]) -> bool {
    (0..3).all(|c| (p[c] as i32 - want[c] as i32).abs() <= 3) && p[3] >= 250
}

/// Row 1's bar starts at (54, 24), row 2's at (54, 34): the window sits at
/// (8, 20) and the cfg gives (46, 4) and (46, 14). The bars are 4 high and the
/// number pictures 3, so the bottom row (`y` 27 and 37) is the bar alone.
fn bar_len(c: &Canvas, y: u32) -> u32 {
    (54..94)
        .take_while(|&x| {
            let p = px(c, x, y);
            is(p, RED) || is(p, [255, 128, 0, 255])
        })
        .count() as u32
}

#[test]
fn rows_are_hidden_until_they_get_a_value() {
    let w = windows();
    assert_eq!(w.gauge_vars(), ["#a", "#b"]);
    let c = draw(&w, 0);
    // The base is there, the icons and bars are not.
    assert!(is(px(&c, 10, 22), BLUE));
    assert!(is(px(&c, 60, 25), BLUE));
    assert!(!is(px(&c, 8, 22), GREEN));
}

#[test]
fn desire_with_the_window_shown_starts_from_zero_and_animates() {
    let mut w = windows();
    let s = w.gauge_command(&[75, 150], 1000, true, false, None);
    assert_eq!(s.wait_until, Some(1500));
    assert_eq!(s.sound.as_deref(), Some("ping"));
    assert_eq!(w.gauge_values(), [(0, 75), (0, 150)]);
    // At the start both bars are empty; the icons show.
    let c = draw(&w, 1000);
    assert!(is(px(&c, 8, 22), GREEN));
    assert!(is(px(&c, 8, 32), YELLOW));
    assert_eq!(bar_len(&c, 27), 0);
    assert_eq!(bar_len(&c, 37), 0);
    // Halfway: 37.5 and 75 of 150, a quarter and a half of 40 pixels.
    let c = draw(&w, 1250);
    assert_eq!(bar_len(&c, 27), 10);
    assert_eq!(bar_len(&c, 37), 20);
    // The bar is cut from the right: the left part is the picture's left.
    assert!(is(px(&c, 54, 24), RED));
    assert!(is(px(&c, 63, 24), RED));
    assert!(is(px(&c, 64, 24), BLUE));
    // Row 2 at half is 20 pixels, all of it from the red half.
    assert!(is(px(&c, 73, 37), RED));
    assert!(is(px(&c, 74, 37), BLUE));
}

#[test]
fn the_number_follows_the_animation() {
    let mut w = windows();
    w.gauge_command(&[75, 150], 0, true, false, None);
    // Row 1 at a quarter: 25 percent. The unit sits at the bar's top,
    // centred: 54 + (40 - 12) / 2 = 68; the tens digit is 3 further, the
    // ones 11.
    let c = draw(&w, 250);
    assert!(is(px(&c, 68, 24), YELLOW));
    assert!(is(px(&c, 67, 24), BLUE));
    assert!(is(px(&c, 71, 24), digit(2)));
    assert!(is(px(&c, 79, 24), digit(5)));
    // Below ten there is no tens digit: the unit shows under it.
    let c = draw(&w, 25);
    // 3.75 of 150 is 2.5 percent, cut down to 2.
    assert!(is(px(&c, 69, 24), YELLOW));
    assert!(is(px(&c, 79, 24), digit(2)));
    let c = draw(&w, 0);
    assert!(is(px(&c, 79, 24), digit(0)));
    assert!(is(px(&c, 71, 24), YELLOW));
}

#[test]
fn a_full_row_shows_the_max_frame_without_digits() {
    let mut w = windows();
    w.gauge_command(&[75, 150], 0, true, false, None);
    // The animation is over: a bar of 20 and a full bar.
    let c = draw(&w, 500);
    assert_eq!(bar_len(&c, 27), 20);
    assert_eq!(bar_len(&c, 37), 40);
    assert!(is(px(&c, 68, 24), YELLOW));
    // Row 2: the second unit frame and no digit.
    assert!(is(px(&c, 68, 34), CYAN));
    assert!(is(px(&c, 71, 34), CYAN));
    assert!(is(px(&c, 79, 34), CYAN));
    // Row 1 shows 50 percent: tens 5, ones 0.
    assert!(is(px(&c, 71, 24), digit(5)));
    assert!(is(px(&c, 79, 24), digit(0)));
}

#[test]
fn the_state_after_the_time_is_up_is_the_targets() {
    let mut w = windows();
    w.gauge_command(&[75, 150], 0, true, false, None);
    let before = draw(&w, 700);
    w.gauge_step(700);
    assert_eq!(w.gauge_values(), [(75, 75), (150, 150)]);
    let after = draw(&w, 700);
    assert_eq!(before.rgba, after.rgba);
}

#[test]
fn a_second_desire_runs_from_the_values_shown_before() {
    let mut w = windows();
    w.gauge_command(&[75, 150], 0, true, false, None);
    w.gauge_step(600);
    // Row 1 goes 75 to 150, row 2 goes 150 to 0.
    let s = w.gauge_command(&[150, 0], 1000, true, false, None);
    assert_eq!(s.wait_until, Some(1500));
    assert_eq!(w.gauge_values(), [(75, 150), (150, 0)]);
    let c = draw(&w, 1000);
    assert_eq!(bar_len(&c, 27), 20);
    assert_eq!(bar_len(&c, 37), 40);
    let c = draw(&w, 1250);
    assert_eq!(bar_len(&c, 27), 30);
    assert_eq!(bar_len(&c, 37), 20);
    // A restart in the middle starts again from the old start values, not
    // from what was on the screen.
    w.gauge_command(&[0, 0], 1250, true, false, None);
    assert_eq!(w.gauge_values(), [(75, 0), (150, 0)]);
}

#[test]
fn desire_with_skip_or_a_hidden_window_jumps_at_once() {
    for (shown, skip) in [(true, true), (false, false)] {
        let mut w = windows();
        let s = w.gauge_command(&[30, 60], 0, shown, skip, None);
        assert_eq!(s, GaugeStart::default());
        assert_eq!(w.gauge_values(), [(30, 30), (60, 60)]);
        let c = draw(&w, 0);
        // 30 / 150 of 40 pixels is 8 and 60 / 150 is 16.
        assert_eq!(bar_len(&c, 27), 8);
        assert_eq!(bar_len(&c, 37), 16);
    }
    // A jump ends a running animation.
    let mut w = windows();
    w.gauge_command(&[30, 60], 0, true, false, None);
    w.gauge_command(&[90, 90], 100, true, true, None);
    assert_eq!(w.gauge_values(), [(90, 90), (90, 90)]);
    assert_eq!(bar_len(&draw(&w, 150), 27), 24);
}

#[test]
fn a_row_with_a_negative_value_is_not_shown() {
    let mut w = windows();
    w.gauge_command(&[-1, 150], 0, true, false, None);
    assert_eq!(w.gauge_values(), [(-1, -1), (0, 150)]);
    let c = draw(&w, 500);
    assert!(!is(px(&c, 8, 22), GREEN));
    assert!(is(px(&c, 8, 32), YELLOW));
    assert_eq!(bar_len(&c, 27), 0);
    assert_eq!(bar_len(&c, 37), 40);
}

#[test]
fn bar_widths_are_cut_toward_zero_from_the_double_share() {
    assert_eq!(bar_width(40, 0.25), 10);
    assert_eq!(bar_width(100, 0.07), 7);
    // 50 / 150 as a double times 150 is 50.0 exactly after rounding.
    assert_eq!(bar_width(150, row_ratio(50, 50, 150, 500, None)), 50);
    assert_eq!(bar_width(40, -0.5), -20);
    assert_eq!(bar_width(40, f64::NAN), i32::MIN);
    assert_eq!(bar_width(40, f64::INFINITY), i32::MIN);
}

#[test]
fn shares_and_numbers() {
    assert_eq!(row_ratio(0, 150, 150, 500, Some(250)), 0.5);
    assert_eq!(row_ratio(0, 150, 150, 500, Some(9000)), 1.0);
    assert_eq!(row_ratio(100, 40, 150, 500, Some(250)), 70.0 / 150.0);
    assert_eq!(
        number_plan(0.999),
        NumberPlan {
            unit_frame: 0,
            digits: Some(Digits {
                tens: Some(9),
                ones: 9
            })
        }
    );
    assert_eq!(
        number_plan(0.05),
        NumberPlan {
            unit_frame: 0,
            digits: Some(Digits {
                tens: None,
                ones: 5
            })
        }
    );
    assert_eq!(number_plan(1.0).unit_frame, 1);
    assert_eq!(number_plan(1.5).digits, None);
    // Below zero: the digits come from the cut-down percent with the sign
    // kept, so a frame below 0 is out of the strip.
    let d = number_plan(-0.5).digits.unwrap();
    assert_eq!((d.tens, d.ones), (None, 0));
    let d = number_plan(-0.05).digits.unwrap();
    assert_eq!((d.tens, d.ones), (None, -5));
    // Not a number: the integer indefinite value, whose remainder is -8.
    let d = number_plan(f64::NAN).digits.unwrap();
    assert_eq!((d.tens, d.ones), (None, -8));
}

#[test]
fn a_game_without_the_keys_has_no_rows() {
    let w = windows_with("[extra window]\nbase = xbase\nbase pos = 8, 20\n");
    assert!(w.gauge_vars().is_empty());
    assert!(w.gauge_values().is_empty());
    let c = draw(&w, 0);
    assert!(is(px(&c, 10, 22), BLUE));
}

#[test]
fn saved_values_can_be_put_back() {
    let mut w = windows();
    w.set_gauge_values(&[(30, 30), (150, 150), (1, 1)]);
    assert_eq!(w.gauge_values(), [(30, 30), (150, 150)]);
    let c = draw(&w, 0);
    assert_eq!(bar_len(&c, 27), 8);
    assert_eq!(bar_len(&c, 37), 40);
}

#[test]
fn a_missing_bar_picture_draws_nothing_without_a_note() {
    let cfg = CFG.replace("info1 bar = bar,", "info1 bar = nothing,");
    let mut a = MemAssets::new();
    a.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    a.add("xbase", Picture::solid(120, 40, BLUE));
    a.add("ic1", Picture::solid(6, 6, GREEN));
    let (mut w, notes) = Windows::load(&mut a, (200, 100), Vec::new()).unwrap();
    assert!(!notes.iter().any(|n| n.contains("picture not found")));
    w.gauge_command(&[75, 75], 0, false, false, None);
    let c = draw(&w, 0);
    assert!(is(px(&c, 8, 22), GREEN));
}

#[test]
fn a_digit_frame_outside_the_strip_keeps_the_frame_shown_before() {
    let mut w = windows();
    w.set_gauge_values(&[(0, 0), (0, 0)]);
    // Halfway: row 1 is at 28.5 of 150 (19 percent); row 2 goes toward a
    // negative target and is at -37.5 of 150 (-25 percent, a frame of -5).
    w.gauge_command(&[57, -75], 0, true, false, None);
    let c = draw(&w, 250);
    assert!(is(px(&c, 71, 24), digit(1)));
    assert!(is(px(&c, 79, 24), digit(9)));
    // The picture is shared, so row 2 draws the frame row 1 left on it; the
    // bar is empty and there is no tens digit.
    assert!(is(px(&c, 79, 34), digit(9)));
    assert!(is(px(&c, 71, 34), YELLOW));
    assert_eq!(bar_len(&c, 37), 0);
}

#[test]
fn a_play_time_of_zero_takes_the_length_of_the_sound() {
    let cfg = CFG.replace("play time = 500", "play time = 0");
    let mut w = windows_with(&cfg);
    let s = w.gauge_command(&[75, 150], 1000, true, false, Some(800));
    assert_eq!(s.wait_until, Some(1800));
    // Halfway through the file's length.
    let c = draw(&w, 1400);
    assert_eq!(bar_len(&c, 37), 20);
    // Without a sound file the animation is over at once.
    let mut w = windows_with(&cfg);
    let s = w.gauge_command(&[75, 150], 1000, true, false, None);
    assert_eq!(s.wait_until, None);
    assert_eq!(w.gauge_values(), [(75, 75), (150, 150)]);
}

#[test]
fn a_missing_base_pos_puts_the_window_at_the_corner() {
    let cfg = CFG.replace("base pos = 8, 20\n", "");
    let mut w = windows_with(&cfg);
    w.set_gauge_values(&[(75, 75), (75, 75)]);
    let c = draw(&w, 0);
    assert!(is(px(&c, 1, 3), GREEN));
    assert!(is(px(&c, 50, 7), RED));
}
