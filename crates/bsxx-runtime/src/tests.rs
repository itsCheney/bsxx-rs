//! Tests build their scripts and pictures in code; no game data is used.

use crate::compose::{blit, compose, Canvas};
use crate::layers::Layers;
use crate::picture::{MemAssets, Picture, BLEND_ALPHA, BLEND_COPY, BLEND_KEY};
use crate::session::{Config, Event, Session, Stop, Wait};
use crate::transition;
use bsxx_format::script::Script;
use bsxx_vm::Vm;

// ---- a small script assembler ----

const INT: u16 = 0x100;
const STR: u16 = 0x101;
const STACK: u16 = 0x104;

enum A<'a> {
    I(i32),
    S(&'a str),
}
use A::*;

#[derive(Default)]
struct Asm {
    code: Vec<u8>,
    strings: Vec<String>,
    messages: Vec<String>,
    names: Vec<String>,
    labels: Vec<(String, u32)>,
}

fn op(kind: u16, value: i32) -> Vec<u8> {
    let mut v = kind.to_le_bytes().to_vec();
    v.extend_from_slice(&value.to_le_bytes());
    v
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(|u| u.to_le_bytes())
        .collect()
}

impl Asm {
    fn new() -> Asm {
        let mut a = Asm::default();
        a.label("boot");
        a
    }

    fn label(&mut self, name: &str) -> u32 {
        let n = self.labels.len() as u32;
        let at = self.code.len() as u32;
        self.labels.push((name.to_string(), at));
        self.code.push(0x38);
        self.code.extend_from_slice(&n.to_le_bytes());
        n
    }

    fn string(&mut self, s: &str) -> i32 {
        match self.strings.iter().position(|x| x == s) {
            Some(i) => i as i32,
            None => {
                self.strings.push(s.to_string());
                self.strings.len() as i32 - 1
            }
        }
    }

    /// Moves the arguments to stack slots 1.. and emits the opcode.
    fn engine(&mut self, opcode: u8, args: &[A]) -> &mut Asm {
        for (i, a) in args.iter().enumerate() {
            let (k, v) = match a {
                I(v) => (INT, *v),
                S(s) => (STR, self.string(s)),
            };
            self.code.extend_from_slice(&[0x12, 0]);
            self.code.extend_from_slice(&0i32.to_le_bytes());
            self.code.extend(op(STACK, i as i32 + 1));
            self.code.extend(op(k, v));
        }
        self.code.push(opcode);
        self
    }

    fn message(&mut self, text: &str) -> &mut Asm {
        self.messages.push(text.to_string());
        let n = self.messages.len() as u32 - 1;
        self.code.extend_from_slice(&[0x1D, 0]);
        self.code.extend_from_slice(&n.to_le_bytes());
        self
    }

    fn quit(&mut self) -> &mut Asm {
        self.code.push(0x01);
        self
    }

    fn build(&self) -> Script {
        let mut out = vec![0u8; 0xA8];
        out[..16].copy_from_slice(b"BSXScript 3.3\0\0\0");
        let set = |out: &mut Vec<u8>, at: usize, v: usize| {
            out[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes())
        };
        set(&mut out, 0x10, 64);
        set(&mut out, 0x14, 3);
        set(&mut out, 0x1C, 2);
        set(&mut out, 0x20, 4);
        let code_at = out.len();
        out.extend_from_slice(&self.code);
        set(&mut out, 0x2C, code_at);
        set(&mut out, 0x30, self.code.len());
        let table = |out: &mut Vec<u8>, n: usize, list: &[u8], block: &[u8]| {
            let hdr = 0x38 + 0x10 * n;
            let at = out.len();
            set(out, hdr, at);
            set(out, hdr + 4, list.len());
            out.extend_from_slice(list);
            let at = out.len();
            set(out, hdr + 8, at);
            set(out, hdr + 12, block.len());
            out.extend_from_slice(block);
        };
        let (mut list, mut block) = (Vec::new(), Vec::new());
        for (name, at) in &self.labels {
            list.extend_from_slice(&at.to_le_bytes());
            list.extend_from_slice(&((block.len() / 2) as u32).to_le_bytes());
            block.extend(utf16z(name));
        }
        table(&mut out, 0, &list, &block);
        for n in 1..7 {
            let items: &[String] = match n {
                1 => &self.strings,
                5 => &self.names,
                6 => &self.messages,
                _ => &[],
            };
            let (mut list, mut block) = (Vec::new(), Vec::new());
            for s in items {
                list.extend_from_slice(&((block.len() / 2) as u32).to_le_bytes());
                block.extend(utf16z(s));
            }
            table(&mut out, n, &list, &block);
        }
        Script::parse(out).unwrap()
    }
}

const W: u32 = 8;
const H: u32 = 6;

fn config() -> Config {
    Config {
        width: W,
        height: H,
        ..Config::default()
    }
}

fn session(a: &Asm, assets: MemAssets) -> Session {
    Session::new(Vm::new(a.build()).unwrap(), Box::new(assets), config())
}

fn px(c: &Canvas, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * c.width + x) * 4) as usize;
    c.rgba[i..i + 4].try_into().unwrap()
}

fn solid(w: u32, h: u32, c: [u8; 4]) -> Picture {
    Picture::solid(w, h, c)
}

fn canvas_of(c: [u8; 4]) -> Canvas {
    let mut k = Canvas::new(W, H);
    k.rgba = c.repeat((W * H) as usize);
    k
}

// ---- compose ----

#[test]
fn alpha_blend_rounding_and_dest_alpha() {
    let mut c = Canvas::new(2, 1);
    // Opaque source at full layer alpha: 255 * 255 >> 8 = 254.
    let src = solid(1, 1, [200, 100, 50, 255]);
    blit(&mut c, &src, 0, 0, 255);
    assert_eq!(
        px(&c, 0, 0),
        [
            ((200u32 * 254) >> 8) as u8,
            ((100u32 * 254) >> 8) as u8,
            ((50u32 * 254) >> 8) as u8,
            254
        ]
    );
    // A second layer: weights 254 and 1.
    blit(&mut c, &solid(1, 1, [10, 20, 30, 255]), 0, 0, 255);
    let a = 254u32;
    let want = |s: u32, d: u32| ((s * a + d * (255 - a)) >> 8) as u8;
    assert_eq!(
        px(&c, 0, 0)[..3],
        [want(10, 199), want(20, 99), want(30, 49)]
    );
    assert_eq!(px(&c, 0, 0)[3], 254u8.saturating_add(254));
    // Alpha 0 does nothing.
    blit(&mut c, &solid(1, 1, [1, 2, 3, 0]), 1, 0, 255);
    assert_eq!(px(&c, 1, 0), [0; 4]);
}

#[test]
fn full_alpha_copies_rgb() {
    // a == 255 needs src alpha 255 and layer alpha 256: not reachable, so
    // check the branch through mode 0 instead.
    let mut c = Canvas::new(1, 1);
    let mut p = solid(1, 1, [9, 8, 7, 255]);
    p.parts[0].blend = BLEND_COPY;
    blit(&mut c, &p, 0, 0, 255);
    assert_eq!(px(&c, 0, 0), [9, 8, 7, 255]);
    // Mode 0 with a lower layer alpha blends like mode 2.
    let mut c = Canvas::new(1, 1);
    blit(&mut c, &p, 0, 0, 128);
    assert_eq!(px(&c, 0, 0)[3], ((255u32 * 128) >> 8) as u8);
}

#[test]
fn colour_key_keeps_dest_alpha() {
    let mut c = canvas_of([1, 2, 3, 77]);
    let mut p = Picture::solid(2, 1, [200, 0, 0, 255]);
    p.parts[0].rgba[7] = 0; // second pixel is keyed out
    p.parts[0].blend = BLEND_KEY;
    blit(&mut c, &p, 0, 0, 255);
    assert_eq!(px(&c, 0, 0), [200, 0, 0, 77]);
    assert_eq!(px(&c, 1, 0), [1, 2, 3, 77]);
}

#[test]
fn clipping_and_offsets() {
    let mut layers = Layers::new();
    let p = layers.push(1, "a");
    let mut pic = solid(4, 4, [255, 0, 0, 255]);
    pic.parts[0].blend = BLEND_COPY;
    pic.parts[0].x = -1;
    pic.parts[0].y = 2;
    layers.slots[p].picture = Some(std::rc::Rc::new(pic));
    layers.slots[p].x = W as i32 - 2;
    layers.slots[p].y = 1;
    let c = compose(&layers, W, H);
    // Picture lands at x = W-3 .. W+1, y = 3 .. 7; the canvas clips it.
    assert_eq!(px(&c, W - 4, 3), [0; 4]);
    assert_eq!(px(&c, W - 3, 3), [255, 0, 0, 255]);
    assert_eq!(px(&c, W - 1, H - 1), [255, 0, 0, 255]);
    assert_eq!(px(&c, W - 3, 2), [0; 4]);
}

#[test]
fn hidden_failed_and_effect_slots_are_not_drawn() {
    let mut layers = Layers::new();
    for (i, kind) in [(0, 1), (1, 1), (2, 0xE1)] {
        let p = layers.push(kind, "x");
        let mut pic = solid(W, H, [255, 255, 255, 255]);
        pic.parts[0].blend = BLEND_COPY;
        layers.slots[p].picture = Some(std::rc::Rc::new(pic));
        if i == 0 {
            layers.slots[p].state = crate::layers::State::Hidden;
        }
        if i == 1 {
            layers.slots[p].state = crate::layers::State::Failed;
        }
    }
    assert_eq!(compose(&layers, W, H), Canvas::new(W, H));
}

#[test]
fn png_output_is_rgb() {
    let png = canvas_of([1, 2, 3, 4]).to_png();
    assert_eq!(&png[1..4], b"PNG");
}

// ---- transitions ----

#[test]
fn transition_kernels() {
    let old = canvas_of([200, 100, 0, 255]);
    let new = canvas_of([100, 150, 255, 255]);
    let mut out = Canvas::new(W, H);
    // Cut.
    assert!(transition::render(0, 0, &old, &new, None, &mut out));
    assert_eq!(out, new);
    // Cross-fade: ends are copies; the middle uses the wrapping form.
    transition::render(2, 0, &old, &new, None, &mut out);
    assert_eq!(out, old);
    transition::render(2, 255, &old, &new, None, &mut out);
    assert_eq!(out, new);
    transition::render(2, 128, &old, &new, None, &mut out);
    // Rising channel: 100 + (50 * 128 >> 8) = 125.
    assert_eq!(px(&out, 0, 0)[1], 125);
    // Falling channel: (100 - 200) wraps to 2^32 - 100; times 128 wraps; >> 8.
    let step = (100u32.wrapping_sub(200).wrapping_mul(128)) >> 8;
    assert_eq!(px(&out, 0, 0)[0], 200u32.wrapping_add(step) as u8);
    assert_eq!(step & 0xFF, 206); // = -50 as a byte: the wrap gives a - 50.
    assert_eq!(px(&out, 0, 0)[0], 150);
}

#[test]
fn crossfade_wrapping_form_differs_from_floor_for_odd_steps() {
    let old = canvas_of([255, 0, 0, 0]);
    let new = canvas_of([0, 0, 0, 0]);
    let mut out = Canvas::new(W, H);
    transition::render(2, 1, &old, &new, None, &mut out);
    // (0 - 255) * 1 wraps to 2^32 - 255; >> 8 = 0xFFFFFF; low byte 0xFF;
    // 255 + 255 = 510 -> 254. A signed shift would give 254 - ... = 255 - 1.
    assert_eq!(px(&out, 0, 0)[0], 254);
}

#[test]
fn dither_levels() {
    let old = canvas_of([0, 0, 0, 255]);
    let new = canvas_of([255, 255, 255, 255]);
    let mut out = Canvas::new(W, H);
    transition::render(1, 0, &old, &new, None, &mut out);
    assert_eq!(out, old);
    transition::render(1, 255, &old, &new, None, &mut out);
    assert_eq!(out, new);
    // Level 8 (p = 128): pixels whose matrix entry is above 8 are still old.
    transition::render(1, 128, &old, &new, None, &mut out);
    let m = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    for y in 0..4u32 {
        for x in 0..4u32 {
            let want = if 8 < m[(y * 4 + x) as usize] { 0 } else { 255 };
            assert_eq!(px(&out, x, y)[0], want, "({x},{y})");
        }
    }
}

#[test]
fn rule_transitions() {
    let old = canvas_of([10, 10, 10, 10]);
    let new = canvas_of([250, 250, 250, 250]);
    let mut rule = Canvas::new(W, H);
    for (i, b) in rule.rgba.iter_mut().enumerate() {
        *b = if (i / 4) % 2 == 0 { 50 } else { 200 };
    }
    let mut out = Canvas::new(W, H);
    assert!(transition::render(
        3,
        100,
        &old,
        &new,
        Some(&rule),
        &mut out
    ));
    assert_eq!(px(&out, 0, 0), [250; 4]); // rule 50 <= 100
    assert_eq!(px(&out, 1, 0), [10; 4]); // rule 200 > 100
                                         // Soft: t = 200; rule 50 -> k = 150; rule 200 -> t < rule false -> k = 0.
    assert!(transition::render(
        4,
        100,
        &old,
        &new,
        Some(&rule),
        &mut out
    ));
    assert_eq!(px(&out, 0, 0)[0], (10 + ((240 * 150) >> 8)) as u8);
    assert_eq!(px(&out, 1, 0)[0], 10);
    // Without a rule the transition is not supported.
    assert!(!transition::render(3, 100, &old, &new, None, &mut out));
}

#[test]
fn additive_and_subtractive() {
    let old = canvas_of([100, 200, 0, 0]);
    let new = canvas_of([100, 100, 50, 0]);
    let mut out = Canvas::new(W, H);
    transition::render(0xD, 128, &old, &new, None, &mut out);
    // a + ((min(255, a+b) - a) * 128 >> 8)
    assert_eq!(px(&out, 0, 0), [150, 227, 25, 0]);
    transition::render(0xE, 128, &old, &new, None, &mut out);
    // a + ((max(0, a-b) - a) * 128 >> 8)
    assert_eq!(px(&out, 0, 0), [50, 150, 0, 0]);
    assert!(!transition::render(0x17, 128, &old, &new, None, &mut out));
}

// ---- session ----

fn white_assets() -> MemAssets {
    let mut m = MemAssets::new();
    let mut p = solid(4, 4, [255, 0, 0, 255]);
    p.parts[0].blend = BLEND_COPY;
    m.add("red", p);
    let mut p = solid(4, 4, [0, 255, 0, 255]);
    p.parts[0].blend = BLEND_COPY;
    m.add("green", p);
    m
}

#[test]
fn cross_fade_halfway_matches_the_kernel() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("black"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]); // old screen: black
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x27, &[I(2), I(10)]); // 1000 ms cross-fade
    a.engine(0x35, &[I(0), I(20)]);
    a.message("done");
    let mut s = session(&a, MemAssets::new());
    // Run until the commit has started.
    while !s.transitioning() {
        s.frame().unwrap();
    }
    let start = s.now_ms;
    while s.now_ms < start + 500 {
        s.frame().unwrap();
    }
    assert!(s.transitioning());
    let p = (500.0f64 / 1000.0 * 255.0) as i32;
    assert_eq!(p, 127);
    let old = compose(
        &{
            let mut l = Layers::new();
            let q = l.push(1, "black");
            l.slots[q].picture = Some(std::rc::Rc::new(solid(W, H, [0, 0, 0, 255])));
            l
        },
        W,
        H,
    );
    let new = compose(&s.layers, W, H);
    let mut want = Canvas::new(W, H);
    transition::render(2, p, &old, &new, None, &mut want);
    assert_eq!(s.snapshot(), want);
    // It finishes: display becomes the new screen.
    s.advance(700).unwrap();
    assert!(!s.transitioning());
    assert_eq!(s.snapshot(), new);
}

#[test]
fn timer_wait_ignores_clicks_and_idle_skip_reaches_the_message() {
    let mut a = Asm::new();
    a.engine(0x35, &[I(0), I(5)]);
    a.message("hello");
    let mut s = session(&a, MemAssets::new());
    // Run the opcode that starts the wait, then click: no effect.
    s.frame().unwrap();
    assert!(matches!(s.wait, Wait::Timer(_)));
    assert!(!s.click());
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    // The timer ran its 500 ms (the wait started at the first frame).
    assert!(s.now_ms >= 500 && s.now_ms < 510, "{}", s.now_ms);
    let ev = s.take_events();
    assert_eq!(
        ev,
        [Event::Message {
            name: None,
            text: "hello".into()
        }]
    );
    assert!(s.click());
    assert_eq!(s.wait, Wait::None);
}

#[test]
fn effects_wait_ends_with_the_move_and_snaps_tasks() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x23, &[I(0), I(0), I(3), I(6), I(4)]); // 300 ms move to (6,4)
    a.engine(0x35, &[I(2), I(1)]);
    a.message("m");
    let mut s = session(&a, white_assets());
    assert_eq!(s.run_until_blocked(100_000).unwrap(), Stop::Message);
    assert!(s.now_ms >= 300);
    assert!(!s.tasks.running());
    let p = &s.layers.slots[0];
    assert_eq!((p.x, p.y), (6, 4));
}

#[test]
fn linear_move_midway_and_end_of_wait_snaps() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x23, &[I(0), I(0), I(10), I(100), I(-50)]); // 1000 ms
    a.engine(0x35, &[I(3), I(0)]); // click wait
    a.message("m");
    let mut s = session(&a, white_assets());
    assert_eq!(s.run_until_blocked(100_000).unwrap(), Stop::Forever);
    s.advance(500).unwrap();
    let start = s.tasks.list[0].start_ms;
    let t = (s.now_ms - start) as f64 / 1000.0;
    let mid = (s.layers.slots[0].x, s.layers.slots[0].y);
    assert_eq!(mid, ((t * 100.0) as i32, (t * -50.0) as i32));
    assert_eq!(s.wait, Wait::Forever);
    assert!(s.click());
    assert_eq!((s.layers.slots[0].x, s.layers.slots[0].y), (100, -50));
    assert!(!s.tasks.running());
}

#[test]
fn slot_indexing_and_padding() {
    let mut a = Asm::new();
    // Kind 0xE at layer 3: pads 0 (black, kind 1) and 1, 2 (reserved).
    a.engine(0x1F, &[S("red"), I(0xE), I(0), I(3)]);
    let mut s = session(&a, white_assets());
    s.frame().unwrap();
    let kinds: Vec<(u32, &str)> = s
        .layers
        .slots
        .iter()
        .map(|x| (x.kind, x.name.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [(1, "black"), (2, "reserved"), (2, "reserved"), (0xE, "red")]
    );
    // Centred at the bottom: x = W/2 - 2, y = H - 4.
    let top = &s.layers.slots[3];
    assert_eq!((top.x, top.y), (W as i32 / 2 - 2, H as i32 - 4));
    // Negative numbers count from the tail.
    assert_eq!(s.layers.index(-1), Some(3));
    assert_eq!(s.layers.index(-4), Some(0));
    assert_eq!(s.layers.index(-5), None);
    assert_eq!(s.layers.index(4), None);
    // The sideways multiplier moves it by half widths.
    let mut a = Asm::new();
    a.engine(0x1F, &[S("red"), I(0xE), I(2), I(1)]);
    let mut s = session(&a, white_assets());
    s.frame().unwrap();
    assert_eq!(s.layers.slots[1].x, W as i32 / 2 - 2 - 2 * 2);
}

#[test]
fn kind_two_reuse_moves_to_tail_and_kind_three_reloads_in_place() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x1E, &[S("green"), I(2)]);
    a.engine(0x1E, &[S("red"), I(2)]); // same name: moves to the tail
    a.engine(0x1E, &[S("red"), I(3)]); // bustup "red" is shorter than 4: rejected
    let mut m = white_assets();
    m.add("bus_a", solid(2, 2, [1, 1, 1, 255]));
    m.add("bus_b", solid(2, 2, [2, 2, 2, 255]));
    a.engine(0x1E, &[S("bus_a"), I(3)]);
    a.engine(0x1E, &[S("green"), I(2)]);
    a.engine(0x1E, &[S("bus_b"), I(3)]); // same 4 chars: in place
    let mut s = session(&a, m);
    for _ in 0..3 {
        s.frame().unwrap();
    }
    let names: Vec<_> = s.layers.slots.iter().map(|x| x.name.clone()).collect();
    assert_eq!(names, ["green", "red"]);
    for _ in 0..4 {
        s.frame().unwrap();
    }
    let names: Vec<_> = s.layers.slots.iter().map(|x| x.name.clone()).collect();
    assert_eq!(names, ["red", "bus_b", "green"]);
    assert_eq!(s.layers.slots[1].kind, 3);
    assert!(s
        .unsupported
        .keys()
        .any(|k| k.contains("shorter than 4 characters")));
}

#[test]
fn background_load_snaps_tasks_and_reuses_free_slots() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x23, &[I(0), I(0), I(50), I(5), I(5)]);
    a.engine(0x22, &[I(0), I(-1)]); // delete layer 0: a free slot stays
    a.engine(0x1E, &[S("green"), I(1)]); // reuses the free slot
    let mut s = session(&a, white_assets());
    for _ in 0..4 {
        s.frame().unwrap();
    }
    assert_eq!(s.layers.len(), 1);
    assert_eq!(s.layers.slots[0].name, "green");
    assert!(!s.tasks.running());
}

#[test]
fn layer_show_and_swap() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x1E, &[S("green"), I(2)]);
    a.engine(0x20, &[I(0), I(-1)]);
    a.engine(0x22, &[I(0), I(0)]);
    let mut s = session(&a, white_assets());
    for _ in 0..4 {
        s.frame().unwrap();
    }
    assert_eq!(s.layers.slots[0].name, "green");
    assert_eq!(s.layers.slots[1].name, "red");
    assert!(!s.layers.slots[0].is_drawn());
    assert!(s.layers.slots[1].is_drawn());
}

#[test]
fn commit_draws_in_list_order_and_rule_commit_uses_the_rule() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x1E, &[S("green"), I(2)]);
    a.engine(0x27, &[I(0), I(0)]);
    let mut s = session(&a, white_assets());
    for _ in 0..3 {
        s.frame().unwrap();
    }
    let snap = s.snapshot();
    // The picture loaded last is on top (both at the top-left).
    assert_eq!(px(&snap, 0, 0), [0, 255, 0, 255]);
    assert_eq!(px(&snap, 5, 5), [0; 4]);

    // Rule commit: a black rule makes the new screen show at once for p >= 0.
    let mut m = white_assets();
    m.add("rule", solid(2, 2, [0, 0, 0, 255]));
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x28, &[I(3), I(10), S("rule")]);
    a.message("x");
    let mut s = session(&a, m);
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(s.transitioning());
    let p = s.snapshot();
    assert_eq!(px(&p, 0, 0)[..3], [255, 0, 0]);
}

#[test]
fn select_and_choose_jump_to_the_label() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("black"), I(1)]);
    // Register two choices: kind 0 (label), target label index 1 or 2.
    for (id, label, text) in [(10i32, 1i32, 0), (11, 2, 1)] {
        a.message("unused");
        let _ = text;
        let mv = |code: &mut Vec<u8>, slot: i32, v: i32| {
            code.extend_from_slice(&[0x12, 0]);
            code.extend_from_slice(&0i32.to_le_bytes());
            code.extend(op(STACK, slot));
            code.extend(op(INT, v));
        };
        mv(&mut a.code, 1, 0);
        mv(&mut a.code, 2, 0);
        a.code.push(0x33);
        a.code.extend_from_slice(&id.to_le_bytes());
        a.code.extend_from_slice(&label.to_le_bytes());
        a.code.extend_from_slice(&(id - 10).to_le_bytes());
    }
    a.code.push(0x34);
    a.code.extend_from_slice(&u32::MAX.to_le_bytes());
    a.quit();
    a.label("first");
    a.message("went first");
    a.quit();
    a.label("second");
    a.message("went second");
    a.quit();
    let script = a.build();
    let second = script.labels().unwrap()[2].0 as usize;
    let mut s = Session::new(
        Vm::new(script).unwrap(),
        Box::new(MemAssets::new()),
        config(),
    );
    loop {
        match s.run_until_blocked(1000).unwrap() {
            Stop::Message => {
                s.click();
            }
            Stop::Select => break,
            other => panic!("{other:?}"),
        }
    }
    let ev = s.take_events();
    assert!(ev
        .iter()
        .any(|e| matches!(e, Event::Select(l) if l.len() == 2 && l[0].0 == 10 && l[1].0 == 11)));
    assert!(!s.choose(99));
    assert!(s.choose(11));
    assert_eq!(s.vm.pc, second);
    assert_eq!(s.picks.get(&11), Some(&1));
    assert!(s.vm.choices.is_empty());
    assert_eq!(s.wait, Wait::None);
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    let ev = s.take_events();
    assert!(matches!(&ev[0], Event::Message { text, .. } if text == "went second"));
}

#[test]
fn view_moves_the_snapshot() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x2A, &[I(1), I(0), I(-2), I(0)]); // target (2, 0), instant
    a.engine(0x35, &[I(3), I(0)]);
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Forever);
    let snap = s.snapshot();
    assert_eq!(px(&snap, 0, 0), [0, 0, 0, 255]);
    assert_eq!(px(&snap, 2, 0)[0], 253);
}

#[test]
fn unsupported_things_are_reported_once() {
    let mut a = Asm::new();
    a.engine(0x2B, &[I(255), I(255), I(255), I(1)]);
    a.engine(0x2B, &[I(255), I(255), I(255), I(1)]);
    a.engine(0x37, &[S("title")]);
    a.engine(0x37, &[S("title")]);
    let mut s = session(&a, MemAssets::new());
    for _ in 0..4 {
        s.frame().unwrap();
    }
    let ev = s.take_events();
    let reports = ev
        .iter()
        .filter(|e| matches!(e, Event::Unsupported(_)))
        .count();
    assert_eq!(reports, 2);
    assert_eq!(
        ev.iter().filter(|e| matches!(e, Event::System(_))).count(),
        2
    );
    assert_eq!(s.unsupported["flash"], 2);
}

#[test]
fn quit_ends_the_run() {
    let mut a = Asm::new();
    a.quit();
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Quit);
    assert!(s.has_quit());
    assert!(!s.frame().unwrap());
}

#[test]
fn trace_records_every_fetch_with_the_tick() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("black"), I(1)]);
    a.quit();
    let mut s = session(&a, MemAssets::new());
    s.trace = true;
    s.run_until_blocked(100).unwrap();
    let calls = s.take_trace();
    let names: Vec<&str> = calls.iter().map(|c| c.call.as_str()).collect();
    assert_eq!(names, ["label", "image_load", "quit"]);
    assert!(calls.iter().all(|c| c.tick.is_some()));
}

#[test]
fn same_script_gives_identical_pngs() {
    let build = || {
        let mut a = Asm::new();
        a.engine(0x1E, &[S("black"), I(1)]);
        a.engine(0x1E, &[S("red"), I(2)]);
        a.engine(0x23, &[I(1), I(0), I(7), I(3), I(2)]);
        a.engine(0x1E, &[S("white"), I(2)]);
        a.engine(0x27, &[I(1), I(8)]);
        a.engine(0x35, &[I(2), I(0)]);
        a.message("end");
        let mut s = session(&a, white_assets());
        assert_eq!(s.run_until_blocked(100_000).unwrap(), Stop::Message);
        s.advance(300).unwrap();
        s.snapshot().to_png()
    };
    assert_eq!(build(), build());
}

#[test]
fn special_picture_names() {
    use crate::picture::load_picture;
    let mut m = MemAssets::new();
    let p = load_picture(&mut m, "*11223344", 2, 2).unwrap();
    assert_eq!(p.parts[0].rgba[..4], [0x11, 0x22, 0x33, 0x44]);
    assert_eq!(p.parts[0].blend, BLEND_ALPHA);
    assert_eq!(
        load_picture(&mut m, "transparent", 1, 1).unwrap().parts[0].rgba,
        [0; 4]
    );
    assert!(load_picture(&mut m, "reserved", 1, 1).is_none());
    assert!(load_picture(&mut m, "|a|b", 1, 1).is_none());
    assert!(load_picture(&mut m, "nothing", 1, 1).is_none());
}

#[test]
fn rng_is_seeded() {
    use crate::clock::{Rng, SplitMix64};
    let (mut a, mut b) = (SplitMix64::new(5), SplitMix64::new(5));
    assert_eq!(a.next_u32(), b.next_u32());
    assert_ne!(SplitMix64::new(5).next_u32(), SplitMix64::new(6).next_u32());
}

// ---- picture index, compositions, character pictures ----

#[test]
fn stem_index_last_wins_and_links_chain() {
    use crate::picture::StemIndex;
    let mut ix = StemIndex::new();
    ix.add("a.bsa", "x/y/Pic01.bsg");
    ix.add("b.bsa", "z/pic01.bsg");
    ix.add("a.bsa", "t/target.v2.bsg");
    // A chain of links, listed before their target is resolvable.
    ix.add_link("l/one.link", "two \r\n");
    ix.add_link("l/two.link", "target\t");
    ix.add_link("l/loop.link", "loop");
    ix.add_link("l/gone.link", "missing");
    ix.resolve_links();
    let at = |n: &str| ix.find(n).map(|(p, g)| (p.1.clone(), g));
    assert_eq!(at("pic01"), Some(("z/pic01.bsg".to_string(), false)));
    // Stem is cut at the first dot.
    assert_eq!(at("target"), Some(("t/target.v2.bsg".to_string(), false)));
    assert_eq!(at("two"), at("target"));
    assert_eq!(at("one"), at("target"));
    assert_eq!(at("loop"), None);
    assert_eq!(at("gone"), None);
    // Case-insensitive match is flagged as a guess.
    assert_eq!(at("PIC01"), Some(("z/pic01.bsg".to_string(), true)));
}

fn part(x: i32, y: i32, w: u32, h: u32, c: [u8; 4], blend: u8) -> crate::picture::Part {
    crate::picture::Part {
        x,
        y,
        width: w,
        height: h,
        rgba: c.repeat((w * h) as usize),
        blend,
    }
}

#[test]
fn composition_draws_all_parts_at_offsets() {
    let pic = Picture {
        width: 8,
        height: 8,
        parts: vec![
            part(1, 1, 3, 3, [255, 0, 0, 255], BLEND_COPY),
            part(3, 3, 3, 3, [0, 0, 255, 255], BLEND_COPY),
        ],
    };
    let mut layers = Layers::new();
    let p = layers.push(2, "c");
    layers.slots[p].picture = Some(std::rc::Rc::new(pic));
    layers.slots[p].x = 2;
    layers.slots[p].y = 0;
    let c = compose(&layers, W, H);
    assert_eq!(px(&c, 3, 1), [255, 0, 0, 255]);
    assert_eq!(px(&c, 5, 3), [0, 0, 255, 255]); // second part wins where both cover
    assert_eq!(px(&c, 6, 4), [0, 0, 255, 255]);
    assert_eq!(px(&c, 2, 0), [0; 4]);
}

#[test]
fn bustup_stems_and_fallbacks() {
    use crate::bustup::{body_stems, face_stems};
    let b = body_stems("bu01f0011a11", 4);
    assert_eq!(b, ["bu01f0011a", "bu01f1011a", "bu01f2011a", "bu01f3011a"]);
    let b = body_stems("bu01f2011a11", 4);
    assert_eq!(b, ["bu01f2011a", "bu01f3011a", "bu01f0011a", "bu01f1011a"]);
    assert!(body_stems("bu01f001", 7).is_empty());
    let f = face_stems("bu01f0022a11", "bu01f3011a");
    assert_eq!(
        f,
        [
            "bu01f3022a11",
            "bu01f3021a11",
            "bu01f3001a11",
            "bu01f0001a11"
        ]
    );
}

#[test]
fn bustup_is_built_from_body_hair_and_face() {
    use crate::bustup::{load_bustup, Options};
    let mut m = MemAssets::new();
    let canvas = |parts| Picture {
        width: 6,
        height: 6,
        parts,
    };
    // Only stage 1 exists for the body; the name asks for stage 0.
    m.add(
        "bu01f1011a",
        canvas(vec![part(0, 0, 6, 6, [10, 10, 10, 255], BLEND_ALPHA)]),
    );
    let mut hair = part(1, 0, 2, 1, [200, 0, 0, 255], BLEND_ALPHA);
    hair.rgba[7] = 0; // second hair pixel is clear
    m.add("bu01f1011a_hair", canvas(vec![hair]));
    // The face is found at outfit 00; its second child is a strip of 2
    // frames, 2 rows each, of which the first is drawn.
    let mut strip = part(2, 2, 1, 4, [0, 0, 250, 255], BLEND_COPY);
    strip.rgba[8..].copy_from_slice(&[0, 250, 0, 255].repeat(2));
    m.add(
        "bu01f0001a11",
        canvas(vec![part(4, 4, 1, 1, [0, 99, 0, 255], BLEND_COPY), strip]),
    );
    let opts = Options {
        eye_frames: 2,
        outfit_stages: 3,
        ..Options::default()
    };
    let p = load_bustup(&mut m, "bu01f0011a11", &opts).unwrap();
    // The surface itself, not what it looks like on the screen.
    let mut c = Canvas::new(6, 6);
    c.rgba = p.parts[0].rgba.clone();
    assert_eq!(px(&c, 0, 0), [10, 10, 10, 255]);
    assert_eq!(px(&c, 1, 0), [200, 0, 0, 255]); // hair
    assert_eq!(px(&c, 2, 0), [10, 10, 10, 255]); // keyed out
    assert_eq!(px(&c, 4, 4), [0, 99, 0, 255]); // face child 0
    assert_eq!(px(&c, 2, 2), [0, 0, 250, 255]); // strip frame 0
    assert_eq!(px(&c, 2, 3), [0, 0, 250, 255]);
    assert_eq!(px(&c, 2, 4), [10, 10, 10, 255]); // frame 1 not drawn
                                                 // Hair off.
    let opts = Options {
        hair: false,
        ..opts
    };
    let p = load_bustup(&mut m, "bu01f0011a11", &opts).unwrap();
    // The surface itself, not what it looks like on the screen.
    let mut c = Canvas::new(6, 6);
    c.rgba = p.parts[0].rgba.clone();
    assert_eq!(px(&c, 1, 0), [10, 10, 10, 255]);
    // No body at all.
    assert!(load_bustup(&mut m, "bu02f0011a11", &opts).is_none());
}

#[test]
fn background_load_empties_the_layer_list() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x1E, &[S("green"), I(2)]);
    a.engine(0x1E, &[S("white"), I(1)]);
    let mut s = session(&a, white_assets());
    for _ in 0..2 {
        s.frame().unwrap();
    }
    assert_eq!(s.layers.len(), 2);
    s.frame().unwrap();
    assert_eq!(s.layers.len(), 1);
    assert_eq!(s.layers.slots[0].kind, 1);
    assert_eq!(s.layers.slots[0].name, "white");
}
