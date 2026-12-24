//! Window tests: settings, pictures and sessions are built in code.

use super::*;
use crate::picture::MemAssets;

const CFG: &str = "[default font]\nsize = 12\nwidth = 10\nheight = 12\nline length = 5\n\
eudcfontface = none.ttf\nedge = 1\n\
[message window]\nbase window = base\nbase pos = 2, 10\nspeed = 100\n\
name = 3, 1, 20, 8\nname color = 0xff112233\ntext = 4, 4, 40, 30\n\
unagashi icon = una\nunagashi pos = 30, 10\nunagashi info = 4, 4, 1, 3\nunagashi speed = 50\n\
[game menu]\nbase = gbase\nbase pos = 0, 0\nautoex icon = lamp\nautoex pos = 5, 5\n\
[select window]\nvertical datum line = 40\noption2 auto type = 1\n\
design0 item = it\ndesign0 interval = 4\ndesign0 text pos = 0, 0\n\
design1 item = it\ndesign1 interval = 6\ndesign1 text pos = 0, 0\n";

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];
const YELLOW: [u8; 4] = [255, 255, 0, 255];
const CYAN: [u8; 4] = [0, 255, 255, 255];

/// A picture of frames stacked vertically, each `w` x `fh` in one colour.
fn strip(w: u32, fh: u32, colours: &[[u8; 4]]) -> Picture {
    let rgba: Vec<u8> = colours
        .iter()
        .flat_map(|c| c.repeat((w * fh) as usize))
        .collect();
    Picture {
        width: w,
        height: fh * colours.len() as u32,
        parts: vec![Part {
            x: 0,
            y: 0,
            width: w,
            height: fh * colours.len() as u32,
            rgba,
            blend: BLEND_ALPHA,
            opacity: 255,
        }],
    }
}

fn windows() -> Windows {
    let mut a = MemAssets::new();
    a.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    a.add("base", Picture::solid(40, 20, RED));
    a.add("una", strip(4, 4, &[GREEN, BLUE, WHITE]));
    a.add("gbase", Picture::solid(6, 3, BLUE));
    a.add("lamp", strip(3, 2, &[GREEN, YELLOW]));
    a.add("it", strip(10, 4, &[YELLOW, CYAN]));
    a.add("it_hit", Picture::solid(10, 4, WHITE));
    // The hit mask: all of the first three columns, none of the rest.
    a.masks.insert(
        "it_hit".into(),
        crate::picture::HitMask {
            width: 10,
            height: 4,
            hit: (0..40).map(|i| i % 10 < 3).collect(),
        },
    );
    let (w, notes) = Windows::load(&mut a, (64, 48), Vec::new()).unwrap();
    // The font file and the face are not there; the rest loads.
    assert!(notes.iter().any(|n| n.contains("none.ttf")));
    assert!(!notes.iter().any(|n| n.contains("picture not found")));
    w
}

fn state(now: u64, waiting: bool, auto: bool, shown: [bool; 4]) -> DrawState<'static> {
    DrawState {
        now_ms: now,
        waiting_click: waiting,
        selecting: false,
        auto,
        shown,
        buttons: &[],
        lamps: [auto as u8, 0],
        hold: [false; 4],
        counters: &[],
        day: None,
        time: None,
        window_color: [255; 4],
    }
}

fn px(c: &Canvas, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * c.width + x) * 4) as usize;
    c.rgba[i..i + 4].try_into().unwrap()
}

/// Opaque pixels drawn by the layer blend come out a little under 255.
fn is(p: [u8; 4], want: [u8; 4]) -> bool {
    (0..3).all(|c| (p[c] as i32 - want[c] as i32).abs() <= 3) && p[3] >= 250
}

fn draw(w: &Windows, st: &DrawState) -> Canvas {
    let mut c = Canvas::new(64, 48);
    w.draw(&mut c, st);
    c
}

#[test]
fn no_cfg_means_no_windows() {
    let mut a = MemAssets::new();
    assert!(Windows::load(&mut a, (64, 48), Vec::new()).is_none());
}

#[test]
fn message_window_is_drawn_only_when_on() {
    let w = windows();
    let off = draw(&w, &state(0, false, false, [false; 4]));
    assert_eq!(px(&off, 5, 12), [0; 4]);
    let on = draw(&w, &state(0, false, false, [true, false, false, false]));
    assert!(is(px(&on, 2, 10), RED));
    assert!(is(px(&on, 41, 29), RED));
    assert_eq!(px(&on, 1, 10), [0; 4]);
    assert_eq!(px(&on, 42, 29), [0; 4]);
}

#[test]
fn base_without_position_is_centred_on_the_bottom() {
    let w = windows();
    assert_eq!(w.base_pos(None, &Picture::solid(40, 20, RED)), (12, 28));
    assert_eq!(
        w.base_pos(Some((1, 2)), &Picture::solid(40, 20, RED)),
        (1, 2)
    );
}

#[test]
fn click_glyph_cycles_frames_while_waiting_and_not_in_auto() {
    let mut w = windows();
    w.set_message(None, "a", 0, 0.0, false);
    let shown = [true, false, false, false];
    // Frame size 4 x 4 at the base position plus (30, 10).
    let at = |c: &Canvas| px(c, 33, 21);
    assert!(is(at(&draw(&w, &state(0, true, false, shown))), GREEN));
    assert!(is(at(&draw(&w, &state(50, true, false, shown))), BLUE));
    assert!(is(at(&draw(&w, &state(100, true, false, shown))), WHITE));
    assert!(is(at(&draw(&w, &state(150, true, false, shown))), GREEN));
    // Not waiting, or auto mode: only the base shows there.
    assert!(is(at(&draw(&w, &state(0, false, false, shown))), RED));
    assert!(is(at(&draw(&w, &state(0, true, true, shown))), RED));
    // Outside the 4 x 4 frame the base stays.
    assert!(is(
        px(&draw(&w, &state(0, true, false, shown)), 36, 21),
        RED
    ));
}

#[test]
fn click_glyph_waits_for_the_reveal() {
    let mut w = windows();
    w.set_message(None, "ab", 0, 1.0, false);
    let shown = [true, false, false, false];
    assert!(is(
        px(&draw(&w, &state(0, true, false, shown)), 33, 21),
        RED
    ));
    w.flush(10);
    assert!(is(
        px(&draw(&w, &state(10, true, false, shown)), 33, 21),
        GREEN
    ));
}

#[test]
fn reveal_is_one_glyph_per_frame_once_the_interval_has_passed() {
    let mut w = windows();
    // 100 ms * 0.5 = 50 ms per glyph.
    w.set_message(None, "abc", 0, 0.5, false);
    assert!(w.revealing());
    assert_eq!(w.next_reveal_ms(0.5), Some(50));
    w.step(49, 0.5, false);
    assert_eq!(w.message.as_ref().unwrap().revealed, 0);
    w.step(50, 0.5, false);
    assert_eq!(w.message.as_ref().unwrap().revealed, 1);
    // A frame later the interval has not passed again.
    w.step(51, 0.5, false);
    assert_eq!(w.message.as_ref().unwrap().revealed, 1);
    // A late frame still shows only one glyph.
    w.step(500, 0.5, false);
    assert_eq!(w.message.as_ref().unwrap().revealed, 2);
    assert_eq!(w.revealed_at(), None);
    w.step(550, 0.5, false);
    assert!(!w.revealing());
    assert_eq!(w.revealed_at(), Some(550));
    assert_eq!(w.next_reveal_ms(0.5), None);
}

#[test]
fn factor_zero_skip_and_click_show_everything_at_once() {
    let mut w = windows();
    w.set_message(None, "abc", 7, 0.0, false);
    assert!(!w.revealing());
    assert_eq!(w.revealed_at(), Some(7));
    w.set_message(None, "abc", 7, 1.0, true);
    assert!(!w.revealing());
    w.set_message(None, "abc", 7, 1.0, false);
    assert!(w.revealing());
    w.step(8, 0.0, false);
    assert!(!w.revealing());
    w.set_message(None, "abc", 7, 1.0, false);
    w.step(8, 1.0, true);
    assert!(!w.revealing());
    w.set_message(None, "abc", 7, 1.0, false);
    w.flush(9);
    assert!(!w.revealing());
    assert_eq!(w.revealed_at(), Some(9));
}

#[test]
fn hiding_clears_the_message() {
    let mut w = windows();
    w.set_message(Some("n"), "abc", 0, 1.0, false);
    w.clear_message();
    assert!(!w.revealing());
    assert_eq!(w.revealed_at(), None);
}

#[test]
fn text_tags_are_reported_by_set_message() {
    let mut w = windows();
    let n = w.set_message(None, "a<foo>b", 0, 0.0, false);
    assert_eq!(n, ["text tag <foo> ignored"]);
}

#[test]
fn game_window_draws_base_and_lamp_frame_by_auto_mode() {
    let w = windows();
    let shown = [false, true, false, false];
    let c = draw(&w, &state(0, false, false, shown));
    assert!(is(px(&c, 0, 0), BLUE));
    assert!(is(px(&c, 5, 5), GREEN));
    let c = draw(&w, &state(0, false, true, shown));
    assert!(is(px(&c, 5, 5), YELLOW));
    assert!(is(px(&c, 7, 6), YELLOW));
    assert_eq!(px(&c, 8, 5), [0; 4]);
}

#[test]
fn system_buttons_are_drawn_over_the_lamps() {
    let cfg = format!("{CFG}[system button]\nsave = sbtn, 2, 5, 5, game\n");
    let mut a = MemAssets::new();
    a.files.insert("bsxx.cfg".into(), cfg.into_bytes());
    a.add("base", Picture::solid(40, 20, RED));
    a.add("gbase", Picture::solid(6, 3, BLUE));
    a.add("lamp", strip(3, 2, &[GREEN, YELLOW]));
    a.add("sbtn", strip(3, 2, &[WHITE, CYAN]));
    let (w, _) = Windows::load(&mut a, (64, 48), Vec::new()).unwrap();
    let c = draw(&w, &state(0, false, false, [false, true, false, false]));
    // Read: the lamps belong to the window's own draw, the buttons come
    // after it.
    assert!(is(px(&c, 5, 5), WHITE));
}

#[test]
fn select_items_are_stacked_around_the_datum_line() {
    let mut w = windows();
    w.set_select(0, &["a".into(), "b".into()], &[]);
    let mut st = state(0, false, false, [false; 4]);
    st.selecting = true;
    let c = draw(&w, &st);
    // Two items of 4 px and a gap of 4: total 12, top = 40 - 6 = 34,
    // x = (64 - 10) / 2 = 27.
    assert!(is(px(&c, 27, 34), YELLOW));
    assert!(is(px(&c, 36, 37), YELLOW));
    assert_eq!(px(&c, 27, 38), [0; 4]);
    assert!(is(px(&c, 27, 42), YELLOW));
    assert_eq!(px(&c, 26, 34), [0; 4]);
    // Not drawn when not selecting.
    st.selecting = false;
    assert_eq!(px(&draw(&w, &st), 27, 34), [0; 4]);
}

#[test]
fn select_design_follows_the_kind_of_the_first_choice() {
    let w = windows();
    assert_eq!(w.design_for(-2), 1);
    assert_eq!(w.design_for(0), 0);
    assert_eq!(w.design_for(7), 7);
    assert_eq!(w.design_for(-103), 3);
    assert_eq!(w.design_for(-1), 0);
    assert_eq!(w.design_for(55), 0);
}

#[test]
fn select_design_one_uses_its_own_gap() {
    let mut w = windows();
    w.set_select(1, &["a".into(), "b".into()], &[]);
    let mut st = state(0, false, false, [false; 4]);
    st.selecting = true;
    let c = draw(&w, &st);
    // Total 4 + 6 + 4 = 14, top = 40 - 7 = 33; second item at 33 + 10.
    assert!(is(px(&c, 27, 33), YELLOW));
    assert!(is(px(&c, 27, 43), YELLOW));
    assert_eq!(px(&c, 27, 40), [0; 4]);
}

fn ramp(n: u8) -> Vec<[u8; 4]> {
    (0..n).map(|i| [10 + 20 * i, 0, 200, 255]).collect()
}

fn ramp_at(i: u8) -> [u8; 4] {
    [10 + 20 * i, 0, 200, 255]
}

const INFO_CFG: &str = "[information window]\nbase = ibase\nbase pos = 0, 0\n\
date = #day\ntime = #time\nday no = dno, 10, 30, 5\nday no offset = -3\n\
day unit = dun, 1, 40, 5\nday sp = dsp, 4, 20, 20\nday sp border = 1000\n\
day adjustment = -1\nweek no = wno, 10, 0, 10\nweek day = wday, 7, 10, 10\n\
time zone = tz, 4, 0, 30\ntime zone range = 1, 3\n";

/// The information window with all its pictures, but those in `without`.
fn info_windows(cfg: &str, without: &[&str]) -> Windows {
    let mut a = MemAssets::new();
    a.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    let pics = [
        ("ibase", Picture::solid(60, 40, [9, 9, 9, 255])),
        ("dno", strip(2, 2, &ramp(10))),
        ("dun", Picture::solid(3, 2, RED)),
        ("dsp", strip(4, 4, &ramp(4))),
        ("wno", strip(2, 2, &ramp(10))),
        ("wday", strip(2, 2, &ramp(7))),
        ("tz", strip(4, 2, &ramp(4))),
    ];
    for (n, p) in pics {
        if !without.contains(&n) {
            a.add(n, p);
        }
    }
    Windows::load(&mut a, (64, 48), Vec::new()).unwrap().0
}

fn info_state(day: Option<i32>, time: Option<i32>) -> DrawState<'static> {
    let mut st = state(0, false, false, [false, false, true, false]);
    st.day = day;
    st.time = time;
    st
}

#[test]
fn info_digits_run_left_from_the_ones_digit() {
    let w = info_windows(INFO_CFG, &["wno", "wday"]);
    // Day 124 with adjustment -1 shows 123: ones at x 30, tens at 27,
    // hundreds at 24, and the unit.
    let c = draw(&w, &info_state(Some(124), None));
    assert!(is(px(&c, 30, 5), ramp_at(3)));
    assert!(is(px(&c, 27, 5), ramp_at(2)));
    assert!(is(px(&c, 24, 5), ramp_at(1)));
    assert!(is(px(&c, 40, 5), RED));
    assert!(is(px(&c, 21, 5), [9, 9, 9, 255]));
}

#[test]
fn info_without_offset_has_no_digits() {
    let cfg = INFO_CFG.replace("day no offset = -3\n", "");
    let w = info_windows(&cfg, &["wno", "wday"]);
    let c = draw(&w, &info_state(Some(5), None));
    assert!(is(px(&c, 40, 5), RED));
    assert!(is(px(&c, 30, 5), [9, 9, 9, 255]));
}

#[test]
fn info_week_and_weekday_frames_and_week_count() {
    let w = info_windows(INFO_CFG, &[]);
    // Day 16, adjusted 15: week frame 2, weekday frame 1, digits show
    // the week count 15 / 7 + 1 = 3.
    let c = draw(&w, &info_state(Some(16), None));
    assert!(is(px(&c, 0, 10), ramp_at(2)));
    assert!(is(px(&c, 10, 10), ramp_at(1)));
    assert!(is(px(&c, 30, 5), ramp_at(3)));
    assert!(is(px(&c, 27, 5), [9, 9, 9, 255]));
}

#[test]
fn info_missing_weekday_picture_shows_the_day_and_the_week_frame() {
    let w = info_windows(INFO_CFG, &["wday"]);
    let c = draw(&w, &info_state(Some(16), None));
    assert!(is(px(&c, 0, 10), ramp_at(2)));
    assert!(is(px(&c, 10, 10), [9, 9, 9, 255]));
    assert!(is(px(&c, 30, 5), ramp_at(5)));
    assert!(is(px(&c, 27, 5), ramp_at(1)));
}

#[test]
fn info_day_sp_replaces_everything_on_multiples_of_the_border() {
    let w = info_windows(INFO_CFG, &[]);
    let c = draw(&w, &info_state(Some(2000), None));
    assert!(is(px(&c, 20, 20), ramp_at(2)));
    assert!(is(px(&c, 40, 5), [9, 9, 9, 255]));
    assert!(is(px(&c, 30, 5), [9, 9, 9, 255]));
    // Day 0 is a multiple too, and shows frame 0.
    let c = draw(&w, &info_state(Some(0), None));
    assert!(is(px(&c, 20, 20), ramp_at(0)));
}

#[test]
fn info_day_cap_and_hidden_cases() {
    let cfg = format!("{INFO_CFG}day no max = 7\n");
    let w = info_windows(&cfg, &["wno", "wday"]);
    let c = draw(&w, &info_state(Some(99), None));
    assert!(is(px(&c, 30, 5), ramp_at(7)));
    assert!(is(px(&c, 27, 5), [9, 9, 9, 255]));
    // No day variable or a negative one: not even the base.
    for day in [None, Some(-1)] {
        let c = draw(&w, &info_state(day, None));
        assert_eq!(px(&c, 5, 5), [0; 4]);
    }
}

#[test]
fn info_time_zone_range_and_frame() {
    let w = info_windows(INFO_CFG, &[]);
    let c = draw(&w, &info_state(Some(3), Some(2)));
    assert!(is(px(&c, 0, 30), ramp_at(1)));
    // Outside the range, or 0: nothing.
    for t in [0, 4] {
        let c = draw(&w, &info_state(Some(3), Some(t)));
        assert!(is(px(&c, 0, 30), [9, 9, 9, 255]));
    }
    // Without a range the time is the frame.
    let cfg = INFO_CFG.replace("time zone range = 1, 3\n", "");
    let w = info_windows(&cfg, &[]);
    let c = draw(&w, &info_state(Some(3), Some(2)));
    assert!(is(px(&c, 0, 30), ramp_at(2)));
}

#[test]
fn info_without_its_base_picture_is_not_there() {
    let w = info_windows(INFO_CFG, &["ibase"]);
    let c = draw(&w, &info_state(Some(5), Some(2)));
    assert!(c.rgba.iter().all(|b| *b == 0));
}

#[test]
fn missing_strips_are_silent_and_missing_bases_are_reported() {
    let mut a = MemAssets::new();
    a.files
        .insert("bsxx.cfg".into(), INFO_CFG.as_bytes().to_vec());
    a.add("ibase", Picture::solid(60, 40, [9, 9, 9, 255]));
    let notes = Windows::load(&mut a, (64, 48), Vec::new()).unwrap().1;
    assert!(!notes.iter().any(|n| n.contains("picture not found")));
    let mut a = MemAssets::new();
    a.files
        .insert("bsxx.cfg".into(), INFO_CFG.as_bytes().to_vec());
    let notes = Windows::load(&mut a, (64, 48), Vec::new()).unwrap().1;
    assert!(notes.iter().any(|n| n.contains("\"ibase\"")));
}

#[test]
fn day_plan_follows_the_exe_rules() {
    let r = DayRule {
        border: 100,
        adjustment: -1,
        max: 0,
        step: -2,
        week_no: false,
        week_day: false,
    };
    assert_eq!(day_plan(-1, &r), DayPlan::default());
    assert_eq!(day_plan(0, &r).sp, Some(0));
    assert_eq!(day_plan(300, &r).sp, Some(3));
    let p = day_plan(8, &r);
    assert!(p.unit && p.sp.is_none());
    assert_eq!(p.digits, vec![7]);
    // No border: day 0 shows nothing.
    let r0 = DayRule { border: 0, ..r };
    assert_eq!(day_plan(0, &r0), DayPlan::default());
    let rw = DayRule {
        week_no: true,
        week_day: true,
        ..r0
    };
    let p = day_plan(30, &rw);
    assert_eq!((p.week_no, p.week_day), (Some(4), Some(1)));
    assert_eq!(p.digits, vec![5]);
}

#[test]
fn select_items_are_hit_by_their_mask_and_the_last_hit_wins() {
    let mut w = windows();
    w.set_select(0, &["a".into(), "b".into()], &[]);
    // Items at x 27, y 34 and 42 (see the stacking test), mask columns 0-2.
    assert_eq!(w.select_at(28, 35), Some(0));
    assert_eq!(w.select_at(28, 43), Some(1));
    // Outside the mask, in the gap and outside the screen picture.
    assert_eq!(w.select_at(35, 35), None);
    assert_eq!(w.select_at(28, 39), None);
    assert_eq!(w.select_at(-1, -1), None);
    assert!(w.select_hover(28, 43));
    assert_eq!(w.hovered_item(), Some(1));
    // The same item again is no change; leaving clears it.
    assert!(!w.select_hover(29, 44));
    assert!(w.select_hover(0, 0));
    assert_eq!(w.hovered_item(), None);
}

#[test]
fn select_without_a_mask_picture_has_no_hit() {
    let mut a = MemAssets::new();
    a.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    a.add("base", Picture::solid(40, 20, RED));
    a.add("it", strip(10, 4, &[YELLOW, CYAN]));
    let mut w = Windows::load(&mut a, (64, 48), Vec::new()).unwrap().0;
    w.set_select(0, &["a".into()], &[]);
    assert_eq!(w.select_at(30, 40), None);
}

#[test]
fn a_picked_item_shows_the_second_frame() {
    let mut w = windows();
    w.set_select(0, &["a".into(), "b".into(), "c".into()], &[0, 1, 9]);
    let mut st = state(0, false, false, [false; 4]);
    st.selecting = true;
    let c = draw(&w, &st);
    // Three items of 4 px with gaps of 4: total 20, top = 40 - 10 = 30.
    assert!(is(px(&c, 27, 30), YELLOW));
    assert!(is(px(&c, 27, 38), CYAN));
    // The count is only a flag: 9 picks show the second frame as well.
    assert!(is(px(&c, 27, 46), CYAN));
}

#[test]
fn select_text_colour_follows_hover_and_picked() {
    let d = cfg::SelectDesignCfg {
        default_color: 1,
        already_color: 2,
        select_color: 3,
        ..Default::default()
    };
    assert_eq!(item_color(&d, false, 0), 1);
    assert_eq!(item_color(&d, false, 4), 2);
    assert_eq!(item_color(&d, true, 4), 3);
    assert_eq!(item_color(&d, true, 0), 3);
}

#[test]
fn the_window_colour_tints_the_base_and_scales_its_alpha() {
    let w = windows();
    let mut st = state(0, false, false, [true, false, false, false]);
    st.window_color = [0x80, 0, 0x80, 0x40];
    let mut c = Canvas::new(64, 48);
    for p in c.rgba.chunks_exact_mut(4) {
        p.copy_from_slice(&[200, 200, 200, 255]);
    }
    w.draw(&mut c, &st);
    // The red base times the colour is (127, 0, 0); it is mixed in with a
    // quarter of its weight over the grey.
    let p = px(&c, 2, 20);
    assert!(
        (p[0] as i32 - 182).abs() <= 2 && (p[1] as i32 - 150).abs() <= 2,
        "{p:?}"
    );
    // A colour of all zero draws no base.
    st.window_color = [0; 4];
    let mut c2 = Canvas::new(64, 48);
    w.draw(&mut c2, &st);
    assert_eq!(px(&c2, 2, 20), [0; 4]);
}

#[test]
fn counters_show_the_frame_of_their_value() {
    let mut a = MemAssets::new();
    let cfg = "[message window]\nbase window = base\nbase pos = 0, 0\n\
        x point counter = cnt, 2, 3, 1\nx point variable = #x\n\
        ex counter = #y\nex counter1 = cnt, 2, 20, 1\n";
    a.files.insert("bsxx.cfg".into(), cfg.as_bytes().to_vec());
    a.add("base", Picture::solid(40, 20, RED));
    a.add("cnt", strip(4, 4, &[GREEN, BLUE]));
    let (w, _) = Windows::load(&mut a, (64, 48), Vec::new()).unwrap();
    let c = &w.cfg.message.counters;
    assert_eq!((c[0].effect, c[1].effect), (0x10, 0x400));
    let shown = [true, false, false, false];
    let mut st = state(0, false, false, shown);
    let values = [Some(1), Some(0)];
    st.counters = &values;
    let c = draw(&w, &st);
    assert!(is(px(&c, 4, 2), BLUE));
    assert!(is(px(&c, 21, 2), GREEN));
    // Past the strip and switched off: nothing.
    let values = [Some(2), None];
    st.counters = &values;
    let c = draw(&w, &st);
    assert!(is(px(&c, 4, 2), RED));
    assert!(is(px(&c, 21, 2), RED));
}

#[test]
fn group_messages_take_the_slots_in_order() {
    let mut w = windows();
    w.cfg.message.multi.slots = 2;
    w.set_group_message(0, Some("n"), "ab", 0, 1.0, false);
    w.set_group_message(1, None, "c", 0, 1.0, false);
    assert_eq!(w.group.len(), 2);
    assert!(w.message.is_none() && w.revealing());
    w.flush(5);
    assert_eq!(w.revealed_at(), Some(5));
    // A slot the window does not have is a plain message.
    w.set_group_message(2, None, "d", 0, 1.0, false);
    assert!(w.group.is_empty() && w.message.is_some());
    // The first one starts over.
    w.set_group_message(0, None, "e", 0, 1.0, false);
    assert_eq!(w.group.len(), 1);
    w.clear_message();
    assert!(!w.revealing());
}
