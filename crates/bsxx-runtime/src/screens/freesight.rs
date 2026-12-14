//! The free-sight screen (`open freesight`): the scene with the view
//! control of `[free-sight screen]` over it (see [`super::view`]). The view
//! values it edits are the ones of the dress screen; the tall character
//! pictures in the scene follow them as they change.
//!
//! Read: the optional `base` picture is drawn over the scene, then the
//! `ok button` and `cancel button` if the game gives them, then the control.
//! The values are saved when the screen opens. The ok button keeps what was
//! set and closes; the cancel button, the right button and Tab put the
//! saved values back and close. A game with neither button can only cancel,
//! so its changes do not stay. No game checked so far reaches this screen
//! (no key, no menu button), and none sets `base` or the two buttons.

use super::button::{self, SysSound};
use super::view::{load_item, set_view_pos, view_pos, Item, ViewControl, ViewHit, WHEEL_STEP};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, Picture};

/// What the pointer can be over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    View(ViewHit),
    Ok,
    Cancel,
}

pub struct FreeSight {
    base: Option<Picture>,
    ok: Option<Item>,
    cancel: Option<Item>,
    view: ViewControl,
    /// The view values when the screen opened.
    saved: [u32; 2],
    hover: Option<Hit>,
    press: Option<Hit>,
    dragging: bool,
}

// Frames of the ok and cancel buttons (Read): the first is the
// hit mask, then rest and pointer over; a frame past the end of the strip
// is not taken and the last one stays.

impl FreeSight {
    /// `None` when the game has no `[free-sight screen]` section.
    pub fn open(ctx: &mut ScreenCtx) -> Option<FreeSight> {
        let cfg = ctx.cfg?;
        let sec = cfg.section("free-sight screen")?;
        let (w, h) = ctx.size;
        let base = sec
            .get("base")
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        Some(FreeSight {
            base,
            ok: load_item(ctx, sec, "ok button"),
            cancel: load_item(ctx, sec, "cancel button"),
            view: ViewControl::load(ctx, sec),
            saved: ctx.options.dress.view,
            hover: None,
            press: None,
            dragging: false,
        })
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        let on = |it: &Option<Item>| {
            it.as_ref()
                .is_some_and(|it| it.strip.pixel(0, x - it.x, y - it.y)[3] > 0)
        };
        if on(&self.ok) {
            return Some(Hit::Ok);
        }
        if on(&self.cancel) {
            return Some(Hit::Cancel);
        }
        self.view.hit_at(x, y).map(Hit::View)
    }

    fn point(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) -> Option<Hit> {
        let at = self.hit_at(x, y);
        if at.is_some() && at != self.hover {
            button::play(ctx, SysSound::Check);
        }
        self.hover = at;
        at
    }

    fn cancel(&mut self, ctx: &mut ScreenCtx) {
        ctx.options.dress.view = self.saved;
        ctx.close(ScreenResult::Resume);
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, hit: Hit) {
        match hit {
            Hit::Ok => ctx.close(ScreenResult::Resume),
            Hit::Cancel => self.cancel(ctx),
            Hit::View(ViewHit::Preset(i)) => ctx.options.dress.view[1] = i as u32,
            Hit::View(ViewHit::Meter) => {}
        }
    }
}

impl Screen for FreeSight {
    fn name(&self) -> &str {
        "freesight"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => {
                self.point(ctx, x, y);
                if self.dragging {
                    set_view_pos(&mut ctx.options.dress, self.view.meter_value(y));
                }
            }
            Input::Down(x, y) => {
                self.press = self.point(ctx, x, y);
                if self.press == Some(Hit::View(ViewHit::Meter)) {
                    self.dragging = true;
                    set_view_pos(&mut ctx.options.dress, self.view.meter_value(y));
                }
                if let Some(h) = self.press.take() {
                    self.fire(ctx, h);
                }
            }
            Input::Up(..) => self.dragging = false,
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => self.cancel(ctx),
            Input::Wheel(d) => {
                let st = &mut ctx.options.dress;
                let v = view_pos(st) - d.signum() as f32 * WHEEL_STEP;
                set_view_pos(st, v);
            }
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        if let Some(b) = &self.base {
            blit(canvas, b, 0, 0, 255);
        }
        for (it, hit) in [(&self.ok, Hit::Ok), (&self.cancel, Hit::Cancel)] {
            if let Some(it) = it {
                let f = (1 + usize::from(self.hover == Some(hit))).min(it.strip.len() - 1);
                it.strip.draw(canvas, it.x, it.y, f, 255);
            }
        }
        let hover = match self.hover {
            Some(Hit::View(v)) => Some(v),
            _ => None,
        };
        self.view.paint(canvas, &ctx.options.dress, hover);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, strip_pic, vm_after, Rig};

    const CFG: &str = "[free-sight screen]\nmode = 1\nfixed position = 10, 20, 30\n\
        meter region = 80, 10, 90, 110\n\
        face button = pre, 4, 50, 10\nbust button = pre, 4, 50, 30\nhip button = pre, 4, 50, 50\n\
        knob = knob, 1, 80, 10\nok button = ok, 2, 0, 0\ncancel button = ok, 2, 0, 20\n";

    fn rig() -> Rig {
        let mut r = Rig::new(vm_after(&[msg("x")], &[]), CFG, (100, 120));
        r.assets.add("pre", strip_pic(20, 10, 4));
        r.assets.add("knob", strip_pic(10, 10, 1));
        r.assets.add("ok", strip_pic(20, 10, 2));
        r
    }

    fn click(s: &mut FreeSight, ctx: &mut ScreenCtx, x: i32, y: i32) {
        s.input(ctx, Input::Move(x, y));
        s.input(ctx, Input::Down(x, y));
        s.input(ctx, Input::Up(x, y));
    }

    #[test]
    fn needs_the_section() {
        let mut r = rig();
        r.cfg = None;
        assert!(FreeSight::open(&mut r.ctx()).is_none());
    }

    #[test]
    fn ok_keeps_the_view_and_cancel_puts_it_back() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut s = FreeSight::open(&mut ctx).unwrap();
        click(&mut s, &mut ctx, 55, 35);
        assert_eq!(ctx.options.dress.view[1], 1);
        click(&mut s, &mut ctx, 85, 110);
        assert_eq!(ctx.options.dress.view[1], 3);
        assert_eq!(view_pos(&ctx.options.dress), 1.0);
        assert!(ctx.take_request().is_none());
        click(&mut s, &mut ctx, 5, 5);
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
        assert_eq!(ctx.options.dress.view[1], 3);
        click(&mut s, &mut ctx, 5, 25);
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
        assert_eq!(ctx.options.dress.view, [0, 0]);
    }

    #[test]
    fn the_meter_value_is_the_height_share_of_the_region() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut s = FreeSight::open(&mut ctx).unwrap();
        click(&mut s, &mut ctx, 85, 35);
        assert!((view_pos(&ctx.options.dress) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn right_click_cancels_and_the_wheel_moves_the_knob() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut s = FreeSight::open(&mut ctx).unwrap();
        s.input(&mut ctx, Input::Wheel(-1));
        assert!((view_pos(&ctx.options.dress) - WHEEL_STEP).abs() < 1e-6);
        s.input(&mut ctx, Input::RightDown(0, 0));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
        assert_eq!(ctx.options.dress.view, [0, 0]);
    }

    #[test]
    fn the_ok_button_shows_frame_one_at_rest_and_two_over_it() {
        let cfg3 = CFG.replace("ok button = ok, 2", "ok button = ok, 3");
        let mut r = Rig::new(vm_after(&[msg("x")], &[]), &cfg3, (100, 120));
        r.assets.add("pre", strip_pic(20, 10, 4));
        r.assets.add("knob", strip_pic(10, 10, 1));
        r.assets.add("ok", strip_pic(20, 10, 3));
        let mut ctx = r.ctx();
        let mut s = FreeSight::open(&mut ctx).unwrap();
        // Frame k of the test strip is red = 10 k (drawn as 10 k - 1).
        fn red(s: &FreeSight, ctx: &ScreenCtx) -> u8 {
            let opts = ctx.options.clone();
            let dctx = DrawCtx {
                now_ms: 0,
                size: (100, 120),
                cfg: None,
                ui: None,
                options: &opts,
                vm: &*ctx.vm,
            };
            let mut c = Canvas::new(100, 120);
            s.draw(&dctx, &mut c);
            c.rgba[(5 * 100 + 5) * 4]
        }
        assert_eq!(red(&s, &ctx), 9);
        s.input(&mut ctx, Input::Move(5, 5));
        assert_eq!(red(&s, &ctx), 19);
        // With a strip of two frames the hover frame does not exist.
        let mut r = Rig::new(vm_after(&[msg("x")], &[]), CFG, (100, 120));
        r.assets.add("pre", strip_pic(20, 10, 4));
        r.assets.add("knob", strip_pic(10, 10, 1));
        r.assets.add("ok", strip_pic(20, 10, 2));
        let mut ctx = r.ctx();
        let mut s = FreeSight::open(&mut ctx).unwrap();
        s.input(&mut ctx, Input::Move(5, 5));
        assert_eq!(red(&s, &ctx), 9);
    }
}
