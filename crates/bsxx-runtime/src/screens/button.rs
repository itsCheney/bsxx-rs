//! Buttons shared by the engine screens: picture strips, hit masks and the
//! system sounds of hovering and clicking.
//!
//! A button picture is a vertical strip of equal frames. The title uses two
//! frames (normal, hover); script and system buttons use four (normal,
//! hover, fired, disabled); the config screen's strips start with a frame
//! that only holds the hit shape. Hit tests use a second picture, the mask:
//! the title's `title_hit` covers the whole screen and holds the button
//! index in each pixel (255 for none); the mask of any other button is named
//! `<name>_hit` and a non-zero pixel is a hit.

use super::ScreenCtx;
use crate::compose::{blit_part, Canvas};
use crate::picture::{load_picture, Assets, Part, Picture, BLEND_ALPHA};

/// The value of a title hit mask where no button is.
pub const HIT_NONE: u8 = 255;

/// Frames of a title button.
pub const TITLE_FRAMES: usize = 2;
/// Frames of a script or system button: normal, hover, fired, disabled.
pub const OBJECT_FRAMES: usize = 4;

/// The sounds the system plays for buttons (the `sesys` archive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SysSound {
    /// The cursor enters a button.
    Check,
    /// A click is taken.
    Done,
    /// A click is refused.
    Cancel,
}

impl SysSound {
    pub fn name(self) -> &'static str {
        match self {
            SysSound::Check => "check",
            SysSound::Done => "done",
            SysSound::Cancel => "cancel",
        }
    }
}

/// Plays a system sound, if the session has a sound side.
pub fn play(ctx: &mut ScreenCtx, s: SysSound) {
    if let Some(sound) = ctx.sound.as_mut() {
        sound.sound_play(s.name(), 0);
    }
}

/// A picture cut into equal frames, from the top.
#[derive(Debug, Clone)]
pub struct Strip {
    frames: Vec<Part>,
    pub width: u32,
    /// Height of one frame.
    pub height: u32,
}

impl Strip {
    /// Cuts the first part of a picture into `count` frames. `None` when
    /// the picture has no part or `count` is 0.
    pub fn split(pic: &Picture, count: usize) -> Option<Strip> {
        let part = pic.first()?;
        if count == 0 {
            return None;
        }
        let fh = part.height / count as u32;
        let row = part.width as usize * 4;
        let frames = (0..count)
            .map(|i| {
                let from = i * fh as usize * row;
                Part {
                    x: 0,
                    y: 0,
                    width: part.width,
                    height: fh,
                    rgba: part.rgba[from..from + fh as usize * row].to_vec(),
                    blend: BLEND_ALPHA,
                    opacity: 255,
                }
            })
            .collect();
        Some(Strip {
            frames,
            width: part.width,
            height: fh,
        })
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// One frame as a part.
    pub fn frame(&self, i: usize) -> Option<&Part> {
        self.frames.get(i)
    }

    /// The pixel of a frame; transparent outside.
    pub fn pixel(&self, frame: usize, x: i32, y: i32) -> [u8; 4] {
        let Some(f) = self.frames.get(frame) else {
            return [0; 4];
        };
        if x < 0 || y < 0 || x as u32 >= f.width || y as u32 >= f.height {
            return [0; 4];
        }
        let o = (y as usize * f.width as usize + x as usize) * 4;
        [f.rgba[o], f.rgba[o + 1], f.rgba[o + 2], f.rgba[o + 3]]
    }

    /// Draws a frame (the last one if `frame` is past the end).
    pub fn draw(&self, canvas: &mut Canvas, x: i32, y: i32, frame: usize, alpha: u8) {
        if let Some(f) = self
            .frames
            .get(frame.min(self.frames.len().saturating_sub(1)))
        {
            blit_part(canvas, f, x, y, alpha);
        }
    }

    /// Draws only the left `cols` columns of a frame (the bar of a slider).
    pub fn draw_clipped(&self, canvas: &mut Canvas, x: i32, y: i32, frame: usize, cols: u32) {
        let Some(f) = self.frames.get(frame) else {
            return;
        };
        let cols = cols.min(f.width);
        if cols == 0 {
            return;
        }
        let mut rgba = Vec::with_capacity(cols as usize * f.height as usize * 4);
        for row in f.rgba.chunks_exact(f.width as usize * 4) {
            rgba.extend_from_slice(&row[..cols as usize * 4]);
        }
        let part = Part {
            width: cols,
            rgba,
            ..f.clone()
        };
        blit_part(canvas, &part, x, y, 255);
    }
}

/// A hit mask: one byte per pixel, the red channel of the mask picture.
#[derive(Debug, Clone)]
pub struct HitMask {
    width: u32,
    height: u32,
    values: Vec<u8>,
    outside: u8,
}

impl HitMask {
    /// The mask of a picture; pixels outside its first part (or outside the
    /// picture) read as `outside`.
    pub fn from_picture(pic: &Picture, outside: u8) -> Option<HitMask> {
        let part = pic.first()?;
        let (w, h) = (pic.width.max(part.x.max(0) as u32 + part.width), pic.height);
        let h = h.max(part.y.max(0) as u32 + part.height);
        let mut values = vec![outside; w as usize * h as usize];
        for py in 0..part.height as usize {
            for px in 0..part.width as usize {
                let (x, y) = (part.x.max(0) as usize + px, part.y.max(0) as usize + py);
                values[y * w as usize + x] = part.rgba[(py * part.width as usize + px) * 4];
            }
        }
        Some(HitMask {
            width: w,
            height: h,
            values,
            outside,
        })
    }

    /// The mask of one frame of a strip (the config buttons keep their
    /// shape in frame 0): any pixel with colour or alpha counts.
    pub fn from_frame(strip: &Strip, frame: usize) -> HitMask {
        let mut values = Vec::with_capacity(strip.width as usize * strip.height as usize);
        for y in 0..strip.height as i32 {
            for x in 0..strip.width as i32 {
                let p = strip.pixel(frame, x, y);
                values.push(if p[3] > 0 && (p[0] | p[1] | p[2]) > 0 {
                    1
                } else {
                    0
                });
            }
        }
        HitMask {
            width: strip.width,
            height: strip.height,
            values,
            outside: 0,
        }
    }

    pub fn value(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return self.outside;
        }
        self.values[y as usize * self.width as usize + x as usize]
    }

    /// Whether the pixel is non-zero.
    pub fn hit(&self, x: i32, y: i32) -> bool {
        self.value(x, y) != 0
    }
}

/// The button index under the cursor of a title mask, if any.
pub fn title_hit(mask: &HitMask, x: i32, y: i32) -> Option<usize> {
    match mask.value(x, y) {
        HIT_NONE => None,
        v => Some(v as usize),
    }
}

/// Which button the cursor is over, and the sound when it enters one.
#[derive(Debug, Default, Clone)]
pub struct Hover {
    cur: Option<usize>,
}

impl Hover {
    pub fn current(&self) -> Option<usize> {
        self.cur
    }

    /// Sets the button under the cursor; plays `check` when the cursor has
    /// moved onto a button (leaving one is silent). Returns the new value.
    pub fn update(&mut self, ctx: &mut ScreenCtx, now: Option<usize>) -> Option<usize> {
        if now != self.cur && now.is_some() {
            play(ctx, SysSound::Check);
        }
        self.cur = now;
        now
    }
}

/// Click tracking. Guess: a click fires on the release, when the cursor is
/// still over the button the press began on (the spec says the edge is
/// unknown).
#[derive(Debug, Default, Clone)]
pub struct Press {
    down: Option<usize>,
}

impl Press {
    pub fn down(&mut self, on: Option<usize>) {
        self.down = on;
    }

    /// The button fired by a release over `on`, if any.
    pub fn up(&mut self, on: Option<usize>) -> Option<usize> {
        let d = self.down.take()?;
        (on == Some(d)).then_some(d)
    }

    pub fn pressed(&self) -> Option<usize> {
        self.down
    }
}

/// How a button object looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonState {
    Normal = 0,
    Hover = 1,
    Fired = 2,
    Disabled = 3,
}

/// The result of a click on a button object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// The click is taken (sound `done`).
    Taken,
    /// The click is refused (sound `cancel`).
    Refused,
}

/// A script or system button: four frames and an optional `_hit` mask.
#[derive(Debug, Clone)]
pub struct ButtonObject {
    pub name: String,
    pub x: i32,
    pub y: i32,
    strip: Strip,
    mask: Option<HitMask>,
    pub enabled: bool,
    hover: bool,
    press: Press,
    /// The lamp of a fired button goes out at this time.
    fired_until: Option<u64>,
}

impl ButtonObject {
    /// Loads the picture `name` (four frames) and `<name>_hit`, if there is
    /// one. A button without a mask is hit over its whole rectangle.
    pub fn load(assets: &mut dyn Assets, name: &str, x: i32, y: i32) -> Option<ButtonObject> {
        let pic = load_picture(assets, name, 0, 0)?;
        let strip = Strip::split(&pic, OBJECT_FRAMES)?;
        let mask = load_picture(assets, &format!("{name}_hit"), 0, 0)
            .and_then(|p| HitMask::from_picture(&p, 0));
        Some(ButtonObject::new(name, x, y, strip, mask))
    }

    pub fn new(name: &str, x: i32, y: i32, strip: Strip, mask: Option<HitMask>) -> ButtonObject {
        ButtonObject {
            name: name.to_string(),
            x,
            y,
            strip,
            mask,
            enabled: true,
            hover: false,
            press: Press::default(),
            fired_until: None,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.strip.width, self.strip.height)
    }

    /// Whether a screen point is on the button.
    pub fn contains(&self, px: i32, py: i32) -> bool {
        let (x, y) = (px - self.x, py - self.y);
        match &self.mask {
            Some(m) => m.hit(x, y),
            None => {
                x >= 0 && y >= 0 && (x as u32) < self.strip.width && (y as u32) < self.strip.height
            }
        }
    }

    pub fn state(&self, now_ms: u64) -> ButtonState {
        if !self.enabled {
            ButtonState::Disabled
        } else if self.fired_until.is_some_and(|t| now_ms < t) {
            ButtonState::Fired
        } else if self.hover {
            ButtonState::Hover
        } else {
            ButtonState::Normal
        }
    }

    /// The cursor moved. Entering plays `check`; a disabled button stays as
    /// it is and is silent.
    pub fn pointer(&mut self, ctx: &mut ScreenCtx, px: i32, py: i32) {
        let over = self.enabled && self.contains(px, py);
        if over && !self.hover {
            play(ctx, SysSound::Check);
        }
        self.hover = over;
    }

    pub fn down(&mut self, px: i32, py: i32) {
        self.press.down(self.contains(px, py).then_some(0));
    }

    /// The button is released. `usable` says whether the action may run now
    /// (the caller knows about busy windows and open screens); a refused
    /// click plays `cancel`. `lamp_ms` keeps the fired frame for that long.
    pub fn up(
        &mut self,
        ctx: &mut ScreenCtx,
        px: i32,
        py: i32,
        usable: bool,
        lamp_ms: u64,
    ) -> Option<Click> {
        let on = self.contains(px, py).then_some(0);
        self.press.up(on)?;
        if self.enabled && usable {
            play(ctx, SysSound::Done);
            if lamp_ms > 0 {
                self.fired_until = Some(ctx.now_ms + lamp_ms);
            }
            Some(Click::Taken)
        } else {
            play(ctx, SysSound::Cancel);
            Some(Click::Refused)
        }
    }

    pub fn draw(&self, canvas: &mut Canvas, now_ms: u64) {
        self.strip
            .draw(canvas, self.x, self.y, self.state(now_ms) as usize, 255);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::{Part, BLEND_COPY};

    fn pic(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Picture {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&f(x, y));
            }
        }
        Picture {
            width: w,
            height: h,
            parts: vec![Part {
                x: 0,
                y: 0,
                width: w,
                height: h,
                rgba,
                blend: BLEND_COPY,
                opacity: 255,
            }],
        }
    }

    #[test]
    fn strip_splits_vertically() {
        let p = pic(3, 8, |_, y| [y as u8, 0, 0, 255]);
        let s = Strip::split(&p, 4).unwrap();
        assert_eq!((s.len(), s.width, s.height), (4, 3, 2));
        assert_eq!(s.pixel(0, 0, 0)[0], 0);
        assert_eq!(s.pixel(2, 1, 1)[0], 5);
        assert!(Strip::split(&p, 0).is_none());
    }

    #[test]
    fn title_mask_values_are_indexes() {
        let p = pic(4, 2, |x, _| [if x < 2 { x as u8 } else { 255 }, 0, 0, 255]);
        let m = HitMask::from_picture(&p, HIT_NONE).unwrap();
        assert_eq!(title_hit(&m, 0, 0), Some(0));
        assert_eq!(title_hit(&m, 1, 1), Some(1));
        assert_eq!(title_hit(&m, 3, 0), None);
        assert_eq!(title_hit(&m, -1, 0), None);
        assert_eq!(title_hit(&m, 0, 9), None);
    }

    #[test]
    fn generic_mask_counts_non_zero() {
        let p = pic(2, 1, |x, _| [x as u8 * 9, 0, 0, 255]);
        let m = HitMask::from_picture(&p, 0).unwrap();
        assert!(!m.hit(0, 0));
        assert!(m.hit(1, 0));
        assert!(!m.hit(5, 0));
    }

    #[test]
    fn press_fires_on_release_over_the_same_button() {
        let mut p = Press::default();
        p.down(Some(2));
        assert_eq!(p.up(Some(2)), Some(2));
        p.down(Some(2));
        assert_eq!(p.up(Some(3)), None);
        p.down(None);
        assert_eq!(p.up(None), None);
        assert_eq!(p.up(Some(2)), None);
    }

    #[test]
    fn object_states() {
        let p = pic(4, 8, |_, _| [255, 255, 255, 255]);
        let mut b = ButtonObject::new("b", 10, 10, Strip::split(&p, 4).unwrap(), None);
        assert_eq!(b.state(0), ButtonState::Normal);
        assert!(b.contains(10, 10) && b.contains(13, 11));
        assert!(!b.contains(14, 10) && !b.contains(9, 10));
        b.hover = true;
        assert_eq!(b.state(0), ButtonState::Hover);
        b.fired_until = Some(100);
        assert_eq!(b.state(50), ButtonState::Fired);
        assert_eq!(b.state(100), ButtonState::Hover);
        b.enabled = false;
        assert_eq!(b.state(0), ButtonState::Disabled);
    }
}
