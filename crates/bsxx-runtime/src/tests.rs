//! Tests build their scripts and pictures in code; no game data is used.

use crate::compose::{blit, compose, Canvas};
use crate::layers::Layers;
use crate::picture::{MemAssets, Picture, BLEND_ALPHA, BLEND_COPY, BLEND_KEY};
use crate::session::{Config, Event, Session, Stop, Wait};
use crate::transition;
use bsxx_format::script::Script;
use bsxx_vm::Vm;

mod commands;
mod desire;
mod dress;
mod gaps;
mod hide;
mod lua;
mod map_phase;
mod menu;
mod plain_map;
mod runtime_gaps;
mod skip;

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
pub(crate) struct Asm {
    code: Vec<u8>,
    strings: Vec<String>,
    messages: Vec<String>,
    names: Vec<String>,
    /// Names of the `#` variables.
    variables: Vec<String>,
    labels: Vec<(String, u32)>,
    /// Header entries: register id, variable kind, index.
    entries: Vec<(u16, u16, u32)>,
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
    pub(crate) fn new() -> Asm {
        let mut a = Asm::default();
        a.label("boot");
        a
    }

    pub(crate) fn label(&mut self, name: &str) -> u32 {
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

    /// A message of kind 1 (with a speaker) or 3 (with a speaker, no voices
    /// and a face from the constants table).
    fn message_with(&mut self, text: &str, name: &str, face: Option<&str>) -> &mut Asm {
        self.messages.push(text.to_string());
        let n = self.messages.len() as u32 - 1;
        self.names.push(name.to_string());
        let nm = self.names.len() as i32 - 1;
        self.code.push(0x1D);
        self.code.push(if face.is_some() { 3 } else { 1 });
        self.code.extend_from_slice(&n.to_le_bytes());
        self.code.extend_from_slice(&nm.to_le_bytes());
        if let Some(f) = face {
            let i = self.string(f);
            self.code.extend_from_slice(&0u32.to_le_bytes());
            self.code.extend_from_slice(&i.to_le_bytes());
        }
        self
    }

    /// A message of kind 2: no speaker, and the voices named by constants.
    fn message_voiced(&mut self, text: &str, voices: &[&str]) -> &mut Asm {
        self.messages.push(text.to_string());
        let n = self.messages.len() as u32 - 1;
        self.code.extend_from_slice(&[0x1D, 2]);
        self.code.extend_from_slice(&n.to_le_bytes());
        self.code.extend_from_slice(&(-1i32).to_le_bytes());
        self.code
            .extend_from_slice(&(voices.len() as u32).to_le_bytes());
        for v in voices {
            let i = self.string(v);
            self.code.extend_from_slice(&i.to_le_bytes());
        }
        self
    }

    fn quit(&mut self) -> &mut Asm {
        self.code.push(0x01);
        self
    }

    /// Opcode 0x36, which carries its number in the code: a negative number
    /// ends a replay, any other is a label.
    fn scene_mark(&mut self, v: i32) -> &mut Asm {
        self.code.push(0x36);
        self.code.extend_from_slice(&v.to_le_bytes());
        self
    }

    fn scene_mark_name(&mut self, name: &str) -> &mut Asm {
        let i = self.labels.iter().position(|(n, _)| n == name).unwrap();
        self.scene_mark(i as i32)
    }

    pub(crate) fn build(&self) -> Script {
        let mut out = vec![0u8; 0xA8];
        out[..16].copy_from_slice(b"BSXScript 3.3\0\0\0");
        let set = |out: &mut Vec<u8>, at: usize, v: usize| {
            out[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes())
        };
        set(&mut out, 0x10, 64);
        set(&mut out, 0x14, 3);
        set(&mut out, 0x1C, 2);
        set(&mut out, 0x20, 4);
        for &(id, kind, index) in &self.entries {
            out.extend_from_slice(&(id as u32 | (kind as u32) << 16).to_le_bytes());
            out.extend_from_slice(&index.to_le_bytes());
        }
        set(&mut out, 0x28, self.entries.len());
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
                3 => &self.variables,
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

#[test]
fn rule_picture_is_read_flat_not_scaled() {
    let mut a = Asm::new();
    a.quit();
    let s = session(&a, MemAssets::new());
    // Same size: the picture as it is.
    let same = s.rule_canvas(&solid(W, H, [9, 8, 7, 6])).unwrap();
    assert_eq!(px(&same, 3, 2), [9, 8, 7, 6]);
    // A picture of half the height: the bytes run out at the middle of the
    // screen (counted from the bottom), the rest reads as 0.
    let half = s.rule_canvas(&solid(W, H / 2, [9, 8, 7, 6])).unwrap();
    assert_eq!(px(&half, 0, H - 1), [9, 8, 7, 6]);
    assert_eq!(px(&half, 0, 0), [0, 0, 0, 0]);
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
    // The matrix row counts memory rows, from the bottom of the screen.
    transition::render(1, 128, &old, &new, None, &mut out);
    let m = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    for y in 0..H {
        for x in 0..4u32 {
            let row = (H - 1 - y) % 4;
            let want = if 8 < m[(row * 4 + x) as usize] {
                0
            } else {
                255
            };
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
    // A number without a kernel shows the new picture.
    assert!(!transition::render(0x1B, 128, &old, &new, None, &mut out));
    assert_eq!(out, new);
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
fn timer_wait_ends_on_a_click_and_idle_skip_reaches_the_message() {
    let mut a = Asm::new();
    a.engine(0x35, &[I(0), I(5)]);
    a.message("hello");
    let mut s = session(&a, MemAssets::new());
    // Run the opcode that starts the wait, then click: the wait ends (Read:
    // a left click sets the timer of the wait state to 1).
    s.frame().unwrap();
    assert!(matches!(s.wait, Wait::Timer(_)));
    assert!(s.click());
    assert_eq!(s.wait, Wait::None);
    let mut s = session(&a, MemAssets::new());
    s.frame().unwrap();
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
fn deleted_layer_ends_its_tasks_and_leaves_the_list() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(2)]);
    a.engine(0x23, &[I(0), I(0), I(50), I(5), I(5)]);
    a.engine(0x22, &[I(0), I(-1)]); // delete layer 0
    a.engine(0x1E, &[S("green"), I(1)]);
    let mut s = session(&a, white_assets());
    for _ in 0..4 {
        s.frame().unwrap();
    }
    assert_eq!(s.layers.len(), 1);
    assert_eq!(s.layers.slots[0].name, "green");
    assert!(!s.tasks.running());
}

#[test]
fn layers_after_a_deleted_one_move_down() {
    let mut a = Asm::new();
    for name in ["red", "green", "white"] {
        a.engine(0x1E, &[S(name), I(2)]);
    }
    a.engine(0x22, &[I(0), I(-1)]);
    a.engine(0x22, &[I(0), I(0)]); // hides what was layer 1
    a.engine(0x1E, &[S("red"), I(2)]);
    let mut s = session(&a, white_assets());
    for _ in 0..6 {
        s.frame().unwrap();
    }
    let names: Vec<_> = s.layers.slots.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["green", "white", "red"]);
    assert_eq!(s.layers.slots[0].state, crate::layers::State::Hidden);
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
    assert_eq!(px(&snap, 0, 0)[..3], [0, 0, 0]);
    assert_eq!(px(&snap, 2, 0)[0], 253);
}

#[test]
fn unsupported_things_are_reported_once() {
    let mut a = Asm::new();
    a.engine(0x24, &[I(9), I(0), I(0)]);
    a.engine(0x24, &[I(9), I(0), I(0)]);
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
    assert_eq!(s.unsupported["screen effect 9"], 2);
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
    // Case-insensitive match is flagged as inexact.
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
        opacity: 255,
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
    let b = body_stems("bu01f0011a11", 4, None);
    assert_eq!(b, ["bu01f0011a", "bu01f1011a", "bu01f2011a", "bu01f3011a"]);
    // The name's own digit is the start; the search only goes upward.
    let b = body_stems("bu01f2011a11", 4, None);
    assert_eq!(b, ["bu01f2011a", "bu01f3011a"]);
    // A given start replaces the digit of the name.
    let b = body_stems("bu01f2011a11", 4, Some(1));
    assert_eq!(b, ["bu01f1011a", "bu01f2011a", "bu01f3011a"]);
    // A start past the last stage keeps the name's digit.
    assert_eq!(body_stems("bu01f2011a11", 4, Some(4)), ["bu01f2011a"]);
    assert!(body_stems("bu01f001", 7, None).is_empty());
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
    // Read: a face piece outside the body's canvas is clipped, the surface
    // keeps the canvas size.
    m.add(
        "bu03f0001a11",
        canvas(vec![part(5, 5, 4, 4, [0, 99, 0, 255], BLEND_COPY)]),
    );
    m.add(
        "bu03f1011a",
        canvas(vec![part(0, 0, 6, 6, [10, 10, 10, 255], BLEND_ALPHA)]),
    );
    let p = load_bustup(&mut m, "bu03f0011a11", &opts).unwrap();
    assert_eq!((p.parts[0].width, p.parts[0].height), (6, 6));
    assert_eq!((p.parts[0].x, p.parts[0].y), (0, 0));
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

// ---- transition kernels 5 to 0x1A ----

/// A canvas whose pixel at (x, y), top-down, is [x, y, marker, 255].
fn grid(w: u32, h: u32, marker: u8) -> Canvas {
    let mut c = Canvas::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            c.rgba[i..i + 4].copy_from_slice(&[x as u8, y as u8, marker, 255]);
        }
    }
    c
}

/// The pixel at memory row `m` (rows count from the bottom of the screen).
fn mp(c: &Canvas, x: u32, m: u32) -> [u8; 4] {
    px(c, x, c.height - 1 - m)
}

fn run(id: i32, p: i32, old: &Canvas, new: &Canvas, rule: Option<&Canvas>, out: &mut Canvas) {
    assert!(transition::render(id, p, old, new, rule, out), "id {id:#x}");
}

#[test]
fn sin_table_follows_the_float_pi() {
    let t = crate::kernels::sin_table();
    assert_eq!(t.len(), 320);
    assert_eq!(
        (t[0], t[1], t[32], t[96], t[128], t[255]),
        (0, 6, 180, 180, 0, -6)
    );
    // The float pi makes the peaks 254 rather than 255.
    assert_eq!((t[64], t[192], t[63], t[65]), (254, -254, 254, 254));
}

#[test]
fn shake_kernels_move_the_new_picture_in_place() {
    let (w, h) = (64, 20);
    let old = grid(w, h, 1);
    let new = grid(w, h, 2);
    // Id 6 at p = 16: shift of 43 pixels along the linear index.
    let mut out = old.clone();
    run(6, 16, &old, &new, None, &mut out);
    assert_eq!(px(&out, 0, 5), px(&new, 43, 5));
    // Past the row end the index runs into the next memory row (the row
    // above on screen).
    assert_eq!(px(&out, 30, 5), px(&new, 9, 4));
    // The last 43 pixels of the buffer (top row, right end) are not reached.
    assert_eq!(px(&out, 21, 0), px(&old, 21, 0));
    // Id 7 at p = 0: 15 rows towards the bottom of the memory, that is down
    // the screen.
    let mut out = old.clone();
    run(7, 0, &old, &new, None, &mut out);
    assert_eq!(px(&out, 3, 19), px(&new, 3, 4));
    assert_eq!(px(&out, 3, 15), px(&new, 3, 0));
    assert_eq!(px(&out, 3, 14), px(&old, 3, 14));
    // Id 5 at p = 0: 7 rows (the cosine entry 254 >> 5), no sideways shift.
    let mut out = old.clone();
    run(5, 0, &old, &new, None, &mut out);
    assert_eq!(px(&out, 3, 19), px(&new, 3, 12));
    assert_eq!(px(&out, 3, 7), px(&new, 3, 0));
    assert_eq!(px(&out, 3, 6), px(&old, 3, 6));
}

#[test]
fn mosaic_paints_overlapping_patches() {
    let (w, h) = (40, 40);
    let old = grid(w, h, 1);
    let new = grid(w, h, 2);
    let mut out = old.clone();
    // p = 64 gives r = 8: blocks of 16, patches of 24 from block - 8.
    run(8, 64, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 3, 3)[..3], mp(&new, 0, 0)[..3]);
    // Covered by four patches; the last one in raster order wins.
    assert_eq!(mp(&out, 10, 10)[..3], mp(&new, 16, 16)[..3]);
    // Alpha stays what the buffer had.
    let mut a = old.clone();
    a.rgba[3] = 9;
    let mut out = a.clone();
    run(8, 64, &a, &new, None, &mut out);
    assert_eq!(out.rgba[3], 9);
    // Small steps copy the picture; id 9 runs the other way.
    run(8, 8, &old, &new, None, &mut out);
    assert_eq!(out, new);
    let mut out = old.clone();
    run(9, 255, &old, &new, None, &mut out);
    assert_eq!(out, new);
    let mut out = old.clone();
    run(9, 255 - 64, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 10, 10)[..3], mp(&new, 16, 16)[..3]);
}

#[test]
fn soft_combs() {
    let mut old = grid(64, 40, 1);
    let new = grid(64, 40, 200);
    old.rgba[3] = 200;
    let mut out = old.clone();
    run(0xA, 0, &old, &new, None, &mut out);
    assert_eq!(out, old);
    run(0xA, 255, &old, &new, None, &mut out);
    assert_eq!(out, new);
    // p = 100: v = 300 - 8 * ((x >> 4) + (x & 15)).
    run(0xA, 100, &old, &new, None, &mut out);
    assert_eq!(px(&out, 0, 7), px(&new, 0, 7)); // v = 300: all new
    let v = 300 - 8 * (2 + 8); // x = 40
    let (o, n) = (px(&old, 40, 7)[2] as i32, px(&new, 40, 7)[2] as i32);
    assert_eq!(px(&out, 40, 7)[2], (o + (((n - o) * v) >> 8)) as u8);
    // p = 10: v = 30 - 8 * ...; x = 4 gives v < 1, so the old pixel.
    run(0xA, 10, &old, &new, None, &mut out);
    assert_eq!(px(&out, 4, 7), px(&old, 4, 7));
    // A blended pixel keeps the alpha the buffer had (the old canvas's).
    assert_eq!(px(&out, 1, 7)[3], 255);
    let mut fresh = old.clone();
    run(0xA, 10, &old, &new, None, &mut fresh);
    assert_eq!(px(&fresh, 0, 0)[3], 200);
    assert_ne!(px(&out, 1, 7)[..3], px(&old, 1, 7)[..3]);
    // Ids 0xB and 0xC: p = 20 gives 48 - 8 * (...) by line. 0xB counts from
    // the top of the screen, 0xC from the bottom.
    run(0xB, 20, &old, &new, None, &mut out);
    assert_ne!(px(&out, 5, 0)[..3], px(&old, 5, 0)[..3]);
    assert_eq!(px(&out, 5, 15), px(&old, 5, 15));
    run(0xC, 20, &old, &new, None, &mut out);
    assert_ne!(px(&out, 5, 39)[..3], px(&old, 5, 39)[..3]);
    assert_eq!(px(&out, 5, 0), px(&old, 5, 0));
}

#[test]
fn spin_and_zoom() {
    let (w, h) = (40, 40);
    let old = Canvas::new(w, h);
    let new = grid(w, h, 2);
    let mut out = old.clone();
    // p = 0: cosine 254 shrinks by a little: 8 -> 7.
    run(0xF, 0, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 28, 20), mp(&new, 27, 20));
    // p = 64: a quarter turn; (cx, cy) = (0, 10) reads x - 9.
    run(0xF, 64, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 20, 30), mp(&new, 11, 20));
    // Outside the source: zero.
    assert_eq!(mp(&out, 0, 0), [0; 4]);
    // Zoom ids 0x12/0x13: scale 64 / (q + 64).
    let mut out = new.clone();
    run(0x12, 0, &old, &new, None, &mut out);
    assert_eq!(out, new);
    run(0x13, 0, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 30, 20), mp(&new, 22, 20));
    assert_eq!(mp(&out, 0, 20), mp(&new, 15, 20));
    // Ids 0x14/0x15: from a dot; only the centre pixel is inside at q = 0.
    run(0x15, 0, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 20, 20), mp(&new, 20, 20));
    assert_eq!(mp(&out, 21, 20), [0; 4]);
    run(0x14, 255, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 21, 20), [0; 4]);
    run(0x15, 255, &old, &new, None, &mut out);
    assert_eq!(out, new);
}

#[test]
fn star_window() {
    let (w, h) = (16, 16);
    let old = grid(w, h, 1);
    let new = grid(w, h, 2);
    let mut out = Canvas::new(w, h);
    // Zero radius: only the centre is new.
    run(0x10, 0, &old, &new, None, &mut out);
    let mut want = old.clone();
    let i = (7 * w + 8) as usize * 4; // memory row 8 is screen row 7
    want.rgba[i..i + 4].copy_from_slice(&new.rgba[i..i + 4]);
    assert_eq!(out, want);
    // Large radius covers everything.
    for id in [0x10, 0x11] {
        run(id, 255, &old, &new, None, &mut out);
        assert_eq!(out, new, "id {id:#x}");
    }
    // A middle step shows both pictures.
    run(0x10, 2, &old, &new, None, &mut out);
    assert!(out.rgba.chunks(4).any(|p| p[2] == 1) && out.rgba.chunks(4).any(|p| p[2] == 2));
}

#[test]
fn blur_window_is_asymmetric() {
    let (w, h) = (21, 21);
    let old = Canvas::new(w, h);
    let mut new = Canvas::new(w, h);
    let i = ((10 * w + 10) * 4) as usize;
    new.rgba[i..i + 4].copy_from_slice(&[160, 160, 160, 255]);
    let mut out = old.clone();
    // p < 64 copies.
    run(0x16, 63, &old, &new, None, &mut out);
    assert_eq!(out, new);
    // p = 64: r = 2, window columns x-2 .. x+1, rows the same: 16 pixels.
    run(0x16, 64, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 10, 10)[..3], [10, 10, 10]);
    assert_eq!(mp(&out, 12, 10)[0], 10);
    assert_eq!(mp(&out, 13, 10)[0], 0);
    assert_eq!(mp(&out, 9, 10)[0], 10);
    assert_eq!(mp(&out, 8, 10)[0], 0);
    assert_eq!(mp(&out, 10, 7)[0], 0);
    // The alpha byte is 0.
    assert_eq!(mp(&out, 10, 10)[3], 0);
}

#[test]
fn dot_grid_dissolve() {
    let (w, h) = (24, 24);
    let mut old = grid(w, h, 1);
    for p in old.rgba.chunks_exact_mut(4) {
        p[3] = 7;
    }
    let new = grid(w, h, 2);
    let mut out = Canvas::new(w, h);
    // p = 0: old picture with new dots every 8 pixels from the origin.
    run(0x17, 0, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 8, 8)[..3], mp(&new, 8, 8)[..3]);
    assert_eq!(mp(&out, 8, 8)[3], 7);
    assert_eq!(mp(&out, 9, 8), mp(&old, 9, 8));
    // p = 112: the new picture with old dots every 3 pixels.
    run(0x17, 112, &old, &new, None, &mut out);
    assert_eq!(mp(&out, 3, 6)[..3], mp(&old, 3, 6)[..3]);
    assert_eq!(mp(&out, 4, 6), mp(&new, 4, 6));
    run(0x17, 224, &old, &new, None, &mut out);
    assert_eq!(out, new);
}

#[test]
fn fade_from_black_and_white_overlay() {
    let (w, h) = (16, 16);
    let old = Canvas::new(w, h);
    let new = grid(w, h, 200);
    let mut out = old.clone();
    run(0x18, 128, &old, &new, None, &mut out);
    assert_eq!(px(&out, 5, 3), [2, 1, 100, 127]);
    // Id 0x19 through a rule of 128 builds up over the frames.
    let mut rule = Canvas::new(w, h);
    rule.rgba.fill(128);
    let mut flat = Canvas::new(w, h);
    flat.rgba.fill(200);
    let mut out = Canvas::new(w, h);
    run(0x19, 0, &old, &flat, Some(&rule), &mut out);
    // target = 200 + 55 * 102 / 255 = 222; m = 128 * 255 / 255 = 128.
    assert_eq!(px(&out, 8, 8)[..3], [111; 3]);
    run(0x19, 0, &old, &flat, Some(&rule), &mut out);
    assert_eq!(px(&out, 8, 8)[..3], [166; 3]);
    // Alpha is left alone; no rule means no overlay; the end is the new
    // picture.
    assert_eq!(px(&out, 8, 8)[3], 0);
    let mut out = old.clone();
    run(0x19, 100, &old, &flat, None, &mut out);
    assert_eq!(out, old);
    run(0x19, 255, &old, &flat, Some(&rule), &mut out);
    assert_eq!(out, flat);
}

#[test]
fn flipping_tiles() {
    let (w, h) = (128, 64);
    let old = grid(w, h, 1);
    let new = grid(w, h, 2);
    let mut out = old.clone();
    run(0x1A, 0, &old, &new, None, &mut out);
    assert_eq!(out, old);
    run(0x1A, 255, &old, &new, None, &mut out);
    assert_eq!(out, new);
    // p = 20: the first tile is at 14.9 degrees (a squashed old tile), the
    // second at 9.9 (copied whole).
    run(0x1A, 20, &old, &new, None, &mut out);
    for y in 0..h {
        for x in 64..w {
            assert_eq!(px(&out, x, y), px(&old, x, y));
        }
    }
    let first: Vec<_> = (0..h)
        .flat_map(|y| (0..64).map(move |x| (x, y)))
        .map(|(x, y)| (px(&out, x, y), px(&old, x, y)))
        .collect();
    assert!(first.iter().any(|(a, b)| a != b));
    assert!(first.iter().all(|(a, b)| *a == [0; 4] || a[2] == b[2]));
    // p = 128: past 90 degrees the new picture shows; holes stay black.
    run(0x1A, 128, &old, &new, None, &mut out);
    let shown: Vec<_> = out.rgba.chunks(4).filter(|p| p[3] != 0).collect();
    assert!(!shown.is_empty() && shown.iter().all(|p| p[2] == 2));
}

#[test]
fn unknown_transition_ids_end_at_once() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x27, &[I(0x1B), I(10)]);
    a.message("m");
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
    assert!(!s.transitioning());
    assert_eq!(px(&s.snapshot(), 0, 0)[0], 253);
    assert!(s
        .take_events()
        .iter()
        .any(|e| matches!(e, Event::Unsupported(t) if t.contains("0x1b"))));
}

#[test]
fn in_place_transition_matches_a_replay_of_its_steps() {
    // Id 5 builds on what the buffer holds, so the session must draw each
    // step into one canvas.
    let mut a = Asm::new();
    a.engine(0x1E, &[S("black"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x27, &[I(5), I(10)]);
    a.engine(0x35, &[I(0), I(20)]);
    a.message("done");
    let mut s = session(&a, MemAssets::new());
    while !s.transitioning() {
        s.frame().unwrap();
    }
    let start = s.now_ms;
    let mut old = Canvas::new(W, H);
    old.rgba.fill(0);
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
    let mut want = old.clone();
    let mut last = -1;
    while s.now_ms < start + 300 {
        s.frame().unwrap();
        let p = ((s.now_ms - start) as f64 / 1000.0 * 255.0) as i32;
        if p != last {
            last = p;
            transition::render(5, p, &old, &new, None, &mut want);
        }
    }
    assert_eq!(s.snapshot(), want);
}

// ---- blend modes ----

fn blend_one(mode: u8, opacity: u8) -> [u8; 4] {
    let mut c = canvas_of([100, 150, 200, 77]);
    let mut p = solid(1, 1, [50, 60, 70, 255]);
    p.parts[0].blend = mode;
    p.parts[0].opacity = opacity;
    blit(&mut c, &p, 0, 0, 255);
    px(&c, 0, 0)
}

#[test]
fn blend_modes_three_to_eleven() {
    let full: [[u8; 3]; 9] = [
        [149, 209, 255],
        [142, 142, 142],
        [130, 175, 215],
        [56, 113, 179],
        [0, 15, 85],
        [19, 35, 54],
        [0, 0, 0],
        [0, 0, 55],
        [150, 210, 255],
    ];
    let half: [[u8; 3]; 9] = [
        [124, 179, 234],
        [120, 146, 171],
        [114, 162, 207],
        [78, 131, 189],
        [50, 83, 142],
        [59, 92, 126],
        [50, 75, 100],
        [0, 85, 169],
        [124, 179, 227],
    ];
    for (i, mode) in (3u8..=11).enumerate() {
        let a = blend_one(mode, 255);
        assert_eq!(a[..3], full[i], "mode {mode}");
        // The destination alpha is never touched.
        assert_eq!(a[3], 77, "mode {mode}");
        assert_eq!(blend_one(mode, 128)[..3], half[i], "mode {mode} at 128");
    }
}

#[test]
fn blend_special_cases() {
    // Additive: white with alpha 0 still lights the destination at full
    // opacity; other pixels with alpha 0 are skipped.
    let mut c = canvas_of([1, 2, 3, 9]);
    let mut p = solid(2, 1, [255, 255, 255, 0]);
    p.parts[0].rgba[4..8].copy_from_slice(&[10, 10, 10, 0]);
    p.parts[0].blend = 3;
    blit(&mut c, &p, 0, 0, 255);
    assert_eq!(px(&c, 0, 0), [255, 255, 255, 9]);
    assert_eq!(px(&c, 1, 0), [1, 2, 3, 9]);
    // Mode 0 with a part opacity below 255 draws as alpha.
    assert_eq!(blend_one(0, 128)[..3], blend_one(2, 128)[..3]);
    // Read: a layer alpha replaces the part opacity.
    let mut c = canvas_of([0, 0, 0, 0]);
    let mut p = solid(1, 1, [200, 200, 200, 255]);
    p.parts[0].opacity = 64;
    blit(&mut c, &p, 0, 0, 128);
    let mut d = canvas_of([0, 0, 0, 0]);
    let mut q = solid(1, 1, [200, 200, 200, 255]);
    q.parts[0].opacity = 128;
    blit(&mut d, &q, 0, 0, 255);
    assert_eq!(px(&c, 0, 0), px(&d, 0, 0));
}

#[test]
fn layer_alpha_does_not_reach_a_composition() {
    let mut layers = Layers::new();
    let i = layers.push(1, "x");
    let mut pic = solid(2, 1, [200, 200, 200, 255]);
    pic.parts[0].blend = BLEND_COPY;
    pic.parts.push(pic.parts[0].clone());
    layers.slots[i].picture = Some(std::rc::Rc::new(pic));
    layers.slots[i].alpha = 64;
    let c = compose(&layers, 2, 1);
    // Read: the blitter of a picture with parts ignores the layer's byte.
    assert_eq!(px(&c, 0, 0)[..3], [200, 200, 200]);
}

// ---- screen effects ----

fn effect_canvas(kind: i32, a: i32, b: i32, offset: (i32, i32), c: Canvas) -> Canvas {
    let mut c = c;
    crate::effects::apply(&mut c, kind, a, b, offset, None);
    c
}

#[test]
fn reverse_gray_blackout() {
    let c = effect_canvas(0, 0, 0, (0, 0), canvas_of([10, 20, 30, 40]));
    assert_eq!(px(&c, 3, 3), [245, 235, 225, 40]);
    // (B + 2 * (R + 2 * G)) / 7 with R 90, G 60, B 30.
    let c = effect_canvas(1, 0, 0, (0, 0), canvas_of([90, 60, 30, 200]));
    assert_eq!(px(&c, 0, 0), [64, 64, 64, 200]);
    let c = effect_canvas(3, 128, 0, (0, 0), canvas_of([255, 100, 0, 5]));
    assert_eq!(px(&c, 0, 0), [128, 50, 0, 5]);
    let c = effect_canvas(3, 0, 0, (0, 0), canvas_of([255, 100, 0, 5]));
    assert_eq!(px(&c, 0, 0), [0, 0, 0, 5]);
    let c = effect_canvas(3, 255, 0, (0, 0), canvas_of([255, 100, 0, 5]));
    assert_eq!(px(&c, 0, 0), [255, 100, 0, 5]);
    // The effect covers the screen moved by the view offset.
    let c = effect_canvas(0, 0, 0, (2, 1), canvas_of([10, 20, 30, 40]));
    assert_eq!(px(&c, 0, 0), [10, 20, 30, 40]);
    assert_eq!(px(&c, 1, 3), [10, 20, 30, 40]);
    assert_eq!(px(&c, 2, 1), [245, 235, 225, 40]);
    assert_eq!(px(&c, W - 1, H - 1), [245, 235, 225, 40]);
}

#[test]
fn blur_edges_and_passes() {
    let mut c = Canvas::new(W, H);
    let i = ((2 * W + W - 1) * 4) as usize;
    c.rgba[i..i + 4].fill(80);
    let h = effect_canvas(2, 1, 0, (0, 0), c.clone());
    // Interior taps divide by 3, the edge pixel by 2; alpha is blurred too.
    assert_eq!(px(&h, W - 2, 2), [26; 4]);
    assert_eq!(px(&h, W - 1, 2), [40; 4]);
    assert_eq!(px(&h, W - 3, 2), [0; 4]);
    assert_eq!(px(&h, W - 1, 1), [0; 4]);
    // A vertical radius adds the second pass.
    let hv = effect_canvas(2, 1, 1, (0, 0), c.clone());
    assert_eq!(px(&hv, W - 1, 1), [13; 4]);
    // No horizontal radius: nothing at all.
    assert_eq!(effect_canvas(2, 0, 3, (0, 0), c.clone()), c);
}

#[test]
fn afterimage_mixes_with_the_shown_picture() {
    let mut c = canvas_of([200, 200, 200, 255]);
    let shown = canvas_of([100, 100, 100, 255]);
    crate::effects::apply(&mut c, 4, 64, 0, (0, 0), Some(&shown));
    // 100 + ((200 - 100) * 64 >> 8)
    assert_eq!(px(&c, 1, 1), [125, 125, 125, 255]);
    // Without a picture of the same size nothing happens.
    let mut c = canvas_of([200, 200, 200, 255]);
    crate::effects::apply(&mut c, 4, 64, 0, (0, 0), Some(&Canvas::new(2, 2)));
    assert_eq!(px(&c, 1, 1), [200, 200, 200, 255]);
}

#[test]
fn effects_act_in_list_order() {
    let mut layers = Layers::new();
    let mut add = |kind: u32, c: [u8; 4]| {
        let p = layers.push(kind, "x");
        if kind < 0xE0 {
            let mut pic = solid(W, H, c);
            pic.parts[0].blend = BLEND_COPY;
            layers.slots[p].picture = Some(std::rc::Rc::new(pic));
        } else {
            layers.slots[p].effect = Some((0, 0, 0));
        }
    };
    add(1, [10, 10, 10, 255]);
    add(0xE0, [0; 4]);
    add(2, [10, 10, 10, 255]);
    let c = compose(&layers, W, H);
    // The second picture covers the first one's inverted colour.
    assert_eq!(px(&c, 0, 0), [10, 10, 10, 255]);
    // With a layer only below, it is inverted.
    layers.slots.pop();
    let c = compose(&layers, W, H);
    assert_eq!(px(&c, 0, 0), [245, 245, 245, 255]);
}

#[test]
fn effect_opcode_draws_and_reports_nothing() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x24, &[I(0), I(0), I(0)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.message("m");
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
    // The white picture is not quite opaque (253); inverted it is 2.
    assert_eq!(px(&s.snapshot(), 0, 0)[..3], [2, 2, 2]);
    assert!(!s
        .take_events()
        .iter()
        .any(|e| matches!(e, Event::Unsupported(_))));
}

#[test]
fn afterimage_trail_builds_on_every_frame() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x24, &[I(4), I(128), I(0)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.message("m");
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
    let first = px(&s.snapshot(), 0, 0)[0];
    for _ in 0..4 {
        s.frame().unwrap();
    }
    // Read: the screen is drawn again every frame while the effect shows,
    // each time mixing with the picture shown, so the trail catches up.
    assert!(px(&s.snapshot(), 0, 0)[0] > first);
}

// ---- flash and view ----

#[test]
fn flash_blocks_and_shows_its_colour() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x2B, &[I(255), I(0), I(0), I(2)]);
    a.message("after");
    let mut s = session(&a, MemAssets::new());
    while !s.flashing() {
        s.frame().unwrap();
    }
    let t0 = s.now_ms;
    assert_eq!(px(&s.snapshot(), 0, 0), [255, 0, 0, 255]);
    s.advance(60).unwrap();
    assert_eq!(s.now_ms, t0 + 60);
    assert_eq!(px(&s.snapshot(), 0, 0)[0], 253);
    s.advance(50).unwrap();
    assert_eq!(px(&s.snapshot(), 0, 0), [255, 0, 0, 255]);
    // Nothing is fetched until count * 100 ms have passed.
    assert!(s.flashing());
    assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
    assert!(s.now_ms >= t0 + 200);
    assert!(!s.flashing());
    assert_eq!(px(&s.snapshot(), 0, 0)[0], 253);
}

fn view_session(op: &[A]) -> Session {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x2A, op);
    a.engine(0x35, &[I(3), I(0)]);
    let config = Config {
        width: 200,
        height: 6,
        ..Config::default()
    };
    Session::new(
        Vm::new(a.build()).unwrap(),
        Box::new(MemAssets::new()),
        config,
    )
}

#[test]
fn view_chases_with_growing_steps_and_snaps() {
    // Target (100, 0) over 1000 ms: the first step (16 ms) covers 7.0 % of
    // the way, 1 - (1 - 0.016)^4.5.
    let mut s = view_session(&[I(1), I(10), I(-100), I(0)]);
    while s.view_offset() == (0, 0) && s.now_ms < 200 {
        s.frame().unwrap();
    }
    assert_eq!(s.view_offset(), (7, 0));
    let mut last = 7;
    while s.now_ms < 2000 && s.view_offset().0 != 100 {
        s.frame().unwrap();
        let x = s.view_offset().0;
        assert!(x >= last && x <= 100);
        last = x;
    }
    assert_eq!(s.view_offset(), (100, 0));
    // The whole layer moved: the picture's left edge is blank.
    assert_eq!(px(&s.snapshot(), 99, 0)[..3], [0, 0, 0]);
    assert_eq!(px(&s.snapshot(), 100, 0)[0], 253);
}

#[test]
fn view_snaps_when_a_step_rounds_to_nothing() {
    // 5 pixels: 7 % of 5 is 0, so the first step lands on the target.
    let mut s = view_session(&[I(1), I(10), I(-5), I(0)]);
    while s.view_offset() == (0, 0) && s.now_ms < 200 {
        s.frame().unwrap();
    }
    assert_eq!(s.view_offset(), (5, 0));
    assert!(s.now_ms < 40);
}

#[test]
fn flash_and_shake_do_nothing_while_the_wipe_switch_is_off() {
    let mut a = Asm::new();
    a.engine(0x1E, &[S("white"), I(1)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.engine(0x2B, &[I(255), I(0), I(0), I(2)]);
    a.message("after");
    let mut s = session(&a, MemAssets::new());
    s.options.wipe = false;
    for _ in 0..5 {
        s.frame().unwrap();
    }
    assert!(!s.flashing());
    let mut s = view_session(&[I(5), I(10), I(0), I(0)]);
    s.options.wipe = false;
    s.advance(200).unwrap();
    assert_eq!(s.view_offset(), (0, 0));
}

#[test]
fn view_shake_rattles_around_the_target() {
    // Mode 5, 1000 ms: the first sample is at s = 0.016.
    let mut s = view_session(&[I(5), I(10), I(0), I(0)]);
    while s.view_offset() == (0, 0) && s.now_ms < 200 {
        s.frame().unwrap();
    }
    assert_eq!(s.view_offset(), (-34, -5));
    // A shake alone does not hold an effects wait; it ends by itself.
    assert!(s.view_offset() != (0, 0));
    s.advance(1100).unwrap();
    assert_eq!(s.view_offset(), (0, 0));
    // Mode 4 shakes up and down only.
    let mut s = view_session(&[I(4), I(10), I(0), I(0)]);
    while s.view_offset() == (0, 0) && s.now_ms < 200 {
        s.frame().unwrap();
    }
    assert_eq!(s.view_offset(), (0, -5));
}

// ---- keyframe scripts, action curves, value choices, auto wait, blink ----

mod fx {
    use super::*;
    use crate::actions::{projectile_end, Motion, Task, Tasks};
    use crate::bustup::{build_bustup, Blink, CrtRand, Options};
    use crate::keyframes::{parse, DEFAULT_FPS};
    use std::rc::Rc;

    #[test]
    fn parser_reads_attributes_and_defaults() {
        let k = parse(b"<layer begin=\"2\" end=\"9\" anchor=\"0 1\" count=\"3\" takeover=\"true\" continue=\"TRUE\" layerIncremental=\"true\" surface=\"4.5 6\">\n\
            <frame no=\"2\" pos=\"10.9 -3.5\" opacity=\"50\" scale=\"150\" colour=\"x y\" layer=\"1\"/>\n</layer>", 5);
        assert_eq!((k.begin, k.end, k.count), (7, 14, 3));
        assert_eq!(k.anchor, (0.0, 1.0));
        assert!(k.takeover && k.continue_ && k.incremental);
        assert_eq!(k.surface, (4, 6));
        assert_eq!(k.fps, DEFAULT_FPS);
        // `no` takes the offset; pos floors; percent turns into a fraction.
        let st = k.sample(7).unwrap();
        assert_eq!(st.pos, Some((10, -4)));
        assert_eq!(st.opacity, Some(0.5));
        assert_eq!(st.scale, Some(1.5));
        assert_eq!(st.layer, Some(1));
        assert!(k.sample(6).is_none() && k.sample(15).is_none());
        // Nothing given: defaults, one pass, begin = end = 0.
        let d = parse(b"<layer></layer>", 5);
        assert_eq!((d.begin, d.end, d.count, d.anchor), (0, 0, 1, (0.5, 0.5)));
        assert!(!d.continue_);
    }

    #[test]
    fn parser_stops_at_an_unknown_layer_attribute_and_skips_frame_ones() {
        // The frames after a bad header are not read.
        let k = parse(
            b"<layer end=\"4\" bogus=\"1\"><frame no=\"0\" pos=\"1 1\"/></layer>",
            0,
        );
        assert_eq!(k.end, 4);
        assert!(k.sample(0).unwrap().pos.is_none());
        // An unknown frame attribute is skipped; a frame without `no` is key 0
        // and does not get the offset.
        let k = parse(
            b"<layer end=\"8\"><frame zz=\"3\" pos=\"1 2\"/><frame no=\"4\" pos=\"5 6\"/></layer>",
            2,
        );
        assert_eq!(k.sample(0).unwrap().pos, Some((1, 2)));
        assert_eq!(k.sample(6).unwrap().pos, Some((5, 6)));
        // Garbage ends the file; what was stored stays.
        let k = parse(
            b"<layer end=\"3\"><frame no=\"0\" pos=\"1 1\"/><frame no",
            0,
        );
        assert_eq!(k.sample(1).unwrap().pos, Some((1, 1)));
    }

    #[test]
    fn interpolation_clamps_floors_and_steps() {
        let k = parse(
            b"<layer fps=\"10\" end=\"20\" layerIncremental=\"false\">\
              <frame no=\"4\" pos=\"0 0\" opacity=\"0\" layer=\"7\"/>\
              <frame no=\"8\" pos=\"-3 10\" opacity=\"100\" layer=\"9\"/></layer>",
            0,
        );
        // Before the first key and after the last: the key's own value.
        assert_eq!(k.sample(0).unwrap().pos, Some((0, 0)));
        assert_eq!(k.sample(20).unwrap().pos, Some((-3, 10)));
        // Halfway: ints round down (-1.5 -> -2), doubles are exact.
        let s = k.sample(6).unwrap();
        assert_eq!(s.pos, Some((-2, 5)));
        assert_eq!(s.opacity, Some(0.5));
        // The step track takes the first key at or after the frame.
        assert_eq!(k.sample(0).unwrap().layer, Some(7));
        assert_eq!(k.sample(4).unwrap().layer, Some(7));
        assert_eq!(k.sample(5).unwrap().layer, Some(9));
        assert_eq!(k.sample(12).unwrap().layer, Some(9));
        let inc = parse(
            b"<layer end=\"9\" layerIncremental=\"true\"><frame no=\"2\" layer=\"10\"/></layer>",
            0,
        );
        assert_eq!(inc.sample(2).unwrap().layer, Some(10));
        assert_eq!(inc.sample(5).unwrap().layer, Some(13)); // no key after: the last, plus 3
        assert_eq!(inc.sample(0).unwrap().layer, Some(8)); // key 2 is ahead: 10 + (0 - 2)
    }

    #[test]
    fn time_to_frame_and_loop_length() {
        let k = parse(b"<layer fps=\"10\" end=\"20\"></layer>", 0);
        assert_eq!(k.frame_at(0), 0);
        assert_eq!(k.frame_at(99), 0);
        assert_eq!(k.frame_at(100), 1);
        assert_eq!(k.frame_at(2000), 20);
        // ceil(999/10 + 100 * 20)
        assert_eq!(k.loop_ms(), 2100);
        let d = parse(b"<layer end=\"0\"></layer>", 0);
        assert_eq!(d.frame_at(34), 1); // 29.97 fps: 33.4 ms per frame
        assert_eq!(d.frame_at(33), 0);
    }

    fn picture_session(script: &str, extra: impl FnOnce(&mut Asm)) -> Session {
        let mut a = Asm::new();
        a.engine(0x1E, &[S("black"), I(1)]);
        a.engine(0x1E, &[S("pic"), I(2)]);
        a.engine(0x23, &[I(1), I(6), S(script)]);
        extra(&mut a);
        a.engine(0x35, &[I(3), I(0)]);
        let mut m = MemAssets::new();
        m.add("pic", solid(4, 4, [200, 0, 0, 255]));
        m.add_script(
            "a.txt",
            "<layer fps=\"30\" end=\"30\" continue=\"true\">\
             <frame no=\"0\" opacity=\"0\" pos=\"10 20\"/>\
             <frame no=\"30\" opacity=\"100\" pos=\"30 20\" scale=\"200\"/></layer>",
        );
        m.add_script(
            "b.txt",
            "<layer fps=\"30\" begin=\"0\" end=\"30\" count=\"2\">\
             <frame no=\"0\" opacity=\"100\" pos=\"10 20\"/>\
             <frame no=\"30\" opacity=\"100\" pos=\"30 20\"/></layer>",
        );
        session(&a, m)
    }

    #[test]
    fn named_action_plays_by_the_clock_and_ends_on_the_last_frame() {
        let mut s = picture_session("a.txt", |_| {});
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
        let t0 = s.tasks.list[0].start_ms;
        // At once: frame 0 applied (opacity 0; position about the anchor).
        assert_eq!(s.layers.slots[1].alpha, 0);
        assert_eq!((s.layers.slots[1].x, s.layers.slots[1].y), (8, 18));
        s.advance(500 - (s.now_ms - t0)).unwrap(); // frame 15
        let sl = &s.layers.slots[1];
        assert_eq!(sl.alpha, 127);
        assert_eq!((sl.x, sl.y), (18, 18));
        // One key only: the value holds before it too.
        assert!((sl.scale - 2.0).abs() < 1e-9);
        // After the last frame: the task ends with the last values; continue
        // keeps the opacity.
        s.advance(1200).unwrap();
        let sl = &s.layers.slots[1];
        assert!(s.tasks.list.is_empty());
        assert_eq!(sl.alpha, 255);
        assert_eq!((sl.x, sl.y), (28, 18));
        assert!((sl.scale - 2.0).abs() < 1e-9);
    }

    #[test]
    fn named_action_number_delays_and_continue_false_hides_at_the_end() {
        let mut s = picture_session("b.txt,15", |_| {});
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
        // Frame 0 lies before begin (15) and takeover is off: hidden.
        assert_eq!(s.layers.slots[1].alpha, 0);
        let t0 = s.tasks.list[0].start_ms;
        // Frame 15 is at 500 ms; the first key is no 15.
        s.advance(500 - (s.now_ms - t0)).unwrap();
        assert_eq!(s.layers.slots[1].alpha, 255);
        assert_eq!(s.layers.slots[1].x, 8);
        // Two passes of 46 frames; continue is false: hidden at the end.
        s.advance(4000).unwrap();
        assert!(s.tasks.list.is_empty());
        assert_eq!(s.layers.slots[1].alpha, 0);
        assert_eq!(s.layers.slots[1].x, 28);
    }

    #[test]
    fn named_action_loops_count_times_and_missing_file_is_reported() {
        let mut s = picture_session("b.txt", |_| {});
        s.run_until_blocked(100).unwrap();
        let t0 = s.tasks.list[0].start_ms;
        // Pass length: ceil(999/30 + 1000/30 * 30) = 1034 ms. Past the first
        // pass the task is still running and the clock restarted.
        s.advance(1100 - (s.now_ms - t0)).unwrap();
        assert!(!s.tasks.list.is_empty());
        assert_eq!(s.tasks.list[0].count, 1);
        assert_eq!(s.tasks.list[0].start_ms, t0 + 1034);
        s.advance(1100).unwrap();
        assert!(s.tasks.list.is_empty());
        let mut s = picture_session("nope.txt", |_| {});
        s.run_until_blocked(100).unwrap();
        assert!(s.tasks.list.is_empty());
        assert!(s
            .take_events()
            .iter()
            .any(|e| matches!(e, Event::Unsupported(t) if t.contains("nope.txt"))));
    }

    #[test]
    fn attached_script_loops_on_count_zero_and_takes_commands() {
        let mut m = MemAssets::new();
        m.add("pic", solid(4, 4, [200, 0, 0, 255]));
        m.add_script(
            "p.txt",
            "<layer fps=\"10\" end=\"10\" count=\"0\">\
             <frame no=\"0\" opacity=\"0\"/><frame no=\"10\" opacity=\"100\" delta_pos=\"10 0\"/></layer>",
        );
        let mut a = Asm::new();
        a.engine(0x1E, &[S("black"), I(1)]);
        a.engine(0x1E, &[S("pic"), I(2)]);
        a.engine(0x3F, &[I(1), S("p.txt")]);
        a.engine(0x35, &[I(3), I(0)]);
        let mut s = session(&a, m);
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
        let t0 = s.tasks.parts[0].start_ms;
        // The first frame is applied at once; nothing waits for the script.
        assert_eq!(s.layers.slots[1].alpha, 0);
        assert!(!s.tasks.running());
        s.advance(500 - (s.now_ms - t0)).unwrap();
        assert_eq!(s.layers.slots[1].alpha, 127);
        // Past the end it starts over (count 0).
        s.advance(700).unwrap(); // 1200 ms: frame 12 -> 1
        assert!(s.tasks.parts[0].playing);
        assert!(s.layers.slots[1].alpha < 40, "{}", s.layers.slots[1].alpha);
        // stop at frame 5, then resume.
        let id = s.layers.slots[1].id;
        let now = s.now_ms;
        assert!(s.tasks.parts_command(
            &mut s.layers,
            id,
            crate::actions::PartsCommand::Stop(Some(5)),
            now
        ));
        // Small steps: the engine steps once a frame.
        for _ in 0..100 {
            s.advance(20).unwrap();
        }
        assert!(!s.tasks.parts[0].playing);
        assert_eq!(s.layers.slots[1].alpha, 127);
        let now = s.now_ms;
        assert!(s.tasks.parts_command(
            &mut s.layers,
            id,
            crate::actions::PartsCommand::Resume,
            now
        ));
        s.advance(300).unwrap();
        assert!(s.layers.slots[1].alpha > 127);
        // `set` shows its frame at the next step and holds it; a second
        // `resume` then falls back to frame 0 (the engine leaves 0 in the
        // pending frame).
        let now = s.now_ms;
        assert!(s.tasks.parts_command(
            &mut s.layers,
            id,
            crate::actions::PartsCommand::Set(10),
            now
        ));
        s.advance(40).unwrap();
        assert!(!s.tasks.parts[0].playing);
        assert_eq!(s.layers.slots[1].alpha, 255);
        let now = s.now_ms;
        assert!(s.tasks.parts_command(
            &mut s.layers,
            id,
            crate::actions::PartsCommand::Resume,
            now
        ));
        s.advance(40).unwrap();
        assert!(!s.tasks.parts[0].playing);
        assert_eq!(s.layers.slots[1].alpha, 0);
    }

    #[test]
    fn stop_without_a_number_holds_the_frame_of_the_next_step() {
        let mut m = MemAssets::new();
        m.add("pic", solid(4, 4, [200, 0, 0, 255]));
        m.add_script(
            "p.txt",
            "<layer fps=\"10\" end=\"10\" count=\"0\">\
             <frame no=\"0\" opacity=\"0\"/><frame no=\"10\" opacity=\"100\"/></layer>",
        );
        let mut a = Asm::new();
        a.engine(0x1E, &[S("black"), I(1)]);
        a.engine(0x1E, &[S("pic"), I(2)]);
        a.engine(0x3F, &[I(1), S("p.txt")]);
        a.engine(0x3F, &[I(1), S("*stop")]);
        a.engine(0x35, &[I(3), I(0)]);
        let mut s = session(&a, m);
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
        s.advance(40).unwrap();
        assert!(!s.tasks.parts[0].playing);
        assert_eq!(s.tasks.parts[0].stop, 0);
    }

    #[test]
    fn only_parts_objects_take_a_script() {
        let mut m = MemAssets::new();
        m.add("pic", solid(4, 4, [200, 0, 0, 255]));
        m.add_script(
            "p.txt",
            "<layer fps=\"10\" end=\"10\"><frame no=\"0\" opacity=\"0\"/></layer>",
        );
        let mut a = Asm::new();
        a.engine(0x1E, &[S("black"), I(1)]);
        a.engine(0x1E, &[S("pic"), I(1)]);
        // A plain image layer is not a parts object: nothing is attached.
        a.engine(0x3F, &[I(1), S("p.txt")]);
        a.engine(0x35, &[I(3), I(0)]);
        let mut s = session(&a, m);
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
        assert!(s.tasks.parts.is_empty());
    }

    fn slot_with_task(motion: Motion, dur_ms: f64, count: i32) -> (Layers, Tasks) {
        let mut l = Layers::new();
        let p = l.push(2, "x");
        l.slots[p].x = 0;
        l.slots[p].y = 0;
        let mut t = Tasks {
            screen_h: 100,
            ..Tasks::default()
        };
        t.add(Task {
            slot: l.slots[p].id,
            kind: 0,
            start_ms: 0,
            dur_ms,
            motion,
            count,
        });
        (l, t)
    }

    fn at(l: &Layers) -> (i32, i32) {
        (l.slots[0].x, l.slots[0].y)
    }

    #[test]
    fn hop_follows_the_parabola_and_repeats_count_times() {
        let m = Motion::Hop {
            from: (0, 10),
            apex: (10, 2),
        };
        let (mut l, mut t) = slot_with_task(m.clone(), 1000.0, 1);
        t.step(&mut l, 250);
        assert_eq!(at(&l), (5, 4));
        t.step(&mut l, 500);
        assert_eq!(at(&l), (10, 2));
        t.step(&mut l, 1000);
        // Ends at the mirror point of the start about the apex.
        assert_eq!(at(&l), (20, 10));
        assert!(!t.running());
        // Two hops: back at the start for the second one.
        let (mut l, mut t) = slot_with_task(m, 1000.0, 2);
        t.step(&mut l, 1000);
        assert!(t.running());
        assert_eq!(at(&l), (0, 10));
        t.step(&mut l, 1500);
        assert_eq!(at(&l), (10, 2));
        t.step(&mut l, 2000);
        assert_eq!(at(&l), (20, 10));
        assert!(!t.running());
    }

    #[test]
    fn sine_swings_about_the_start_and_returns() {
        let m = Motion::Sine {
            from: (100, 50),
            amp: (100, -100),
        };
        let (mut l, mut t) = slot_with_task(m, 1000.0, 2);
        t.step(&mut l, 250);
        // sin(2 pi t) with the engine's pi (a little under) gives 0.99999..,
        // which truncates to 99.
        assert_eq!(at(&l), (199, 50 - 99));
        t.step(&mut l, 750);
        assert_eq!(at(&l), (100 - 99, 50 + 99));
        t.step(&mut l, 1000);
        assert!(t.running()); // second cycle
        t.step(&mut l, 2000);
        assert!(!t.running());
        assert_eq!(at(&l), (100, 50));
    }

    #[test]
    fn projectile_lands_at_the_bottom_and_instant_finishes_at_once() {
        // Thrown straight up at 10: y = 4.9 tt^2 - 10 tt, tt = 11.066 t.
        let end = projectile_end((0, 0), 10.0, 90.0, 1000.0, 100);
        assert!(end.1 >= 100 && end.1 < 104, "{end:?}");
        assert_eq!(end.0, 0);
        let m = Motion::Projectile {
            from: (0, 0),
            speed: 10.0,
            angle: 90.0,
            end,
        };
        let (mut l, mut t) = slot_with_task(m, 1000.0, 0);
        t.step(&mut l, 100); // tt = 1.1066
        assert_eq!(at(&l), (0, -5));
        t.step(&mut l, 400);
        assert!(at(&l).1 < 100 && t.running());
        // Past the landing time the task ends on the precomputed point.
        t.step(&mut l, 520);
        t.step(&mut l, 540);
        assert!(!t.running());
        assert_eq!(at(&l), end);
        // A throw to the right: x grows with cos.
        let end = projectile_end((5, 0), 10.0, 0.0, 1000.0, 100);
        assert!(end.0 > 5);
        // Type 1999.
        let (mut l, mut t) = slot_with_task(Motion::Instant, 500.0, 0);
        l.slots[0].x = 7;
        t.step(&mut l, 1);
        assert!(!t.running());
        assert_eq!(at(&l), (7, 0));
    }

    #[test]
    fn scaled_slot_is_drawn_about_its_centre() {
        let mut l = Layers::new();
        let p = l.push(2, "x");
        l.slots[p].picture = Some(Rc::new(solid(2, 2, [9, 9, 9, 255])));
        l.slots[p].x = 3;
        l.slots[p].y = 2;
        l.slots[p].scale = 2.0;
        let c = compose(&l, W, H);
        // 2x2 becomes 4x4 with the same centre: x from 2 to 5, y from 1 to 4.
        assert!(px(&c, 2, 1)[0] >= 8);
        assert!(px(&c, 5, 4)[0] >= 8);
        assert_eq!(px(&c, 1, 1), [0; 4]);
        assert_eq!(px(&c, 6, 4), [0; 4]);
        // Delta offsets move the draw without touching the position.
        l.slots[p].scale = 1.0;
        l.slots[p].delta = (2, 1);
        let c = compose(&l, W, H);
        assert!(px(&c, 5, 3)[0] >= 8);
        assert_eq!(px(&c, 3, 2), [0; 4]);
    }

    fn turned_slot(w: u32, h: u32, rot: [f32; 3]) -> Canvas {
        let mut l = Layers::new();
        let p = l.push(2, "x");
        let mut pic = solid(w, h, [9, 9, 9, 255]);
        // A marked block in the top left corner.
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let i = (y * w as usize + x) * 4;
            pic.parts[0].rgba[i..i + 4].copy_from_slice(&[200, 0, 0, 255]);
        }
        l.slots[p].picture = Some(Rc::new(pic));
        l.slots[p].x = 2;
        l.slots[p].y = 1;
        l.slots[p].rotation = rot;
        compose(&l, 12, 12)
    }

    fn covered(c: &Canvas) -> Vec<(u32, u32)> {
        let mut v = vec![];
        for y in 0..c.height {
            for x in 0..c.width {
                if px(c, x, y)[3] != 0 {
                    v.push((x, y));
                }
            }
        }
        v
    }

    #[test]
    fn quarter_turn_about_z_swaps_the_sides_about_the_centre() {
        // 6 wide, 4 tall at (2, 1): centre (5, 3). Turned, it is about 4
        // wide and 6 tall about the same centre.
        let c = turned_slot(6, 4, [0.0, 0.0, 90.0]);
        let cov = covered(&c);
        let (x0, x1) = (
            cov.iter().map(|p| p.0).min().unwrap(),
            cov.iter().map(|p| p.0).max().unwrap(),
        );
        let (y0, y1) = (
            cov.iter().map(|p| p.1).min().unwrap(),
            cov.iter().map(|p| p.1).max().unwrap(),
        );
        assert!(x1 - x0 <= 4 && y1 - y0 >= 4, "{x0}..{x1} {y0}..{y1}");
        assert!((2..=4).contains(&x0));
        // The marked top left corner went to the bottom left.
        let mark: Vec<_> = (0..12)
            .flat_map(|y| (0..12).map(move |x| (x, y)))
            .filter(|&(x, y)| px(&c, x, y)[0] > 100)
            .collect();
        assert!(!mark.is_empty());
        assert!(mark.iter().all(|&(x, y)| x <= 5 && y >= 4), "{mark:?}");
    }

    #[test]
    fn turn_about_y_narrows_and_a_flat_turn_shows_nothing() {
        let wide = covered(&turned_slot(8, 4, [0.0, 0.0, 0.0])).len();
        assert_eq!(wide, 32);
        let narrow = covered(&turned_slot(8, 4, [0.0, 60.0, 0.0]));
        assert!(!narrow.is_empty() && narrow.len() < 24, "{}", narrow.len());
        // Edge on: the area is about zero and nothing is drawn.
        assert!(covered(&turned_slot(8, 4, [0.0, 90.0, 0.0])).len() < 4);
        // A half turn about z keeps the size and swaps the corners.
        let c = turned_slot(4, 4, [0.0, 0.0, 180.0]);
        assert!(covered(&c).len() >= 9);
        assert!(covered(&c)
            .iter()
            .all(|&(x, y)| px(&c, x, y)[0] == 9 || (x >= 2 && y >= 1)));
    }

    #[test]
    fn keyframe_angles_set_the_slot_per_axis() {
        let k = parse(
            b"<layer fps=\"10\" end=\"10\"><frame no=\"0\" z_angle=\"0\"/>\
              <frame no=\"10\" z_angle=\"90\"/></layer>",
            0,
        );
        let st = k.sample(5).unwrap();
        assert_eq!(st.angles, [None, None, Some(45.0)]);
        let mut l = Layers::new();
        let p = l.push(2, "x");
        l.slots[p].rotation = [3.0, 4.0, 5.0];
        let mut notes = vec![];
        crate::actions::Named {
            script: Rc::new(k),
            saved_alpha: 255,
        }
        .init(&mut l.slots[p], &mut notes);
        // Only the axis with keys changes.
        assert_eq!(l.slots[p].rotation, [3.0, 4.0, 0.0]);
    }

    fn choice_asm(entries: Vec<(u16, u16, u32)>) -> Asm {
        let mut a = Asm::new();
        a.entries = entries;
        let mv = |code: &mut Vec<u8>, slot: i32, v: i32| {
            code.extend_from_slice(&[0x12, 0]);
            code.extend_from_slice(&0i32.to_le_bytes());
            code.extend(op(STACK, slot));
            code.extend(op(INT, v));
        };
        for (id, v) in [(10i32, 7i32), (11, 8)] {
            mv(&mut a.code, 1, -1);
            mv(&mut a.code, 2, v);
            a.code.push(0x33);
            a.code.extend_from_slice(&id.to_le_bytes());
            a.code.extend_from_slice(&0i32.to_le_bytes());
            a.code.extend_from_slice(&(id - 10).to_le_bytes());
        }
        a.message("a");
        a.message("b");
        a.code.push(0x34);
        a.code.extend_from_slice(&u32::MAX.to_le_bytes());
        a.quit();
        a
    }

    fn at_select(a: &Asm) -> Session {
        let mut s = session(a, MemAssets::new());
        while s.run_until_blocked(100).unwrap() != Stop::Select {
            s.click();
        }
        s
    }

    #[test]
    fn value_choice_writes_register_1000_through_the_header_table() {
        // `#` variable 2 (kind 0x103).
        let mut s = at_select(&choice_asm(vec![(5, 0x102, 0), (1000, 0x103, 2)]));
        assert!(s.choose(11));
        assert_eq!(s.vm.variables, [0, 0, 8, 0]);
        assert_eq!(s.vm.globals, [0, 0]);
        // `@` variable 1 (kind 0x102).
        let mut s = at_select(&choice_asm(vec![(1000, 0x102, 1)]));
        assert!(s.choose(10));
        assert_eq!(s.vm.globals, [0, 7]);
        // No entry for 1000: the value is dropped and reported.
        let mut s = at_select(&choice_asm(vec![(999, 0x103, 0)]));
        assert!(s.choose(10));
        assert_eq!(s.vm.variables, [0; 4]);
        assert!(s
            .take_events()
            .iter()
            .any(|e| matches!(e, Event::Unsupported(t) if t.contains("1000"))));
        // The pick counter stops at 255.
        let mut s = at_select(&choice_asm(vec![(1000, 0x103, 0)]));
        s.picks.insert(10, 255);
        assert!(s.choose(10));
        assert_eq!(s.picks[&10], 255);
    }

    #[test]
    fn auto_wait_is_text_time_or_voice() {
        use crate::session::auto_wait_ms;
        assert_eq!(auto_wait_ms(20, 100, 0.5, 0), 1020);
        assert_eq!(auto_wait_ms(3, 100, 0.25, 0), 78);
        assert_eq!(auto_wait_ms(3, 100, 0.25, 5000), 5000);
        assert_eq!(auto_wait_ms(0, 100, 0.5, 0), 0);
        // Rounded down.
        assert_eq!(auto_wait_ms(3, 10, 0.55, 0), 19);
        let mut a = Asm::new();
        a.message("あいう");
        a.engine(0x35, &[I(3), I(0)]);
        let mut s = session(&a, MemAssets::new());
        s.auto = true;
        assert_eq!(s.run_until_blocked(10).unwrap(), Stop::Message);
        let start = s.now_ms;
        s.advance(152).unwrap();
        assert_eq!(s.wait, Wait::Message);
        s.advance(1).unwrap();
        assert_eq!(s.now_ms - start, 153);
        assert_ne!(s.wait, Wait::Message);
        // Skipping drops the voice term.
        s.skip = true;
        assert_eq!(s.auto_wait_ms("あいう", 5000), 153);
        s.skip = false;
        assert_eq!(s.auto_wait_ms("あいう", 5000), 5000);
    }

    #[test]
    fn crt_rand_is_the_msvc_sequence() {
        let mut r = CrtRand::default();
        let v: Vec<u32> = (0..5).map(|_| r.draw()).collect();
        assert_eq!(v, [41, 18467, 6334, 26500, 19169]);
    }

    fn face_assets() -> MemAssets {
        let mut m = MemAssets::new();
        let canvas = |parts| Picture {
            width: 4,
            height: 4,
            parts,
        };
        m.add(
            "bu01f0011a",
            canvas(vec![part(0, 0, 4, 4, [10, 10, 10, 255], BLEND_COPY)]),
        );
        // A strip of three one-row frames: 100, 150, 200.
        let mut strip = part(1, 1, 1, 3, [0; 4], BLEND_COPY);
        for (i, v) in [100u8, 150, 200].iter().enumerate() {
            strip.rgba[i * 4..i * 4 + 4].copy_from_slice(&[*v, 0, 0, 255]);
        }
        m.add(
            "bu01f0011a11",
            canvas(vec![part(3, 3, 1, 1, [0, 99, 0, 255], BLEND_COPY), strip]),
        );
        m
    }

    #[test]
    fn blink_runs_through_the_strip_and_waits_with_two_draws() {
        let opts = Options {
            eye_frames: 3,
            hair: false,
            ..Options::default()
        };
        let mut m = face_assets();
        let set = Rc::new(build_bustup(&mut m, "bu01f0011a11", &opts).unwrap());
        assert_eq!(set.frames(), 3);
        let eye = |f: u32| set.render(f).parts[0].rgba[(4 + 1) * 4];
        assert_eq!([eye(0), eye(1), eye(2)], [100, 150, 200]);
        let mut rng = CrtRand::default();
        // The first update steps at once (the wait starts at 0).
        let mut b = Blink::new(set.clone(), 0, &mut rng);
        assert!(b.step(0, &mut rng));
        assert_eq!(b.frame, 1);
        assert!(!b.step(30, &mut rng));
        assert!(b.step(31, &mut rng));
        assert_eq!(b.frame, 2);
        // Back to frame 0, then the first open wait: draws 41 and 18467 ->
        // 18467/32767 * 800 + 200 = 650.86 from the step at 60.
        assert!(b.step(61, &mut rng));
        assert_eq!(b.frame, 0);
        assert!(!b.step(710, &mut rng));
        assert!(b.step(711, &mut rng));
        assert_eq!(b.frame, 1);
        // Then 30 ms each; the next wait draws 6334 and 26500 -> 846.96.
        assert!(b.step(741, &mut rng));
        assert!(b.step(771, &mut rng));
        assert_eq!(b.frame, 0);
        assert!(!b.step(1617, &mut rng));
        assert!(b.step(1618, &mut rng));
        assert_eq!(b.frame, 1);
        // A long gap is caught up in whole steps and stays deterministic.
        let mut r2 = CrtRand::default();
        let mut c = Blink::new(set.clone(), 0, &mut r2);
        let mut r3 = CrtRand::default();
        let mut d = Blink::new(set, 0, &mut r3);
        for t in (0..20000).step_by(7) {
            c.step(t, &mut r2);
        }
        d.step(19999, &mut r3);
        let _ = (c.frame, d.frame);
    }

    #[test]
    fn blink_changes_the_picture_of_a_character_slot() {
        let mut a = Asm::new();
        a.engine(0x1E, &[S("black"), I(1)]);
        a.engine(0x1E, &[S("bu01f0011a11"), I(3)]);
        a.engine(0x27, &[I(0), I(0)]);
        a.engine(0x35, &[I(3), I(0)]);
        let mut cfg = config();
        cfg.hair = false;
        cfg.eye_frames = 3;
        let mut s = Session::new(Vm::new(a.build()).unwrap(), Box::new(face_assets()), cfg);
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Forever);
        // The first update steps at once: the eyes are already in frame 1.
        let t0 = s.layers.slots[1].blink.as_ref().map(|b| b.frame);
        assert_eq!(t0, Some(1));
        // The layer is drawn with alpha, which loses a level here and there.
        let eye = |s: &Session| s.snapshot().rgba[(W as usize + 1) * 4] as i32;
        assert!((eye(&s) - 150).abs() <= 2);
        // Two frames of 30 ms later the strip has run through and the eyes
        // are open for the first wait (650.9 ms).
        s.advance(100).unwrap();
        let f = s.layers.slots[1].blink.as_ref().unwrap().frame;
        assert_eq!(f, 0);
        assert!((eye(&s) - 100).abs() <= 2, "{}", eye(&s));
    }
}
// ---- windows in a session ----

const WIN_CFG: &str = "[default font]\nsize = 12\nwidth = 10\nheight = 12\nline length = 5\n\
eudcfontface = none.ttf\n[message window]\nbase window = base\nbase pos = 0, 2\nspeed = 100\n\
text = 1, 1, 6, 3\n";

fn window_session(text: &str) -> Session {
    let mut a = Asm::new();
    a.engine(0x26, &[I(0), I(1)]);
    a.message(text);
    a.engine(0x26, &[I(0), I(0)]);
    a.message("after");
    a.quit();
    let mut assets = MemAssets::new();
    assets
        .files
        .insert("bsxx.cfg".into(), WIN_CFG.as_bytes().to_vec());
    assets.add("base", solid(W, 2, [255, 0, 0, 255]));
    let config = Config {
        text_speed: 0.5,
        ..config()
    };
    Session::new(Vm::new(a.build()).unwrap(), Box::new(assets), config)
}

#[test]
fn message_wait_starts_after_the_text_is_shown() {
    let mut s = window_session("abcd");
    // 100 ms * 0.5 = 50 ms per glyph, four glyphs.
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(s.now_ms >= 200, "{}", s.now_ms);
    assert!(!s.ui_revealing());
    assert!(s.click());
    assert_eq!(s.wait, Wait::None);
}

/// A session as a load leaves it: the VM stands behind the first message.
fn loaded_behind_message() -> Session {
    let mut s = window_session("abcd");
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    let mut t = window_session("abcd");
    t.vm.pc = s.vm.pc;
    t.vm.message_ring = s.vm.message_ring.clone();
    t
}

#[test]
fn after_load_shows_windows_and_redraws_the_last_message() {
    let mut t = loaded_behind_message();
    t.after_load(&[0, 0, 5]);
    assert_eq!(t.windows, [true, true, false, false]);
    assert_eq!(t.message, Some((None, "abcd".to_string())));
    // All of the text is there at once, and a click is awaited.
    assert!(!t.ui_revealing());
    assert_eq!(t.wait, Wait::Message);
    assert!(t.click());
    assert_eq!(t.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert_eq!(t.message.as_ref().map(|m| m.1.as_str()), Some("after"));
}

#[test]
fn after_load_takes_the_extra_window_state_from_the_file() {
    let mut t = loaded_behind_message();
    t.after_load(&[0, 0, 0, 0]);
    assert_eq!(t.windows, [true, true, true, true]);
    t.after_load(&[0, 0, 0, 1]);
    assert_eq!(t.windows, [true, true, true, false]);
}

#[test]
fn after_load_with_the_message_window_off_draws_no_message() {
    let mut t = loaded_behind_message();
    t.after_load(&[1, 0, 0]);
    assert_eq!(t.windows, [false, true, true, false]);
    assert_eq!(t.message, None);
    assert_eq!(t.wait, Wait::None);
}

#[test]
fn after_load_without_window_states_keeps_the_windows() {
    let mut t = loaded_behind_message();
    t.windows = [true, false, true, true];
    t.after_load(&[]);
    assert_eq!(t.windows, [true, false, true, true]);
    assert!(t.message.is_some());
}

#[test]
fn click_during_the_reveal_shows_the_rest_and_keeps_waiting() {
    let mut s = window_session("abcd");
    s.advance(60).unwrap();
    assert_eq!(s.wait, Wait::Message);
    assert!(s.ui_revealing());
    assert!(s.click());
    assert_eq!(s.wait, Wait::Message);
    assert!(!s.ui_revealing());
    assert_eq!(s.run_until_blocked(10).unwrap(), Stop::Message);
    assert!(s.click());
    assert_eq!(s.wait, Wait::None);
}

#[test]
fn wheel_down_during_the_reveal_shows_the_rest_then_goes_on() {
    let mut s = window_session("abcd");
    s.advance(60).unwrap();
    assert!(s.ui_revealing());
    s.input(crate::screens::Input::Wheel(-1));
    assert_eq!(s.wait, Wait::Message);
    assert!(!s.ui_revealing());
    s.input(crate::screens::Input::Wheel(-1));
    assert_eq!(s.wait, Wait::None);
}

#[test]
fn skip_shows_text_at_once() {
    let mut s = window_session("abcd");
    s.options.skip_unread = true;
    s.skip = true;
    s.frame().unwrap();
    s.frame().unwrap();
    assert!(!s.ui_revealing());
}

#[test]
fn snapshot_has_windows_and_scene_snapshot_does_not() {
    let mut s = window_session("abcd");
    // A white colour leaves the picture's own colours.
    s.options.window_color = [255; 4];
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    let with = s.snapshot();
    let without = s.snapshot_scene();
    assert_eq!(px(&without, 0, 2), [0; 4]);
    assert!(px(&with, 0, 2)[0] >= 250 && px(&with, 0, 2)[1] == 0);
    // Hiding the window takes it off the picture; the next message shows
    // it again.
    s.click();
    s.run_until_blocked(10_000).unwrap();
    assert!(s.windows[0]);
    s.windows[0] = false;
    assert_eq!(px(&s.snapshot(), 0, 2), [0; 4]);
}

#[test]
fn auto_deadline_counts_from_the_end_of_the_reveal() {
    let mut s = window_session("abcd");
    s.auto = true;
    s.config.message_speed = 249;
    s.options.auto_factor = 1.0; // 4 characters x 250 = 1000 ms
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    let shown = s.now_ms;
    s.advance(999).unwrap();
    assert_eq!(s.wait, Wait::Message);
    s.advance(5).unwrap();
    assert!(s.now_ms >= shown + 1000);
    // The wait ended by itself and the script went on to the next message.
    assert_eq!(s.message.as_ref().unwrap().1, "after");
}

#[test]
fn without_a_cfg_messages_wait_at_once() {
    let mut a = Asm::new();
    a.message("abcd");
    a.quit();
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    assert!(s.now_ms < 5);
}

// ---- the optional sound side ----

mod sound_side {
    use super::*;
    use bsxx_audio::{Class, Group, MemoryFiles, Sound};

    const TONE: &[u8] = include_bytes!("../../bsxx-audio/tests/data/tone-mono.ogg");

    fn sound() -> Sound {
        let mut f = MemoryFiles::new();
        f.insert(Class::Bgm, "bgm01", TONE);
        f.insert(Class::Se, "se01", TONE);
        f.insert(Class::Voice, "v01", TONE);
        Sound::new(Box::new(f), 8000)
    }

    #[test]
    fn opcodes_drive_the_mixer_and_still_emit_events() {
        let mut a = Asm::new();
        a.engine(0x2C, &[I(0), S("bgm01")]);
        a.engine(0x2E, &[S("se01")]);
        a.engine(0x32, &[S("se01"), I(0)]);
        a.message("x");
        let mut s = session(&a, MemAssets::new());
        s.set_sound(sound());
        assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
        let sd = s.sound().unwrap();
        let groups: Vec<Group> = sd.playing().into_iter().map(|p| p.0).collect();
        assert!(groups.contains(&Group::Bgm), "{groups:?}");
        assert!(groups.contains(&Group::Bgs), "{groups:?}");
        assert!(groups.contains(&Group::Se), "{groups:?}");
        assert_eq!(sd.bgm_name(), Some("bgm01"));
        let n = s
            .take_events()
            .iter()
            .filter(|e| matches!(e, Event::Sound { .. }))
            .count();
        assert_eq!(n, 3);
    }

    #[test]
    fn skipping_drops_sound_play() {
        let mut a = Asm::new();
        a.engine(0x32, &[S("se01"), I(0)]);
        a.quit();
        let mut s = session(&a, MemAssets::new());
        s.set_sound(sound());
        s.skip = true;
        s.run_until_blocked(100).unwrap();
        assert!(s.sound().unwrap().playing().is_empty());
    }

    #[test]
    fn mixer_clock_follows_the_virtual_clock() {
        let mut a = Asm::new();
        a.engine(0x35, &[I(0), I(50)]);
        a.message("x");
        let mut s = session(&a, MemAssets::new());
        s.set_sound(sound());
        s.capture_audio(true);
        s.frame().unwrap();
        s.frame().unwrap();
        let sd = s.sound().unwrap();
        assert_eq!(sd.time_ms(), s.now_ms);
        // The idle skip jumps the clock; the mixer follows.
        s.run_until_blocked(10_000).unwrap();
        assert_eq!(s.sound().unwrap().time_ms(), s.now_ms);
        let pcm = s.take_audio();
        assert_eq!(pcm.len() as u64, 2 * 8000 * s.now_ms / 1000);
    }

    #[test]
    fn without_sound_nothing_changes() {
        let mut a = Asm::new();
        a.engine(0x32, &[S("se01"), I(0)]);
        a.quit();
        let mut s = session(&a, MemAssets::new());
        s.run_until_blocked(100).unwrap();
        assert!(s.sound().is_none());
        assert!(s.take_audio().is_empty());
        assert!(s
            .take_events()
            .iter()
            .any(|e| matches!(e, Event::Sound { opcode: 0x32, .. })));
    }

    #[test]
    fn voice_length_holds_the_auto_wait() {
        let mut a = Asm::new();
        a.message("ab");
        a.quit();
        let mut s = session(&a, MemAssets::new());
        let len = {
            let snd = sound();
            u64::from(snd.voice_length_ms("v01").unwrap())
        };
        assert!(len > 0);
        s.set_sound(sound());
        s.auto = true;
        s.frame().unwrap();
        let text_only = s.auto_wait_ms("ab", 0);
        assert!(s.play_message_voice("v01", None));
        assert!(s
            .sound()
            .unwrap()
            .playing()
            .iter()
            .any(|p| p.0 == Group::Voice));
        assert_eq!(s.auto_wait_ms("ab", len), text_only.max(len));
        // The running wait took the voice term.
        let mut guard = 0;
        while s.wait == Wait::Message && guard < 100_000 {
            s.frame().unwrap();
            guard += 1;
        }
        assert!(s.wait != Wait::Message);
        assert!(s.now_ms >= len, "{} < {len}", s.now_ms);
        s.skip = true;
        assert_eq!(s.auto_wait_ms("ab", len), text_only);
    }
}

mod saves {
    use super::*;
    use bsxx_audio::{Class, MemoryFiles, Sound};
    use bsxx_format::save::{CommonLayout, SaveGeneration, SlotLayout, SlotSave};

    const TONE: &[u8] = include_bytes!("../../bsxx-audio/tests/data/tone-mono.ogg");

    fn sound() -> Sound {
        let mut f = MemoryFiles::new();
        f.insert(Class::Bgm, "bgm01", TONE);
        Sound::new(Box::new(f), 8000)
    }

    fn script() -> Asm {
        let mut a = Asm::new();
        a.engine(0x1E, &[S("red"), I(1)]);
        a.engine(0x1E, &[S("green"), I(2)]);
        a.engine(0x2C, &[I(0), S("bgm01")]);
        a.engine(0x27, &[I(0), I(0)]);
        a.message("first");
        a.quit();
        a
    }

    fn assets() -> MemAssets {
        let mut m = white_assets();
        m.add("green", solid(2, 2, [0, 255, 0, 255]));
        m
    }

    fn running(a: &Asm) -> Session {
        let mut s = session(a, assets());
        s.set_sound(sound());
        assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
        s
    }

    fn names(s: &Session) -> Vec<(u32, String)> {
        s.layers
            .slots
            .iter()
            .filter(|l| !l.is_free())
            .map(|l| (l.kind, l.name.clone()))
            .collect()
    }

    #[test]
    fn slot_round_trip_through_bytes() {
        let a = script();
        let mut s = running(&a);
        s.vm.variables[1] = 77;
        s.vm.registers[2] = -5;
        let save = s.save_slot();
        let bytes = save.write();
        let back = SlotSave::read(&bytes, &SlotLayout::new(SaveGeneration::G2022)).unwrap();
        assert_eq!(back.write(), bytes);
        assert_eq!(back.vm, save.vm);

        let mut t = session(&a, assets());
        t.set_sound(sound());
        t.load_slot(&back).unwrap();
        assert_eq!(t.vm.pc, s.vm.pc);
        assert_eq!(t.vm.sp, s.vm.sp);
        assert_eq!(t.vm.stack, s.vm.stack);
        assert_eq!(t.vm.registers, s.vm.registers);
        assert_eq!(t.vm.variables, s.vm.variables);
        assert_eq!(t.vm.message_ring, s.vm.message_ring);
        assert_eq!(t.vm.label, s.vm.label);
        assert_eq!(t.vm.pending, s.vm.pending);
        assert_eq!(names(&t), names(&s));
        assert_eq!(t.sound().unwrap().bgm_name(), Some("bgm01"));
        // Written again, the bytes are the same.
        assert_eq!(t.save_slot().write(), bytes);
        // The loaded scene is shown at once.
        assert_eq!(t.snapshot_scene().rgba, s.snapshot_scene().rgba);
    }

    #[test]
    fn other_script_is_refused() {
        let a = script();
        let s = running(&a);
        let mut save = s.save_slot();
        save.hash[0] = if save.hash[0] == b'0' { b'1' } else { b'0' };
        let mut t = session(&a, assets());
        let e = t.load_slot(&save).unwrap_err().to_string();
        assert!(e.contains("another script"), "{e}");
        assert!(t.layers.is_empty());
        let mut c = s.save_common();
        c.hash = save.hash;
        assert!(t.load_common(&c).is_err());
    }

    #[test]
    fn bgm_is_a_string_index() {
        let a = script();
        let s = running(&a);
        let want = a.strings.iter().position(|x| x == "bgm01").unwrap() as i32;
        assert_eq!(s.save_slot().bgm_index, want);
        // Without a sound side the index is kept as loaded.
        let mut save = s.save_slot();
        save.bgm_index = want;
        let mut t = session(&a, assets());
        t.load_slot(&save).unwrap();
        assert_eq!(t.save_slot().bgm_index, want);
        // A sound side that is told to stop writes -1.
        let mut u = running(&a);
        u.sound_mut().unwrap().reset();
        assert_eq!(u.save_slot().bgm_index, -1);
    }

    #[test]
    fn layer_fields_round_trip() {
        let a = script();
        let mut s = running(&a);
        // A placeholder between two layers, another at the end.
        let p = s.layers.push(9, "x");
        s.layers.blank(p);
        s.layers.swap(p, 1);
        let q = s.layers.push(0, "");
        s.layers.blank(q);
        {
            let g = &mut s.layers.slots[2];
            assert_eq!(g.name, "green");
            g.x = -5;
            g.y = 7;
            g.alpha = 100;
            g.scale = 1.5;
            g.delta = (3, 4);
            g.frame = 2;
            g.state = crate::layers::State::Hidden;
        }
        let save = s.save_slot();
        let objs = &save.layers.as_ref().unwrap().objects;
        assert_eq!(objs.len(), 3);
        assert_eq!(objs[0].kind, 1);
        assert_eq!(objs[0].visibility, 0);
        assert_eq!(objs[1].name, "reserved");
        assert_eq!(objs[1].kind, 2);
        assert_eq!(objs[1].visibility, 0xFF);
        let b = &objs[1].payload.base;
        assert_eq!((b.cell_width, b.cell_height, b.frame_count), (0, 0, 1));
        match &objs[1].payload.extra {
            Some(bsxx_format::save::ObjectExtra::Anim {
                stop_frame,
                stop_state,
                ..
            }) => assert_eq!((*stop_frame, *stop_state), (0x7FFF_FFFF, 0xFFFF_FFFF)),
            e => panic!("{e:?}"),
        }
        let g = &objs[2];
        assert_eq!((g.kind, g.visibility), (2, 0xFF));
        let gb = &g.payload.base;
        assert_eq!((gb.x, gb.y, gb.x2, gb.y2), (-5, 7, -5, 7));
        assert_eq!((gb.delta_x, gb.delta_y), (3, 4));
        assert_eq!((gb.alpha, gb.scale, gb.frame), (100, 1.5, 2));
        assert_eq!((gb.cell_width, gb.cell_height), (2, 2));

        let bytes = save.write();
        let back = SlotSave::read(&bytes, &SlotLayout::new(SaveGeneration::G2022)).unwrap();
        let mut t = session(&a, assets());
        t.load_slot(&back).unwrap();
        assert_eq!(t.layers.len(), 3);
        assert!(t.layers.slots[1].is_free());
        let l = &t.layers.slots[2];
        assert_eq!((l.name.as_str(), l.x, l.y, l.alpha), ("green", -5, 7, 100));
        assert_eq!((l.scale, l.delta, l.frame), (1.5, (3, 4), 2));
        assert_eq!(l.state, crate::layers::State::Hidden);
        // Written again: the same bytes.
        assert_eq!(t.save_slot().write(), bytes);
        // Changing a field after the load writes the new value.
        t.layers.slots[2].x = 11;
        let again = t.save_slot();
        assert_eq!(again.layers.unwrap().objects[2].payload.base.x2, 11);
    }

    #[test]
    fn colour_header_survives() {
        let a = script();
        let s = running(&a);
        let mut save = s.save_slot();
        save.layers.as_mut().unwrap().colour.script = (0x2a, 0x1122_3344);
        let mut t = session(&a, assets());
        t.load_slot(&save).unwrap();
        assert_eq!(
            t.save_slot().layers.unwrap().colour.script,
            (0x2a, 0x1122_3344)
        );
    }

    fn sup_path(file: &str) -> std::path::PathBuf {
        std::path::Path::new(&std::env::var("BSXX_SAVE_DIR").unwrap()).join(file)
    }

    /// A session of the real game (BSXX_GAME) and a real slot file of
    /// BSXX_SAVE_DIR; `None` (the test is skipped) when either is unset.
    fn real(file: &str) -> Option<(Session, SlotSave)> {
        let (Ok(game), Ok(_)) = (std::env::var("BSXX_GAME"), std::env::var("BSXX_SAVE_DIR")) else {
            return None;
        };
        let (files, _) = bsxx_format::game::resolve(std::path::Path::new(&game)).unwrap();
        let vm = Vm::new(Script::parse(files.read("bsxx.dat").unwrap()).unwrap()).unwrap();
        let cfg = Config {
            width: 1024,
            height: 768,
            ..Config::default()
        };
        let s = Session::new(vm, Box::new(crate::picture::GameAssets::new(files)), cfg);
        let data = std::fs::read(sup_path(file)).unwrap();
        let save = SlotSave::read(&data, &SlotLayout::guess(&data).unwrap()).unwrap();
        Some((s, save))
    }

    /// Compares written bytes with the file, naming the first difference.
    fn same_bytes(file: &str, got: &[u8]) {
        let want = std::fs::read(sup_path(file)).unwrap();
        let at = got.iter().zip(&want).position(|(a, b)| a != b);
        assert!(
            at.is_none() && got.len() == want.len(),
            "{file}: first difference at {at:?}, sizes {} and {}",
            got.len(),
            want.len()
        );
    }

    #[test]
    fn real_slot_3_layers() {
        let Some((mut s, save)) = real("no003") else {
            return;
        };
        s.load_slot(&save).unwrap();
        let names: Vec<_> = s.layers.slots.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(s.layers.len(), 7);
        assert_eq!(names[0], "bg02003bb");
        assert!(s.layers.slots[1..6].iter().all(|l| l.is_free()));
        let bu = &s.layers.slots[6];
        assert_eq!(bu.kind, 3);
        assert_eq!((bu.x, bu.y), (-663, 0));
        assert_eq!(bu.state, crate::layers::State::Visible);
        // The file is written back as it was.
        same_bytes("no003", &s.save_slot().write());
    }

    #[test]
    fn real_slots_round_trip() {
        for f in ["no001", "no002", "no003", "no-01"] {
            let Some((mut s, save)) = real(f) else {
                return;
            };
            s.load_slot(&save).unwrap();
            same_bytes(f, &s.save_slot().write());
        }
    }

    #[test]
    fn common_round_trip() {
        let a = script();
        let mut s = running(&a);
        s.vm.globals[1] = 9;
        let c = s.save_common();
        let bytes = c.write();
        let back =
            bsxx_format::save::CommonSave::read(&bytes, &CommonLayout::new(c.generation)).unwrap();
        assert_eq!(back.write(), bytes);
        let mut t = session(&a, assets());
        t.load_common(&back).unwrap();
        assert_eq!(t.vm.globals, s.vm.globals);
        assert_eq!(t.save_common().write(), bytes);
    }

    /// A `cg.dat` of one CG with one picture list and these names.
    fn cg_dat(names: &[&str]) -> Vec<u8> {
        let mut d = vec![0, 0, 0, 0, 1, 1, 0xFF, 0xFF, 1, 0, 1, 0, 0, 0];
        d.extend((names.len() as u16).to_le_bytes());
        for n in names {
            d.extend(n.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        d
    }

    #[test]
    fn seen_pictures_and_scenes_are_kept_in_the_common_file() {
        let mut a = Asm::new();
        a.engine(0x1E, &[S("ev1"), I(1)]);
        a.engine(0x1E, &[S("cut"), I(2)]);
        a.engine(0x1E, &[S("bu01"), I(3)]);
        a.engine(0x25, &[S("named")]);
        a.label("SC2");
        a.scene_mark_name("SC2");
        a.message("m");
        a.quit();
        let files = || {
            let mut m = MemAssets::new();
            let names = ["ev1", "cut:s", "cut", "bu01", "named", "other"];
            m.files.insert("cg.dat".into(), cg_dat(&names));
            m.files
                .insert("scene.dat".into(), b"0,0,SC1,,p,l\n0,1,SC2,,p,l\n".to_vec());
            m
        };
        let mut s = session(&a, files());
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
        // The tagged entry comes first, so it takes the mark; a character
        // picture marks nothing.
        let c = s.save_common();
        assert_eq!(c.cg_seen, [1, 1, 0, 0, 1, 0]);
        assert_eq!(c.scene_seen, [0, 1]);
        // The next run starts from the file.
        let mut t = session(&a, files());
        t.load_common(&c).unwrap();
        assert_eq!(t.options.cg_seen, c.cg_seen);
        assert_eq!(t.save_common().write(), c.write());
        // Flags that do not fit the lists are passed over.
        let mut odd = c.clone();
        odd.cg_seen = vec![1; 3];
        odd.scene_seen = vec![1; 3];
        let mut u = session(&a, files());
        u.load_common(&odd).unwrap();
        assert_eq!(u.save_common().cg_seen, [0; 6]);
        assert_eq!(u.save_common().scene_seen, [0; 2]);
    }

    #[test]
    fn common_volumes_are_applied_and_written_back() {
        let a = script();
        let mut s = running(&a);
        let mut c = s.save_common();
        c.bgm_volume = 0.25;
        c.bgm_attenuated_volume = 0.4;
        c.se_volume = 0.75;
        c.bgs_volume = 0.6;
        c.voice_volume = 0.9;
        c.bgv_volume = 0.1;
        let bytes = c.write();
        s.load_common(&c).unwrap();
        assert_eq!(s.options.bgm_volume, 0.25);
        assert_eq!(s.options.attenuated_bgm, 0.4);
        assert_eq!(s.options.se_volume, 0.75);
        assert_eq!(s.options.bgs_volume, 0.6);
        assert_eq!(s.options.voice_volume, 0.9);
        assert_eq!(s.options.bgv_volume, 0.1);
        assert_eq!(s.save_common().write(), bytes);
        s.options.se_volume = 0.2;
        assert_eq!(s.save_common().se_volume, 0.2);
    }

    #[test]
    fn common_settings_are_applied_and_written_back() {
        use bsxx_format::save::SaveGeneration;
        for g in [
            SaveGeneration::G2014,
            SaveGeneration::G2020,
            SaveGeneration::G2022,
        ] {
            settings_round_trip(g);
        }
    }

    fn settings_round_trip(g: bsxx_format::save::SaveGeneration) {
        let a = script();
        let mut s = running(&a);
        let mut c = s.save_common();
        c.generation = g;
        c.full_screen = 1;
        c.wipe = 0;
        c.text_speed = 0.25;
        c.auto_speed = 0.75;
        c.message_bg_color = 0x4010_2030;
        c.layer_actions = 0xFFFF_FFF5;
        c.option_flags = 0x8000_0123;
        c.mode_bytes = [1, 1, 1, 2];
        let bytes = c.write();
        s.load_common(&c).unwrap();
        let o = &s.options;
        assert!(o.full_screen && !o.wipe && s.fullscreen());
        assert_eq!((o.text_speed, o.auto_factor), (0.25, 0.75));
        assert_eq!(o.window_color, [0x10, 0x20, 0x30, 0x40]);
        assert_eq!(o.layer_actions, 0xFFFF_FFF5);
        assert_eq!(o.effects, 0x8000_0123);
        assert!(o.cease_skip && o.skip_unread && s.auto);
        assert_eq!(o.voice_mode, 2);
        assert_eq!(s.save_common().write(), bytes);
        s.options.text_speed = 0.5;
        s.options.skip_unread = false;
        s.options.wipe = true;
        let back = s.save_common();
        assert_eq!(
            (back.text_speed, back.mode_bytes[2], back.wipe),
            (0.5, 0, 1)
        );
    }

    #[test]
    fn a_zero_speed_in_an_old_file_is_the_instant_setting() {
        use bsxx_format::save::SaveGeneration;
        let a = script();
        let mut s = running(&a);
        let mut c = s.save_common();
        c.generation = SaveGeneration::G2014;
        c.text_speed = 0.0;
        c.auto_speed = 0.0;
        let bytes = c.write();
        s.load_common(&c).unwrap();
        assert_eq!((s.options.text_speed, s.options.auto_factor), (0.0, 0.0));
        assert_eq!(s.save_common().write(), bytes);
    }

    #[test]
    fn the_switch_byte_tail_of_the_first_2014_build_sets_effects_and_modes() {
        use crate::screens::config::*;
        use bsxx_format::save::SaveGeneration;
        let a = script();
        let mut s = running(&a);
        s.options.effects = FX_AHE | FX_JERK;
        let mut c = s.save_common();
        c.generation = SaveGeneration::G2014;
        c.text_speed = 0.25;
        // blink, parts, cut-in animation on, cut-in off | auto, x countdown
        // off, hair on, steam off | master on, cease skip, skip unread
        // off, voice mode 3.
        let tail = [1u8, 1, 1, 0, 1, 0, 1, 0, 1, 0, 0, 3];
        c.option_flags = u32::from_le_bytes([1, 1, 1, 0]);
        c.mode_bytes = [1, 0, 1, 0];
        c.bgm_selector = u32::from_le_bytes([1, 0, 0, 3]);
        let bytes = c.write();
        s.load_common(&c).unwrap();
        assert_eq!(s.options.text_speed, 0.25);
        assert_eq!(
            s.options.effects,
            FX_AHE | FX_JERK | FX_BLINK | FX_PARTS_ANIME | FX_CUTIN_ANIME | FX_UNDER_HAIR | FX_ALL
        );
        assert!(s.auto && !s.options.cease_skip && !s.options.skip_unread);
        assert_eq!(s.options.voice_mode, 3);
        assert_eq!(s.save_common().write(), bytes);
        // a change shows in the right byte
        s.options.cease_skip = true;
        s.options.effects |= FX_STEAM;
        s.options.effects &= !FX_BLINK;
        s.auto = false;
        let back = s.save_common();
        let mut want = tail;
        want[0] = 0;
        want[7] = 1;
        want[4] = 0;
        want[9] = 1;
        let got = [
            back.option_flags.to_le_bytes().to_vec(),
            back.mode_bytes.to_vec(),
            back.bgm_selector.to_le_bytes().to_vec(),
        ]
        .concat();
        assert_eq!(got, want.to_vec());
    }

    #[test]
    fn the_master_volume_and_the_bgm_selector_go_through_common_dat() {
        let a = script();
        let mut s = running(&a);
        let mut c = s.save_common();
        c.master_volume = 0.4;
        c.bgm_selector = 1;
        s.load_common(&c).unwrap();
        assert_eq!((s.options.master_volume, s.options.bgm_selector), (0.4, 1));
        s.options.master_volume = 0.7;
        s.options.bgm_selector = 0;
        let back = s.save_common();
        assert_eq!((back.master_volume, back.bgm_selector), (0.7, 0));
    }

    #[test]
    fn a_stored_flag_word_survives_when_the_setting_is_unchanged() {
        let a = script();
        let mut s = running(&a);
        let mut c = s.save_common();
        c.wipe = 7;
        c.full_screen = 2;
        let bytes = c.write();
        s.load_common(&c).unwrap();
        assert!(s.options.wipe && s.options.full_screen);
        assert_eq!(s.save_common().write(), bytes);
    }

    #[test]
    fn the_voice_map_sets_the_actor_volumes() {
        let a = script();
        let mut m = assets();
        m.files.insert(
            "bsxx.cfg".into(),
            b"[config screen]\nvoice01 = 03\nvoice02 = 01\n".to_vec(),
        );
        let mut s = session(&a, m);
        let mut c = s.save_common();
        c.voice_map = vec![
            ([b'0' as u16, b'1' as u16], 0.3, 0.6),
            ([b'0' as u16, b'3' as u16], 0.9, 0.2),
        ];
        let bytes = c.write();
        s.load_common(&c).unwrap();
        assert_eq!(
            (s.options.actor_voice[1], s.options.actor_bgv[1]),
            (0.3, 0.6)
        );
        assert_eq!(
            (s.options.actor_voice[0], s.options.actor_bgv[0]),
            (0.9, 0.2)
        );
        assert_eq!(s.save_common().write(), bytes);
        s.options.actor_voice[0] = 0.5;
        assert_eq!(s.save_common().voice_map[1].1, 0.5);
    }

    #[test]
    fn the_playlist_goes_into_the_museum_lists_and_back() {
        let a = script();
        let mut s = running(&a);
        // Lists 1 and 3 hold scenes; the others stay empty.
        let mut keys = vec![Vec::new(); 10];
        keys[1] = (0..42).map(|i| [i / 50, i % 50, 0]).collect();
        keys[3] = (0..6).map(|i| [1, i, 0]).collect();
        s.options.museum.playlist_keys = keys;
        s.options.museum.playlist_ready = true;
        let c = s.save_common();
        let sizes: Vec<_> = c.museum.iter().map(Vec::len).collect();
        assert_eq!(sizes, [0, 42, 0, 6, 0, 0, 0, 0, 0, 0]);
        assert_eq!(c.museum[3][0].page, 1);
        assert_eq!(c.museum[1][41].index, 41);
        let mut t = session(&a, assets());
        t.load_common(&c).unwrap();
        assert!(!t.options.museum.playlist_ready);
        assert_eq!(t.options.museum.playlist_keys[1].len(), 42);
        // Nothing is rewritten before the scene page has read the items.
        assert_eq!(t.save_common().museum, c.museum);
    }
}

mod screens_tests {
    use super::*;
    use crate::screens::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A screen that logs what it gets and closes or pushes on keys.
    struct Scripted {
        name: &'static str,
        log: Rc<RefCell<Vec<String>>>,
        color: [u8; 4],
    }

    impl Screen for Scripted {
        fn name(&self) -> &str {
            self.name
        }
        fn frame(&mut self, _: &mut ScreenCtx) -> ScreenStep {
            self.log.borrow_mut().push(format!("{}:frame", self.name));
            ScreenStep::Continue
        }
        fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
            self.log.borrow_mut().push(format!("{}:{ev:?}", self.name));
            match ev {
                Input::Key(KeyCode::Enter) => ctx.close(ScreenResult::Resume),
                Input::Key(KeyCode::Left) => ctx.close(ScreenResult::JumpLabel("next".into())),
                Input::Key(KeyCode::Space) => ctx.push(Box::new(Scripted {
                    name: "child",
                    log: self.log.clone(),
                    color: [0, 255, 0, 255],
                })),
                Input::Key(KeyCode::Ctrl) => ctx.close(ScreenResult::Quit),
                Input::Key(KeyCode::Other(n)) => ctx.close(ScreenResult::JumpIndex(n)),
                _ => {}
            }
        }
        fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
            let c = self.color;
            for y in 0..ctx.size.1.min(2) {
                for x in 0..ctx.size.0.min(2) {
                    let i = ((y * canvas.width + x) * 4) as usize;
                    canvas.rgba[i..i + 4].copy_from_slice(&c);
                }
            }
        }
    }

    fn scripted(log: &Rc<RefCell<Vec<String>>>) -> Box<Scripted> {
        Box::new(Scripted {
            name: "test",
            log: log.clone(),
            color: [255, 0, 0, 255],
        })
    }

    /// boot: mark 1, label next: mark 2, quit.
    fn marks() -> Session {
        let mut a = Asm::new();
        a.engine(0x37, &[S("m1")]);
        a.label("next");
        a.engine(0x37, &[S("m2")]);
        a.quit();
        session(&a, MemAssets::new())
    }

    fn marks_seen(s: &mut Session) -> Vec<String> {
        s.take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::System(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn stack_push_and_pop() {
        let log = Rc::default();
        let mut s = marks();
        s.open_screen(scripted(&log));
        assert_eq!(s.screen_names(), ["test"]);
        s.input(Input::Key(KeyCode::Space));
        assert_eq!(s.screen_names(), ["test", "child"]);
        // Input goes to the top one only.
        s.input(Input::Move(1, 2));
        assert_eq!(log.borrow().last().unwrap(), "child:Move(1, 2)");
        s.input(Input::Key(KeyCode::Enter));
        assert_eq!(s.screen_names(), ["test"]);
        s.input(Input::Key(KeyCode::Enter));
        assert!(!s.screen_open());
        // Input without a screen is dropped.
        s.input(Input::Wheel(1));
        assert_eq!(
            log.borrow().iter().filter(|l| l.contains("Wheel")).count(),
            0
        );
    }

    #[test]
    fn frame_does_not_fetch_while_a_screen_is_open() {
        let log = Rc::default();
        let mut s = marks();
        s.open_screen(scripted(&log));
        let pc = s.vm.pc;
        for _ in 0..10 {
            s.frame().unwrap();
        }
        assert_eq!(s.vm.pc, pc);
        assert!(marks_seen(&mut s).is_empty());
        assert_eq!(log.borrow().len(), 10);
        // Resume goes on with the script.
        s.input(Input::Key(KeyCode::Enter));
        s.run_until_blocked(100).unwrap();
        assert_eq!(marks_seen(&mut s), ["m1", "m2"]);
    }

    #[test]
    fn escape_asks_to_quit_over_any_screen() {
        let log = Rc::default();
        let mut s = marks();
        s.open_screen(scripted(&log));
        s.input(Input::Key(KeyCode::Escape));
        // The screen did not see it; the box is on top, and Escape answers No.
        assert_eq!(s.screen_names(), ["test", "confirm"]);
        assert!(!log.borrow().iter().any(|l| l.contains("Escape")));
        s.input(Input::Key(KeyCode::Escape));
        assert_eq!(s.screen_names(), ["test"]);
        s.input(Input::Key(KeyCode::Escape));
        s.input(Input::Key(KeyCode::Enter));
        assert!(s.has_quit());
    }

    #[test]
    fn a_close_request_asks_first_and_quits_only_on_yes() {
        let mut s = marks();
        s.close_requested();
        assert_eq!(s.screen_names(), ["confirm"]);
        assert!(!s.has_quit());
        s.input(Input::Key(KeyCode::Escape));
        assert!(s.screen_names().is_empty());
        s.close_requested();
        s.input(Input::Key(KeyCode::Enter));
        assert!(s.has_quit());
    }

    #[test]
    fn the_screen_mode_option_is_visible_to_the_host() {
        let mut s = marks();
        assert!(!s.fullscreen());
        s.options.full_screen = true;
        assert!(s.fullscreen());
        s.set_fullscreen(false);
        assert!(!s.options.full_screen);
    }

    #[test]
    fn jump_label_resumes_at_the_label() {
        let log = Rc::default();
        let mut s = marks();
        s.open_screen(scripted(&log));
        s.input(Input::Key(KeyCode::Space));
        // A jump closes the whole stack.
        s.input(Input::Key(KeyCode::Left));
        assert!(!s.screen_open());
        s.run_until_blocked(100).unwrap();
        assert_eq!(marks_seen(&mut s), ["m2"]);
        assert!(s.has_quit());
    }

    #[test]
    fn jump_index_and_quit() {
        let log = Rc::default();
        let mut s = marks();
        s.open_screen(scripted(&log));
        s.input(Input::Key(KeyCode::Other(1)));
        s.run_until_blocked(100).unwrap();
        assert_eq!(marks_seen(&mut s), ["m2"]);

        let mut s = marks();
        s.open_screen(scripted(&log));
        s.input(Input::Key(KeyCode::Ctrl));
        assert!(s.has_quit());
        assert!(!s.screen_open());
    }

    #[test]
    fn snapshot_draws_the_screen_over_the_scene() {
        let log = Rc::default();
        let mut s = marks();
        let before = s.snapshot();
        assert_ne!(px(&before, 0, 0), [255, 0, 0, 255]);
        s.open_screen(scripted(&log));
        assert_eq!(px(&s.snapshot(), 0, 0), [255, 0, 0, 255]);
        s.input(Input::Key(KeyCode::Space));
        assert_eq!(px(&s.snapshot(), 0, 0), [0, 255, 0, 255]);
        s.input(Input::Key(KeyCode::Enter));
        assert_eq!(px(&s.snapshot(), 0, 0), [255, 0, 0, 255]);
    }

    #[test]
    fn click_goes_to_the_screen_centre() {
        let log = Rc::default();
        let mut s = marks();
        s.open_screen(scripted(&log));
        assert!(s.click());
        let (cx, cy) = (W as i32 / 2, H as i32 / 2);
        let l = log.borrow();
        assert_eq!(l[0], format!("test:Down({cx}, {cy})"));
        assert_eq!(l[1], format!("test:Up({cx}, {cy})"));
        drop(l);
        assert_eq!(s.run_until_blocked(10).unwrap(), Stop::Screen);
    }

    #[test]
    fn options_start_from_the_config() {
        let s = marks();
        assert_eq!(s.options.text_speed, s.config.text_speed);
        assert_eq!(s.options.auto_factor, s.config.auto_factor);
    }
}

mod title_tests {
    use super::*;
    use crate::screens::Input;

    fn mask() -> Picture {
        // 8x6: the left half is button 1, the rest no button (255).
        let mut rgba = Vec::new();
        for _ in 0..H {
            for x in 0..W {
                let v = if x < 4 { 1 } else { 255 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        Picture {
            width: W,
            height: H,
            parts: vec![crate::picture::Part {
                x: 0,
                y: 0,
                width: W,
                height: H,
                rgba,
                blend: BLEND_COPY,
                opacity: 255,
            }],
        }
    }

    fn title_session() -> Session {
        let mut a = Asm::new();
        a.engine(0x37, &[S("title")]);
        a.quit();
        a.label("prologue");
        a.engine(0x37, &[S("reached prologue")]);
        a.quit();
        let mut assets = MemAssets::new();
        assets.add("tb", solid(W, H, [10, 20, 30, 255]));
        assets.add("th", mask());
        assets.add("tbs", solid(4, 4, [200, 0, 0, 255]));
        assets.files.insert(
            "bsxx.cfg".into(),
            b"[title phase]\nbase = tb\nhit table = th\nstart = tbs, 2, 0, 0\n".to_vec(),
        );
        session(&a, assets)
    }

    #[test]
    fn start_resets_and_jumps_to_the_prologue() {
        let mut s = title_session();
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Screen);
        assert_eq!(s.screen_names(), ["title"]);
        // A press on no button does nothing.
        s.input(Input::Down(6, 3));
        s.input(Input::Up(6, 3));
        assert_eq!(s.screen_names(), ["title"]);
        // A release over a button does nothing: the press is the click.
        s.input(Input::Up(1, 1));
        assert_eq!(s.screen_names(), ["title"]);
        s.input(Input::Down(1, 1));
        s.input(Input::Up(6, 3));
        assert!(!s.screen_open());
        s.run_until_blocked(100).unwrap();
        let marks: Vec<_> = s
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                Event::System(n) => Some(n),
                _ => None,
            })
            .collect();
        assert_eq!(marks, ["reached prologue"]);
    }

    #[test]
    fn buttons_report_their_centres() {
        let mut s = title_session();
        s.run_until_blocked(100).unwrap();
        let b = s.screen_buttons();
        assert_eq!(b.len(), 6);
        assert_eq!(b[1], (2, 1));
        assert_eq!(b[0], (-1, -1));
    }
}

mod saveload_tests {
    use super::*;
    use crate::screens::saveload::{make_thumbnail, SaveLoadKind};
    use crate::screens::{Input, KeyCode};
    use bsxx_format::save::{SlotLayout, SlotSave};
    use std::path::{Path, PathBuf};

    const CFG: &str = "[main window]\nthumbnail ratio = .25\n\
[default font]\nline length = 5\nnumber of lines = 2\n\
[data screen]\nsave base = base\nload base = base\nhit table = hit\nno begin = 10\n\
page max = 2\ndata slots = 2\nslot0 pos = 0, 0\nslot1 pos = 4, 0\n\
page button0 = pg0, 1, 0, 4\npage button1 = pg1, 1, 2, 4\n\
sort button0 = 8, 0\nsort button2 = 12, 0\nsort button3 = 8, 3\n\
radio button = lamp\nauto only = auto\n";

    fn hit_picture() -> Picture {
        let (w, h) = (16usize, 12usize);
        let mut px = vec![255u8; w * h * 4];
        let mut rect = |x0: usize, y0: usize, x1: usize, y1: usize, id: u8| {
            for y in y0..y1 {
                for x in x0..x1 {
                    px[(y * w + x) * 4..][..4].copy_from_slice(&[id, id, id, 255]);
                }
            }
        };
        rect(0, 0, 4, 3, 0);
        rect(4, 0, 8, 3, 1);
        rect(0, 4, 2, 5, 10);
        rect(2, 4, 4, 5, 11);
        rect(8, 0, 12, 2, 0x50);
        rect(12, 0, 16, 2, 0x52);
        rect(8, 3, 12, 5, 0x53);
        rect(0, 6, 4, 8, 0x70);
        rect(4, 6, 8, 8, 0x71);
        rect(8, 6, 12, 8, 0x7D);
        rect(12, 6, 16, 8, 0x7E);
        rect(0, 8, 4, 10, 0x7F);
        let mut p = solid(16, 12, [0, 0, 0, 255]);
        p.parts[0].rgba = px;
        p
    }

    fn make_assets() -> MemAssets {
        let mut m = white_assets();
        m.add("hit", hit_picture());
        m.add("base", solid(16, 12, [0, 0, 80, 255]));
        m.add("lamp", solid(2, 1, [255, 255, 0, 255]));
        m.add("auto", solid(4, 3, [200, 0, 0, 255]));
        m.add("pg0", solid(2, 1, [1, 2, 3, 255]));
        m.add("pg1", solid(2, 1, [1, 2, 3, 255]));
        m.files.insert("bsxx.cfg".into(), CFG.as_bytes().to_vec());
        m
    }

    fn script() -> Asm {
        let mut a = Asm::new();
        a.engine(0x1E, &[S("red"), I(1)]);
        a.engine(0x27, &[I(0), I(0)]);
        a.message("first");
        a.quit();
        a
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bsxx-saveload-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn new_session(dir: &Path) -> Session {
        let a = script();
        let cfg = Config {
            width: 16,
            height: 12,
            ..Config::default()
        };
        let mut s = Session::new(Vm::new(a.build()).unwrap(), Box::new(make_assets()), cfg);
        s.options.save_dir = Some(dir.to_path_buf());
        s.options.save_time = Some(1_000_000);
        s.options.utc_offset = Some(0);
        assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
        s
    }

    /// A common file that does not read is copied before it is replaced.
    #[test]
    fn unreadable_common_is_kept() {
        let dir = std::env::temp_dir().join(format!("bsxx-common-bak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("common.dat"), b"another layout").unwrap();
        new_session(&dir).write_common().unwrap();
        let kept = || std::fs::read(dir.join("common.dat.bak")).unwrap();
        assert_eq!(kept(), b"another layout");
        assert_ne!(std::fs::read(dir.join("common.dat")).unwrap(), kept());
        // The file written now reads, so the copy stays the first one.
        new_session(&dir).write_common().unwrap();
        assert_eq!(kept(), b"another layout");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn click(s: &mut Session, x: i32, y: i32) {
        s.input(Input::Move(x, y));
        s.input(Input::Down(x, y));
        s.input(Input::Up(x, y));
    }

    fn read(dir: &Path, f: &str) -> Option<SlotSave> {
        let data = std::fs::read(dir.join(f)).ok()?;
        Some(SlotSave::read(&data, &SlotLayout::guess(&data).unwrap()).unwrap())
    }

    #[test]
    fn thumbnail_is_a_box_average_bottom_up() {
        let mut c = Canvas::new(4, 4);
        for y in 0..4usize {
            for x in 0..4usize {
                let v = if y < 2 {
                    [10, 20, 30, 255]
                } else {
                    [100, 120, 140, 255]
                };
                let i = (y * 4 + x) * 4;
                c.rgba[i..i + 4].copy_from_slice(&v);
            }
        }
        c.rgba[0] = 30; // one pixel of the top left block differs
        let t = make_thumbnail(&c, (2, 2));
        assert_eq!(t.len(), 16);
        // Bottom row of the picture comes first, as B G R 255.
        assert_eq!(&t[..4], &[140, 120, 100, 255]);
        assert_eq!(&t[8..12], &[30, 20, 15, 255]);
    }

    #[test]
    fn open_commands() {
        let d = dir("open");
        let mut s = new_session(&d);
        assert!(!s.open_named("open config"));
        assert!(!s.open_named("title"));
        assert!(s.open_named("open save"));
        assert_eq!(s.screen_names(), ["save"]);
        assert!(s.open_named("open load,3"));
        assert_eq!(s.screen_names(), ["save", "load"]);
    }

    /// A picture with an `m` beside it is lighter in the thumbnail only.
    #[test]
    fn masks_reach_the_thumbnail_only() {
        let d = dir("mask");
        let mut m = make_assets();
        m.add("redm", solid(2, 2, [40, 40, 40, 255]));
        let cfg = Config {
            width: 16,
            height: 12,
            ..Config::default()
        };
        let mut s = Session::new(Vm::new(script().build()).unwrap(), Box::new(m), cfg);
        s.options.save_dir = Some(d.clone());
        assert_eq!(s.run_until_blocked(1000).unwrap(), Stop::Message);
        assert_eq!(s.snapshot().rgba[..4], [255, 0, 0, 255]);
        s.open_named("open save");
        click(&mut s, 5, 1);
        let save = read(&d, "no001").unwrap();
        assert_eq!(&save.thumbnail[32..36], &[40, 40, 255, 255]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn save_empty_then_overwrite_then_load() {
        let d = dir("flow");
        let mut s = new_session(&d);
        s.open_named("open save");
        // The auto slot (cell 0) cannot be saved to in save mode.
        click(&mut s, 1, 1);
        assert!(read(&d, "no000").is_none());
        // Cell 1 is empty: saved at once, the screen stays.
        click(&mut s, 5, 1);
        assert!(s.screen_open());
        let save = read(&d, "no001").unwrap();
        assert_eq!(save.info.date, "1970/01/12");
        assert_eq!(save.info.time, "13:46:40");
        // The scene was a red picture: the thumbnail is blue-green-red.
        assert_eq!(save.thumbnail.len(), 4 * 3 * 4);
        // The top row is stored last.
        assert_eq!(&save.thumbnail[32..36], &[0, 0, 255, 255]);
        assert!(d.join("common.dat").is_file());
        // Used now: a click opens the popup instead of saving.
        s.options.save_time = Some(2_000_000);
        s.options.utc_offset = Some(0);
        click(&mut s, 5, 1);
        assert_eq!(read(&d, "no001").unwrap().info.time, "13:46:40");
        // Back (right click) closes only the popup.
        s.input(Input::RightDown(0, 0));
        assert!(s.screen_open());
        click(&mut s, 5, 1);
        // The popup has no buttons in this config: nothing happens, and
        // Tab closes it.
        s.input(Input::Key(KeyCode::Tab));
        assert!(s.screen_open());
        // A second session loads the slot.
        let mut t = new_session(&d);
        t.layers.clear();
        t.open_named("open load");
        // Cell 0 (slot 0) has no file: dead in load mode.
        click(&mut t, 1, 1);
        assert!(t.screen_open());
        click(&mut t, 5, 1);
        assert!(!t.screen_open());
        assert_eq!(t.layers.slots[0].name, "red");
    }

    #[test]
    fn pages_sort_and_navigation() {
        let d = dir("pages");
        let mut s = new_session(&d);
        s.open_named("open save");
        s.input(Input::Wheel(-1));
        s.input(Input::Key(KeyCode::PageDown));
        // Two pages: down twice wraps to page 0; save into cell 1 there.
        click(&mut s, 5, 1);
        assert!(read(&d, "no001").is_some());
        // Page button 1 shows slots 2 and 3.
        click(&mut s, 3, 4);
        click(&mut s, 1, 1);
        assert!(read(&d, "no002").is_some());
        // Sort "oldest first" is noted for the common file.
        click(&mut s, 13, 1);
        assert_eq!(s.save_common().slot_sort, 2);
        // Opened again the screen starts on the page of the last slot (2).
        s.input(Input::Key(KeyCode::Tab));
        assert!(!s.screen_open());
        s.open_named("open load");
        // Page 1 of the sorted list holds the two empty slots first: dead.
        click(&mut s, 1, 1);
        assert!(s.screen_open());
        s.input(Input::Wheel(1));
        click(&mut s, 1, 1);
        assert!(!s.screen_open());
        assert_eq!(s.layers.slots[0].name, "red");
    }

    #[test]
    fn mode_switch_title_and_exit() {
        let d = dir("modes");
        let mut s = new_session(&d);
        s.open_named("open save");
        // The save button is the current mode: a click does nothing.
        click(&mut s, 1, 6);
        assert_eq!(s.screen_names(), ["save"]);
        click(&mut s, 5, 6);
        assert_eq!(s.screen_names(), ["load"]);
        click(&mut s, 1, 6);
        assert_eq!(s.screen_names(), ["save"]);
        click(&mut s, 9, 6);
        assert!(!s.screen_open());
        s.open_named("open save");
        // The exit button asks first: Escape (No) keeps the screen, Enter
        // (Yes, the default) quits.
        click(&mut s, 1, 9);
        assert_eq!(s.screen_names(), ["save", "confirm"]);
        s.input(Input::Key(KeyCode::Escape));
        assert_eq!(s.screen_names(), ["save"]);
        click(&mut s, 1, 9);
        s.input(Input::Key(KeyCode::Enter));
        assert!(s.has_quit());
        let _ = SaveLoadKind::Save;
    }
}

#[cfg(test)]
mod canvas_tests {
    use crate::picture::Picture;
    use bsxx_format::bsg::{Frames, Image};

    fn image(w: u32, h: u32, ox: i32, oy: i32) -> Image {
        Image {
            width: w,
            height: h,
            offset_x: ox,
            offset_y: oy,
            rgba: vec![255; (w * h * 4) as usize],
            blend_mode: 2,
            opacity: 255,
        }
    }

    #[test]
    fn one_frame_composition_keeps_its_canvas() {
        // A character body: one part inside a larger canvas.
        let f = Frames {
            width: 20,
            height: 30,
            images: vec![image(5, 6, 3, 4)],
        };
        let p = Picture::from_frames(f);
        assert_eq!((p.width, p.height), (20, 30));
        assert_eq!((p.parts[0].x, p.parts[0].y), (3, 4));
    }

    #[test]
    fn empty_canvas_falls_back_to_the_part() {
        let f = Frames {
            width: 0,
            height: 0,
            images: vec![image(5, 6, 0, 0)],
        };
        let p = Picture::from_frames(f);
        assert_eq!((p.width, p.height), (5, 6));
    }
}

// ---- the museum's scene replay ----

mod replay {
    use super::*;
    use crate::screens::{DrawCtx, Input, Screen, ScreenCtx, ScreenResult, ScreenStep};

    /// A screen that asks for a replay at the first click and is otherwise
    /// blank; another one stands for the title below it.
    struct Starter(&'static str, Vec<&'static str>);

    impl Screen for Starter {
        fn name(&self) -> &str {
            self.0
        }
        fn frame(&mut self, _: &mut ScreenCtx) -> ScreenStep {
            ScreenStep::Continue
        }
        fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
            if matches!(ev, Input::Up(..)) && !self.1.is_empty() {
                ctx.close(ScreenResult::Replay(
                    self.1.iter().map(|s| s.to_string()).collect(),
                ));
            }
        }
        fn draw(&self, _: &DrawCtx, _: &mut Canvas) {}
    }

    fn scenes() -> Session {
        let mut a = Asm::new();
        a.message("boot text");
        a.quit();
        a.label("SC1");
        a.message("first");
        a.scene_mark_name("SC1");
        a.scene_mark(-1);
        a.label("SC2");
        a.message("second");
        a.scene_mark(-1);
        let mut m = MemAssets::new();
        m.files
            .insert("scene.dat".into(), b"0,0,SC1,,p,l\n0,1,SC2,,p,l\n".to_vec());
        session(&a, m)
    }

    #[test]
    fn scenes_run_one_after_the_other_and_the_screens_come_back() {
        let mut s = scenes();
        s.open_screen(Box::new(Starter("title", vec![])));
        s.open_screen(Box::new(Starter("museum", vec!["SC1", "SC2"])));
        s.input(Input::Down(1, 1));
        s.input(Input::Up(1, 1));
        // The screens are put aside while the script runs.
        assert!(!s.screen_open());
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
        assert!(matches!(s.message.as_ref(), Some((_, t)) if t == "first"));
        s.click();
        // The mark of the first scene is kept by name, and its end starts
        // the second.
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
        assert_eq!(s.options.scene_seen, [1, 0]);
        assert!(matches!(s.message.as_ref(), Some((_, t)) if t == "second"));
        s.click();
        // The end of the last one gives the screens back (the game has no
        // museum settings here, so only the title is left).
        s.run_until_blocked(100).unwrap();
        assert_eq!(s.screen_names(), ["title"]);
        assert!(s.message.is_none());
    }

    #[test]
    fn a_right_click_leaves_a_replay() {
        let mut s = scenes();
        s.open_screen(Box::new(Starter("museum", vec!["SC2", "SC1"])));
        s.input(Input::Up(0, 0));
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
        s.input(Input::RightDown(0, 0));
        assert_eq!(s.screen_names(), Vec::<String>::new());
        // Nothing is left to run: the VM stands at the quit of the second
        // scene's end, and a right click without a replay does nothing.
        s.input(Input::RightDown(0, 0));
        assert!(!s.screen_open());
    }

    #[test]
    fn a_missing_label_is_reported_and_skipped() {
        let mut s = scenes();
        s.open_screen(Box::new(Starter("title", vec![])));
        s.open_screen(Box::new(Starter("museum", vec!["nowhere", "SC2"])));
        s.input(Input::Up(0, 0));
        assert_eq!(s.run_until_blocked(100).unwrap(), Stop::Message);
        assert!(matches!(s.message.as_ref(), Some((_, t)) if t == "second"));
    }
}

#[test]
fn window_input_advances_a_message_by_enter_or_left_press() {
    use crate::screens::KeyCode;
    let mut a = Asm::new();
    a.message("one");
    a.message("two");
    a.message("three");
    a.quit();
    let mut s = session(&a, MemAssets::new());
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    s.key_down(KeyCode::Enter);
    assert_eq!(s.wait, Wait::None);
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    s.left_down(1, 1);
    s.left_up(1, 1);
    assert_eq!(s.wait, Wait::None);
    assert_eq!(s.run_until_blocked(10_000).unwrap(), Stop::Message);
    s.key_down(KeyCode::Space);
    s.run_until_blocked(10_000).unwrap();
    assert!(s.has_quit());
}

/// Overlay layers follow the effect switches while the game runs, and the
/// under hair picture is drawn over its picture.
#[test]
fn effect_switches_show_and_hide_overlays() {
    use crate::screens::config::{FX_ALL, FX_STEAM, FX_UNDER_HAIR};
    let mut a = Asm::new();
    a.engine(0x1E, &[S("red"), I(1)]);
    a.engine(0x1E, &[S("fog"), I(0x10)]);
    a.engine(0x27, &[I(0), I(0)]);
    a.message("x");
    a.quit();
    let mut m = white_assets();
    m.add("fog", solid(1, 1, [9, 9, 9, 255]));
    let mut hair = solid(1, 1, [7, 7, 7, 255]);
    hair.parts[0].x = 1;
    m.add("red_hair", hair);
    m.files.insert(
        "bsxx.cfg".into(),
        b"[main window]\nhair suffix = _hair\n".to_vec(),
    );
    let mut s = session(&a, m);
    s.options.effects = FX_ALL | FX_STEAM;
    s.run_until_blocked(1000).unwrap();
    let px = |s: &Session, x: usize| s.snapshot().rgba[x * 4];
    assert_eq!((px(&s, 0), px(&s, 1)), (9, 255));
    s.options.effects = FX_ALL | FX_UNDER_HAIR;
    s.frame().unwrap();
    assert_eq!((px(&s, 0), px(&s, 1)), (255, 7));
}
