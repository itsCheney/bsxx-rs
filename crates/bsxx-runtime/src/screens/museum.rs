//! The museum: the title's extra mode.
//!
//! A frame with five mode buttons (BGM, background voices, CG, scenes,
//! standing pictures) and a button back to the title; the mode's own page is
//! drawn inside it. Which buttons work is a bit mask in the script's `@`
//! variable that `mode state` of `[museum phase]` names. Only the CG mode is
//! done here; the others show their picture and report that they are not
//! done.

use super::button::{self, Strip, SysSound};
use super::cg::{inside, strip_entry, Gallery, GalleryHit, Placed, Viewer};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, Picture};
use bsxx_format::script::{Script, GLOBAL_TABLE};

pub const MODES: usize = 5;
/// The modes, in the order of the buttons (Read).
pub const MODE_NAMES: [&str; MODES] = ["BGM", "bgv", "CG", "scene", "bu"];
const MODE_SECTIONS: [&str; MODES] = [
    "museum phase - bgm",
    "museum phase - bgv",
    "museum phase - cg",
    "museum phase - scene",
    "museum phase - bu",
];
pub const MODE_CG: usize = 2;
/// Hit ids of the original's tables: mode buttons from here, and the way
/// back to the title.
pub const HIT_MODE0: u8 = 0x6b;
pub const HIT_BACK: u8 = 0x7d;

/// The frames of a mode button (Read).
const NORMAL: usize = 0;
const HOVER: usize = 1;
const SELECTED: usize = 2;
const LOCKED: usize = 3;

const FADE_MS: u64 = 500;

/// The value of the script's `@` variable of this name (with or without the
/// `@`); 0 when there is no such variable.
pub fn global_value(script: &Script, globals: &[i32], name: &str) -> i32 {
    let want = name.trim().trim_start_matches('@');
    (0..script.string_count(GLOBAL_TABLE))
        .find(|&i| {
            script
                .string(GLOBAL_TABLE, i)
                .is_ok_and(|n| n.trim_start_matches('@') == want)
        })
        .and_then(|i| globals.get(i).copied())
        .unwrap_or(0)
}

/// Whether the mode button is usable under the unlock mask.
pub fn mode_unlocked(state: u32, bit: u32) -> bool {
    state & bit != 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    /// A mode button.
    Mode(usize),
    Back,
    Gallery(GalleryHit),
}

struct ModeButton {
    strip: Strip,
    x: i32,
    y: i32,
    bit: u32,
}

/// The pictures of a mode's page.
#[derive(Default)]
struct ModeLook {
    base: Option<Picture>,
}

pub struct Museum {
    base: Option<Picture>,
    buttons: Vec<Option<ModeButton>>,
    back: Option<Placed<Strip>>,
    state: u32,
    mode: usize,
    looks: Vec<Option<ModeLook>>,
    gallery: Option<Gallery>,
    hover: Option<Hit>,
    press: Option<Hit>,
    opened_ms: u64,
}

impl Museum {
    /// Opens the museum on the BGM mode (Read: the first mode). `None` when
    /// the game has no `[museum phase]`.
    pub fn open(ctx: &mut ScreenCtx) -> Option<Museum> {
        let cfg = ctx.cfg?;
        let sec = cfg.section("museum phase")?;
        let (w, h) = ctx.size;
        let base = sec
            .get("base")
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        let state = sec
            .get("mode state")
            .map(|n| global_value(ctx.vm.script(), &ctx.vm.globals, n))
            .unwrap_or(0) as u32;
        let buttons = (0..MODES)
            .map(|k| {
                let p = strip_entry(ctx, sec, &format!("mode{k}"))?;
                let bit = sec.int(&format!("mode{k} state")).unwrap_or(0) as u32;
                Some(ModeButton {
                    strip: p.item,
                    x: p.x,
                    y: p.y,
                    bit,
                })
            })
            .collect();
        let back = strip_entry(ctx, sec, "return to title");
        let mut m = Museum {
            base,
            buttons,
            back,
            state,
            mode: 0,
            looks: (0..MODES).map(|_| None).collect(),
            gallery: None,
            hover: None,
            press: None,
            opened_ms: ctx.now_ms,
        };
        m.enter_mode(ctx, 0);
        Some(m)
    }

    pub fn mode(&self) -> usize {
        self.mode
    }

    /// The frame a mode button shows (Read): locked ones stay on frame 3.
    pub fn button_frame(&self, k: usize, hover: bool) -> usize {
        let Some(Some(b)) = self.buttons.get(k) else {
            return NORMAL;
        };
        if !mode_unlocked(self.state, b.bit) {
            LOCKED
        } else if hover {
            HOVER
        } else if self.mode == k {
            SELECTED
        } else {
            NORMAL
        }
    }

    fn enter_mode(&mut self, ctx: &mut ScreenCtx, k: usize) {
        self.mode = k;
        if self.looks[k].is_none() {
            let (w, h) = ctx.size;
            let base = ctx
                .cfg
                .and_then(|c| c.section(MODE_SECTIONS[k]))
                .and_then(|s| s.get("base"))
                .and_then(|n| load_picture(ctx.assets, n, w, h));
            self.looks[k] = Some(ModeLook { base });
        }
        if k == MODE_CG {
            if self.gallery.is_none() {
                self.gallery = Gallery::open(ctx);
            }
        } else {
            ctx.report(format!("museum: {} mode", MODE_NAMES[k]));
        }
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        for (k, b) in self.buttons.iter().enumerate() {
            if let Some(b) = b {
                if inside(x, y, b.x, b.y, b.strip.width, b.strip.height) {
                    return Some(Hit::Mode(k));
                }
            }
        }
        if let Some(b) = &self.back {
            if inside(x, y, b.x, b.y, b.item.width, b.item.height) {
                return Some(Hit::Back);
            }
        }
        if self.mode == MODE_CG {
            return self.gallery.as_ref()?.hit(x, y).map(Hit::Gallery);
        }
        None
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, hit: Hit) {
        match hit {
            Hit::Back => {
                button::play(ctx, SysSound::Done);
                ctx.close(ScreenResult::Resume);
            }
            Hit::Mode(k) => {
                let unlocked =
                    matches!(&self.buttons[k], Some(b) if mode_unlocked(self.state, b.bit));
                if unlocked && k != self.mode {
                    button::play(ctx, SysSound::Done);
                    self.enter_mode(ctx, k);
                }
            }
            Hit::Gallery(GalleryHit::Page(i)) => {
                if let Some(g) = &mut self.gallery {
                    g.set_page(ctx, i);
                }
            }
            Hit::Gallery(GalleryHit::Thumb(slot)) => {
                let Some(g) = &self.gallery else { return };
                if g.slot_seen(slot) {
                    if let Some(v) = Viewer::open(ctx, g, slot) {
                        button::play(ctx, SysSound::Done);
                        ctx.push(Box::new(v));
                    }
                }
            }
        }
    }

    fn paint(&self, canvas: &mut Canvas) {
        if let Some(b) = &self.base {
            blit(canvas, b, 0, 0, 255);
        }
        if self.mode == MODE_CG {
            if let Some(g) = &self.gallery {
                g.draw(
                    canvas,
                    self.hover.and_then(|h| match h {
                        Hit::Gallery(g) => Some(g),
                        _ => None,
                    }),
                );
            }
        } else if let Some(Some(look)) = self.looks.get(self.mode) {
            if let Some(b) = &look.base {
                blit(canvas, b, 0, 0, 255);
            }
        }
        for (k, b) in self.buttons.iter().enumerate() {
            if let Some(b) = b {
                let hover = self.hover == Some(Hit::Mode(k));
                b.strip
                    .draw(canvas, b.x, b.y, self.button_frame(k, hover), 255);
            }
        }
        if let Some(b) = &self.back {
            let frame = usize::from(self.hover == Some(Hit::Back));
            b.item.draw(canvas, b.x, b.y, frame, 255);
        }
    }
}

impl Screen for Museum {
    fn name(&self) -> &str {
        "museum"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => {
                let at = self.hit_at(x, y);
                if at != self.hover && at.is_some() {
                    button::play(ctx, SysSound::Check);
                }
                self.hover = at;
            }
            Input::Down(x, y) => {
                self.hover = self.hit_at(x, y);
                self.press = self.hover;
            }
            Input::Up(x, y) => {
                self.hover = self.hit_at(x, y);
                let down = self.press.take();
                if let (Some(d), Some(h)) = (down, self.hover) {
                    if d == h {
                        self.fire(ctx, h);
                    }
                }
            }
            Input::RightDown(..) | Input::Key(KeyCode::Tab) | Input::Key(KeyCode::Escape) => {
                ctx.close(ScreenResult::Resume);
            }
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        let elapsed = ctx.now_ms.saturating_sub(self.opened_ms);
        if elapsed >= FADE_MS {
            self.paint(canvas);
            return;
        }
        // Cross-fade from what is under the museum.
        let mut shown = canvas.clone();
        self.paint(&mut shown);
        let t = (elapsed * 255 / FADE_MS) as u32;
        for (d, s) in canvas.rgba.iter_mut().zip(&shown.rgba) {
            *d = ((*d as u32 * (255 - t) + *s as u32 * t + 127) / 255) as u8;
        }
    }

    /// The buttons: the five modes, the way back, then in the CG mode the
    /// six page tabs and the thumbnails.
    fn buttons(&self) -> Vec<(i32, i32)> {
        let mut out: Vec<(i32, i32)> = self
            .buttons
            .iter()
            .map(|b| match b {
                Some(b) => (
                    b.x + b.strip.width as i32 / 2,
                    b.y + b.strip.height as i32 / 2,
                ),
                None => (-1, -1),
            })
            .collect();
        out.push(match &self.back {
            Some(b) => (
                b.x + b.item.width as i32 / 2,
                b.y + b.item.height as i32 / 2,
            ),
            None => (-1, -1),
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, strip_pic, vm_after, Rig};

    /// Five mode buttons of 10 x 5 px side by side and a back button.
    const CFG: &str = "[museum phase]\nmode state = @museum_state\n\
        mode0 = m0, 4, 0, 0\nmode0 state = 0x1\n\
        mode1 = m1, 4, 10, 0\nmode1 state = 0x2\n\
        mode2 = m2, 4, 20, 0\nmode2 state = 0x4\n\
        mode3 = m3, 4, 30, 0\nmode3 state = 0x8\n\
        mode4 = m4, 4, 40, 0\nmode4 state = 0x10\n\
        return to title = back, 2, 50, 0\n";

    fn rig(state: i32) -> Rig {
        let mut vm = vm_after(&[msg("x")], &["@museum_state"]);
        vm.globals[0] = state;
        let mut r = Rig::new(vm, CFG, (100, 40));
        for k in 0..MODES {
            r.assets.add(&format!("m{k}"), strip_pic(10, 5, 4));
        }
        r.assets.add("back", strip_pic(10, 5, 2));
        r
    }

    fn click(m: &mut Museum, ctx: &mut ScreenCtx, x: i32, y: i32) {
        m.input(ctx, Input::Move(x, y));
        m.input(ctx, Input::Down(x, y));
        m.input(ctx, Input::Up(x, y));
    }

    #[test]
    fn buttons_follow_the_unlock_bits() {
        // Bits 1 and 4: BGM and CG.
        let mut r = rig(0x5);
        let mut ctx = r.ctx();
        let m = Museum::open(&mut ctx).unwrap();
        assert_eq!(m.mode(), 0);
        // The open mode is selected, an unlocked one is plain, the rest
        // are locked on frame 3, also under the pointer.
        assert_eq!(m.button_frame(0, false), SELECTED);
        assert_eq!(m.button_frame(2, false), NORMAL);
        assert_eq!(m.button_frame(2, true), HOVER);
        for k in [1, 3, 4] {
            assert_eq!(m.button_frame(k, false), LOCKED);
            assert_eq!(m.button_frame(k, true), LOCKED);
        }
    }

    #[test]
    fn nothing_unlocked_locks_every_button() {
        let mut r = rig(0);
        let mut ctx = r.ctx();
        let m = Museum::open(&mut ctx).unwrap();
        assert!((0..MODES).all(|k| m.button_frame(k, false) == LOCKED));
        let mut r = rig(-1);
        let mut ctx = r.ctx();
        let m = Museum::open(&mut ctx).unwrap();
        assert!((1..MODES).all(|k| m.button_frame(k, false) == NORMAL));
    }

    #[test]
    fn a_locked_button_does_not_switch_the_mode() {
        let mut r = rig(0x5);
        let mut ctx = r.ctx();
        let mut m = Museum::open(&mut ctx).unwrap();
        click(&mut m, &mut ctx, 12, 2);
        assert_eq!(m.mode(), 0);
        click(&mut m, &mut ctx, 22, 2);
        assert_eq!(m.mode(), MODE_CG);
        assert_eq!(m.button_frame(2, false), SELECTED);
        assert!(ctx.take_request().is_none());
    }

    #[test]
    fn the_way_back_closes_and_so_do_right_click_and_tab() {
        let mut r = rig(-1);
        let mut ctx = r.ctx();
        let mut m = Museum::open(&mut ctx).unwrap();
        click(&mut m, &mut ctx, 52, 2);
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
        m.input(&mut ctx, Input::RightDown(0, 30));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
    }

    #[test]
    fn the_unlock_mask_is_read_by_name() {
        let r = rig(0x14);
        let sc = r.vm.script();
        assert_eq!(global_value(sc, &r.vm.globals, "@museum_state"), 0x14);
        assert_eq!(global_value(sc, &r.vm.globals, "museum_state"), 0x14);
        assert_eq!(global_value(sc, &r.vm.globals, "@other"), 0);
        assert!(mode_unlocked(0x14, 0x4));
        assert!(!mode_unlocked(0x14, 0x2));
    }
}
