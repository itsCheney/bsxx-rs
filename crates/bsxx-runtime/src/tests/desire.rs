//! `system "desire"` and the gauge of the extra window, on tiny synthetic
//! data: the script, the pictures and the cfg are built in code.

use super::*;

const SW: u32 = 200;
const SH: u32 = 100;

const CFG: &str = "[extra window]\nbase = xbase\nbase pos = 8, 20\n\
desire = #a, #b\nsound = ping\nmax value = 150\nplay time = 500\n\
number font = digits, 10\nunit = unit, 2\n\
info1 = ic1, 1, 0, 2\ninfo1 bar = bar, 1, 46, 4\n\
info2 = ic2, 1, 0, 12\ninfo2 bar = bar, 1, 46, 14\n";

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn assets() -> MemAssets {
    let mut m = MemAssets::new();
    m.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
    m.add("xbase", solid(120, 40, BLUE));
    m.add("ic1", solid(6, 6, GREEN));
    m.add("ic2", solid(6, 6, GREEN));
    m.add("bar", solid(40, 4, RED));
    m.add("unit", solid(12, 6, [255, 255, 0, 255]));
    m.add("digits", solid(8, 30, [0, 255, 255, 255]));
    m
}

/// `window_show(3, shown)`, then `desire`, then a message.
fn script(shown: bool, names: &[&str]) -> Asm {
    let mut a = Asm::new();
    for n in names {
        a.variables.push((*n).into());
    }
    if shown {
        a.engine(0x26, &[I(3), I(1)]);
    }
    a.engine(0x37, &[S("desire")]);
    a.message("after");
    a.quit();
    a
}

fn start(a: &Asm) -> Session {
    let config = Config {
        width: SW,
        height: SH,
        ..Config::default()
    };
    let mut s = Session::new(Vm::new(a.build()).unwrap(), Box::new(assets()), config);
    s.vm.variables = vec![75, 150];
    s
}

/// The length of the red run of the bar whose top is at (54, y).
fn bar_len(c: &Canvas, y: u32) -> u32 {
    (54..94)
        .take_while(|&x| {
            let p = px(c, x, y);
            p[0] >= 250 && p[1] <= 3 && p[2] <= 3 && p[3] >= 250
        })
        .count() as u32
}

#[test]
fn desire_runs_the_gauge_and_the_script_waits_for_it() {
    let mut s = start(&script(true, &["a", "b"]));
    // The animation is under way: the wait is on the gauge.
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Time);
    let Wait::Gauge(until) = s.wait else {
        panic!("{:?}", s.wait)
    };
    let t0 = until - 500;
    assert!(t0 < 10);
    // A click does not end it.
    assert!(!s.click());
    assert_eq!(s.wait, Wait::Gauge(until));
    // Halfway through, the bars are a quarter and a half of 40 pixels
    // (the bottom row of the bar is below the number).
    s.advance(t0 + 250 - s.now_ms).unwrap();
    assert_eq!(s.now_ms, t0 + 250);
    let c = s.snapshot();
    assert_eq!(bar_len(&c, 27), 10);
    assert_eq!(bar_len(&c, 37), 20);
    // The wait ends with the time and the message follows.
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(s.now_ms >= until);
    let c = s.snapshot();
    assert_eq!(bar_len(&c, 27), 20);
    assert_eq!(bar_len(&c, 37), 40);
}

#[test]
fn with_skip_on_the_gauge_jumps_and_nothing_waits() {
    let mut s = start(&script(true, &["a", "b"]));
    s.skip = true;
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(s.now_ms < 50, "{}", s.now_ms);
    let c = s.snapshot();
    assert_eq!(bar_len(&c, 27), 20);
    assert_eq!(bar_len(&c, 37), 40);
}

#[test]
fn with_the_window_off_the_gauge_jumps_and_shows_when_the_window_does() {
    let mut s = start(&script(false, &["a", "b"]));
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(s.now_ms < 50, "{}", s.now_ms);
    assert_eq!(bar_len(&s.snapshot(), 27), 0);
    s.windows[3] = true;
    let c = s.snapshot();
    assert_eq!(bar_len(&c, 27), 20);
    assert_eq!(bar_len(&c, 37), 40);
}

#[test]
fn an_undefined_variable_is_reported_and_nothing_waits() {
    let mut s = start(&script(true, &["a"]));
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(s.now_ms < 50, "{}", s.now_ms);
    assert!(s.unsupported.keys().any(|k| k.contains("\"#b\"")));
    assert_eq!(bar_len(&s.snapshot(), 27), 0);
}

#[test]
fn a_game_without_the_gauge_keys_ignores_desire() {
    let a = script(true, &["a", "b"]);
    let mut m = assets();
    m.files.insert(
        "bsxx.cfg".into(),
        b"[extra window]\nbase = xbase\nbase pos = 8, 20\n".to_vec(),
    );
    let config = Config {
        width: SW,
        height: SH,
        ..Config::default()
    };
    let mut s = Session::new(Vm::new(a.build()).unwrap(), Box::new(m), config);
    s.vm.variables = vec![75, 150];
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(s.now_ms < 50, "{}", s.now_ms);
    assert!(
        !s.unsupported.keys().any(|k| k.contains("desire")),
        "{:?}",
        s.unsupported
    );
}

#[test]
fn gauge_rows_go_through_a_2014_slot() {
    use bsxx_format::save::{SaveGeneration, SlotSave};
    let mut s = start(&script(true, &["a", "b"]));
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    // a slot of the 2014 kind in memory, as a loaded file would leave
    let mut base = s.save_slot();
    base.generation = SaveGeneration::G2014;
    base.lua = None;
    base.vm.label = None;
    s.load_slot(&base).unwrap();
    s.set_gauge_row_values(&[(-1, 5), (20, 30)]);
    let bytes = s.save_slot().write();
    let layout = s.slot_layout_for(&bytes).unwrap();
    let back = SlotSave::read(&bytes, &layout).unwrap();
    let w = &back.layers.as_ref().unwrap().windows[3];
    assert_eq!(w.extra, [u32::MAX, 5, 20, 30]);
    s.set_gauge_row_values(&[(0, 0), (0, 0)]);
    s.load_slot(&back).unwrap();
    assert_eq!(s.gauge_row_values(), [(-1, 5), (20, 30)]);
}
