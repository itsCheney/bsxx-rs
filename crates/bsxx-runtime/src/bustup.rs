//! Character pictures (layer kind 3): a body, an optional hair picture and
//! a face, drawn one over the other onto a surface the size of the body's
//! canvas.
//!
//! A name has twelve characters, for example `bu01f0011a11`:
//!
//! | chars | meaning |
//! |---|---|
//! | 0-1 | `bu` |
//! | 2-3 | character number |
//! | 4 | size class (`f` normal, `u` tall) |
//! | 5 | outfit stage digit |
//! | 6-7 | outfit number |
//! | 8 | pose digit |
//! | 9 | version letter |
//! | 10-11 | face number |
//!
//! The body is the first ten characters; the face is the whole name (see
//! [`face_stems`]).

use crate::compose::{blit_part, Canvas};
use crate::picture::{Assets, Part, Picture, BLEND_COPY, BLEND_KEY};
use std::rc::Rc;

/// Settings that change how a character picture is built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Draw the hair picture.
    pub hair: bool,
    /// Added to the body stem to get the hair stem (bsxx.cfg `hair suffix`).
    pub hair_suffix: String,
    /// Frames of the eye strip (bsxx.cfg `eye pattern`).
    pub eye_frames: u32,
    /// Outfit stages are 0 to this minus 1 (bsxx.cfg `max strip`).
    pub outfit_stages: u32,
    /// The stage the body search starts at, from the dress state (see
    /// [`crate::dress::DressState::start_stage`]). `None` starts at the
    /// stage digit of the name.
    pub start_stage: Option<u32>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            hair: true,
            hair_suffix: "_hair".to_string(),
            eye_frames: 6,
            outfit_stages: 7,
            start_stage: None,
        }
    }
}

/// `[main window] hair suffix`; none without the key.
pub fn hair_suffix(cfg: Option<&bsxx_format::cfg::Config>) -> String {
    cfg.and_then(|c| c.get("main window", "hair suffix"))
        .unwrap_or_default()
        .to_string()
}

/// The eye frames and the dress stages of `[bustup setting]`, where set.
pub fn cfg_counts(cfg: Option<&bsxx_format::cfg::Config>) -> (Option<u32>, Option<u32>) {
    let Some(sec) = cfg.and_then(|c| c.section("bustup setting")) else {
        return (None, None);
    };
    // Read: the engine takes the number of eye frames as it is.
    let eyes = sec.int("eye pattern").filter(|&v| v > 0);
    // 0 means 6, above 9 is 9.
    let stages = sec.int("max strip").map(|v| match v {
        0 => 6,
        v => v.clamp(1, 9) as u32,
    });
    (eyes.map(|v| v.min(u32::MAX as i64) as u32), stages)
}

/// Whether a name has the shape of a character picture: `bu`, ASCII only,
/// at least twelve characters.
pub fn is_bustup_name(name: &str) -> bool {
    name.is_ascii() && name.len() >= 12 && name[..2].eq_ignore_ascii_case("bu")
}

fn with_char(name: &str, at: usize, c: char) -> String {
    let mut s = name.to_string();
    s.replace_range(at..at + 1, &c.to_string());
    s
}

/// The character number (0-based) and the outfit number a name holds:
/// chars 2-3 and 6-7. `None` when those are not digits or the character
/// number is 0.
pub fn name_parts(name: &str) -> Option<(usize, usize)> {
    if !is_bustup_name(name) {
        return None;
    }
    let b = name.as_bytes();
    let d = |i: usize| b[i].is_ascii_digit().then(|| (b[i] - b'0') as usize);
    let ch = d(2)? * 10 + d(3)?;
    let wear = d(6)? * 10 + d(7)?;
    Some((ch.checked_sub(1)?, wear))
}

/// Body stems to try, best first: the stage digit runs from `start` (the
/// name's own digit when `None`) up to the last stage, and only upward (a
/// stage that has no picture falls through to a later one). A start at or
/// past the last stage leaves the name's own digit.
pub fn body_stems(name: &str, outfit_stages: u32, start: Option<u32>) -> Vec<String> {
    if !is_bustup_name(name) {
        return Vec::new();
    }
    let body = &name[..10];
    let own = body.as_bytes()[5];
    let own = if own.is_ascii_digit() {
        (own - b'0') as u32
    } else {
        0
    };
    let last = outfit_stages.clamp(1, 10);
    let start = start.unwrap_or(own);
    if start >= last {
        return vec![body.to_string()];
    }
    (start..last)
        .filter(|&d| d < 10)
        .map(|d| with_char(body, 5, char::from(b'0' + d as u8)))
        .collect()
}

/// Face stems to try, best first, for a name whose body took the stage digit
/// of `body` (a body stem): the name with that digit, then pose digit 1,
/// then outfit 00, then stage 0.
pub fn face_stems(name: &str, body: &str) -> Vec<String> {
    if !is_bustup_name(name) || body.len() < 10 {
        return Vec::new();
    }
    let stage = body.as_bytes()[5] as char;
    let mut cur = with_char(&name[..12], 5, stage);
    let mut out = vec![cur.clone()];
    cur = with_char(&cur, 8, '1');
    out.push(cur.clone());
    cur = with_char(&with_char(&cur, 6, '0'), 7, '0');
    out.push(cur.clone());
    cur = with_char(&cur, 5, '0');
    out.push(cur);
    out.dedup();
    out
}

/// The first of `stems` that the assets have, with its stem.
fn first_found(assets: &mut dyn Assets, stems: &[String]) -> Option<(String, Picture)> {
    stems
        .iter()
        .find_map(|s| assets.picture(s).map(|p| (s.clone(), p)))
}

/// One row band of an eye strip: a part cut into `frames` equal pieces,
/// keeping piece `frame` (0 is the top piece; in the game's data the top
/// piece is the one with open eyes).
fn eye_frame(part: &Part, frames: u32, frame: u32) -> Part {
    if frames < 2 || part.height < frames {
        return part.clone();
    }
    let h = part.height / frames;
    let from = (frame.min(frames - 1) * h) as usize * part.width as usize * 4;
    let len = h as usize * part.width as usize * 4;
    Part {
        height: h,
        rgba: part.rgba[from..from + len].to_vec(),
        ..part.clone()
    }
}

/// The pieces of a character picture, ready to be drawn with any frame of
/// the eye strip.
#[derive(Debug, Clone)]
pub struct Bustup {
    /// Pieces in drawing order, with the mode each is drawn in. The flag
    /// marks the eye strip.
    pieces: Vec<(Part, bool)>,
    /// Pieces the eye strip is cut into.
    eye_frames: u32,
    /// Canvas of the body.
    body_size: (u32, u32),
}

impl Bustup {
    /// Frames of the eye strip; 1 when the face has none.
    pub fn frames(&self) -> u32 {
        if self.pieces.iter().any(|p| p.1) {
            self.eye_frames
        } else {
            1
        }
    }

    /// The picture with eye frame `frame`.
    pub fn render(&self, frame: u32) -> Picture {
        let pieces: Vec<Part> = self
            .pieces
            .iter()
            .map(|(p, strip)| {
                if *strip {
                    eye_frame(p, self.eye_frames, frame)
                } else {
                    p.clone()
                }
            })
            .collect();
        // Read: the original composes into the body's own bitmap, the size
        // of the body's canvas: the pieces are blitted into it at their own
        // offsets, counted from the bitmap's origin whatever offset the body
        // has, and clipped to it. A body of size 0 (no canvas) takes the
        // pieces' bounds.
        let (mut x0, mut y0) = (0i32, 0i32);
        let (mut x1, mut y1) = (self.body_size.0 as i32, self.body_size.1 as i32);
        if x1 == 0 || y1 == 0 {
            for p in &pieces {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x.saturating_add(p.width as i32));
                y1 = y1.max(p.y.saturating_add(p.height as i32));
            }
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut canvas = Canvas::new(w, h);
        for p in &pieces {
            blit_part(&mut canvas, p, p.x - x0, p.y - y0, 255);
        }
        Picture {
            width: w,
            height: h,
            parts: vec![Part {
                x: x0,
                y: y0,
                width: w,
                height: h,
                rgba: canvas.rgba,
                blend: crate::picture::BLEND_ALPHA,
                opacity: 255,
            }],
        }
    }
}

impl Bustup {
    /// The picture with eye frame `frame`, tinted (see [`crate::tint`]).
    pub fn render_tinted(&self, frame: u32, tint: crate::tint::Adjust) -> Picture {
        let mut p = self.render(frame);
        for part in &mut p.parts {
            crate::tint::apply(&mut part.rgba, tint);
        }
        p
    }
}

/// Collects the parts of the character picture `name`; `None` when no body
/// is found.
pub fn build_bustup(assets: &mut dyn Assets, name: &str, opts: &Options) -> Option<Bustup> {
    let (body_stem, body) = first_found(
        assets,
        &body_stems(name, opts.outfit_stages, opts.start_stage),
    )?;
    let hair = if opts.hair && !opts.hair_suffix.is_empty() {
        assets.picture(&format!("{body_stem}{}", opts.hair_suffix))
    } else {
        None
    };
    let face = first_found(assets, &face_stems(name, &body_stem)).map(|(_, p)| p);

    // Body: copied. Hair: colour key. Face: each part in its own mode.
    let mut pieces: Vec<(Part, bool)> = Vec::new();
    pieces.extend(body.parts.iter().map(|p| {
        (
            Part {
                blend: BLEND_COPY,
                ..p.clone()
            },
            false,
        )
    }));
    if let Some(hair) = hair {
        pieces.extend(hair.parts.iter().map(|p| {
            (
                Part {
                    blend: BLEND_KEY,
                    ..p.clone()
                },
                false,
            )
        }));
    }
    if let Some(face) = face {
        for (i, p) in face.parts.iter().enumerate() {
            let strip = i == 1 && opts.eye_frames >= 2 && p.height >= opts.eye_frames;
            pieces.push((p.clone(), strip));
        }
    }
    Some(Bustup {
        pieces,
        eye_frames: opts.eye_frames,
        body_size: (body.width, body.height),
    })
}

/// Builds the character picture of `name` with the first eye frame; `None`
/// when no body is found.
pub fn load_bustup(assets: &mut dyn Assets, name: &str, opts: &Options) -> Option<Picture> {
    build_bustup(assets, name, opts).map(|b| b.render(0))
}

/// The C runtime's `rand()` of the original: a linear congruential generator
/// with 15-bit results, started from seed 1.
#[derive(Debug, Clone)]
pub struct CrtRand {
    state: u32,
}

impl Default for CrtRand {
    fn default() -> CrtRand {
        CrtRand { state: 1 }
    }
}

impl CrtRand {
    /// A value from 0 to 32767.
    pub fn draw(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(214013).wrapping_add(2531011);
        (self.state >> 16) & 0x7FFF
    }

    fn unit(&mut self) -> f64 {
        self.draw() as f64 / 32767.0
    }

    /// How long the eyes stay open, in ms: two draws, the first picks the
    /// range (mostly short, 200 to 1000; sometimes 4000 to 6000), the second
    /// the point in it.
    pub fn open_wait_ms(&mut self) -> f64 {
        let (r1, r2) = (self.unit(), self.unit());
        if r1 < 0.8 {
            r2 * 800.0 + 200.0
        } else {
            r2 * 2000.0 + 4000.0
        }
    }
}

/// Time of one eye frame in ms (bsxx.cfg `eye anime interval`; 30 in the
/// game checked).
pub const EYE_STEP_MS: f64 = 30.0;

/// The eye blink of one character picture. Runs on the virtual clock.
#[derive(Debug, Clone)]
pub struct Blink {
    pub set: Rc<Bustup>,
    /// Current eye frame.
    pub frame: u32,
    last_ms: f64,
    interval_ms: f64,
    /// No step has happened yet.
    fresh: bool,
}

impl Blink {
    /// Starts with the eyes open. Read: the original's wait and last-step
    /// time start at 0, so the first update after the picture appears
    /// already steps (the blink starts at once); the first open wait is
    /// drawn only when the strip has run through.
    pub fn new(set: Rc<Bustup>, now_ms: u64, _rng: &mut CrtRand) -> Blink {
        Blink {
            set,
            frame: 0,
            last_ms: now_ms as f64,
            interval_ms: 0.0,
            fresh: true,
        }
    }

    /// Moves to `now_ms`; returns whether the eye frame changed. A step
    /// happens when more than the interval has passed since the last one.
    pub fn step(&mut self, now_ms: u64, rng: &mut CrtRand) -> bool {
        let frames = self.set.frames();
        let before = self.frame;
        if self.fresh {
            self.fresh = false;
            self.last_ms = now_ms as f64;
            self.frame += 1;
            if self.frame >= frames {
                self.frame = 0;
                self.interval_ms = rng.open_wait_ms();
            } else {
                self.interval_ms = EYE_STEP_MS;
            }
            return self.frame != before;
        }
        while now_ms as f64 - self.last_ms > self.interval_ms {
            self.last_ms += self.interval_ms;
            self.frame += 1;
            if self.frame >= frames {
                self.frame = 0;
                self.interval_ms = rng.open_wait_ms();
            } else {
                self.interval_ms = EYE_STEP_MS;
            }
        }
        self.frame != before
    }
}
