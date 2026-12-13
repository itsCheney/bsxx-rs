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
}

impl Default for Options {
    fn default() -> Options {
        Options {
            hair: true,
            hair_suffix: "_hair".to_string(),
            eye_frames: 6,
            outfit_stages: 7,
        }
    }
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

/// Body stems to try, best first. The first is the name's own stage digit;
/// then the stages above it up to the last one, then (Guess) those below it.
/// The original starts from the character's current stage, which is not
/// modelled, and tries upward to the last stage.
pub fn body_stems(name: &str, outfit_stages: u32) -> Vec<String> {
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
    let mut stages = vec![own];
    stages.extend(own + 1..last);
    stages.extend((0..own.min(last)).filter(|&d| d != own));
    stages
        .into_iter()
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

/// The first row band of an eye strip: a part cut into `frames` equal
/// pieces, keeping frame 0 (the top piece; in the game's data the top piece
/// is the one with open eyes).
fn first_eye_frame(part: &Part, frames: u32) -> Part {
    if frames < 2 || part.height < frames {
        return part.clone();
    }
    let h = part.height / frames;
    Part {
        height: h,
        rgba: part.rgba[..(h as usize * part.width as usize * 4)].to_vec(),
        ..part.clone()
    }
}

/// Builds the character picture of `name`; `None` when no body is found.
pub fn load_bustup(assets: &mut dyn Assets, name: &str, opts: &Options) -> Option<Picture> {
    let (body_stem, body) = first_found(assets, &body_stems(name, opts.outfit_stages))?;
    let hair = if opts.hair && !opts.hair_suffix.is_empty() {
        assets.picture(&format!("{body_stem}{}", opts.hair_suffix))
    } else {
        None
    };
    let face = first_found(assets, &face_stems(name, &body_stem)).map(|(_, p)| p);

    // Pieces in drawing order with the mode each is drawn in. Body: copied.
    // Hair: colour key. Face: each part in its own mode.
    let mut pieces: Vec<Part> = Vec::new();
    pieces.extend(body.parts.iter().map(|p| Part {
        blend: BLEND_COPY,
        ..p.clone()
    }));
    if let Some(hair) = hair {
        pieces.extend(hair.parts.iter().map(|p| Part {
            blend: BLEND_KEY,
            ..p.clone()
        }));
    }
    if let Some(face) = face {
        for (i, p) in face.parts.iter().enumerate() {
            pieces.push(if i == 1 {
                first_eye_frame(p, opts.eye_frames)
            } else {
                p.clone()
            });
        }
    }
    // The surface covers the body's canvas and everything drawn outside it
    // (Guess: a plain body keeps its own offset, so the face, placed
    // against the layer origin, still fits).
    let (mut x0, mut y0) = (0i32, 0i32);
    let (mut x1, mut y1) = (body.width as i32, body.height as i32);
    for p in &pieces {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x.saturating_add(p.width as i32));
        y1 = y1.max(p.y.saturating_add(p.height as i32));
    }
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let mut canvas = Canvas::new(w, h);
    for p in &pieces {
        blit_part(&mut canvas, p, p.x - x0, p.y - y0, 255);
    }
    Some(Picture {
        width: w,
        height: h,
        parts: vec![Part {
            x: x0,
            y: y0,
            width: w,
            height: h,
            rgba: canvas.rgba,
            blend: crate::picture::BLEND_ALPHA,
        }],
    })
}
