//! The title screen: opened by the script's `system "title"`.
//!
//! The picture, the button strips and their places come from the
//! `[title phase]` section of `bsxx.cfg`. The cursor is looked up in a
//! full-screen mask whose pixels hold the button index. A button under the
//! cursor shows its second frame.

use super::button::{self, title_hit, HitMask, Hover, Press, Strip, SysSound, TITLE_FRAMES};
use super::dialog::{Confirm, Yes};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, Picture};

/// The labels the engine itself jumps to; the script has to define them.
/// (Read: they are fixed in the engine, not in the cfg.)
pub const LABEL_OPENING: &str = "opening";
pub const LABEL_PROLOGUE: &str = "prologue";

/// The cross-fade from the scene to the title when it opens.
/// The label of the title screen (Read: fixed in the engine).
pub const LABEL_TITLE: &str = "title";

pub const FADE_MS: u64 = 500;

/// Fade of the BGM when the title starts it, in tenths of a second.
const BGM_FADE: i32 = 5;
/// Fade of the BGM when the title is left for the game, in tenths of a
/// second.
const BGM_LEAVE_FADE: i32 = 30;

/// The buttons in the order of the hit mask values (Read).
const KEYS: [&str; 6] = ["op", "start", "load", "museum", "config", "quit"];

const OP: usize = 0;
const START: usize = 1;
const LOAD: usize = 2;
const MUSEUM: usize = 3;
const CONFIG: usize = 4;
const QUIT: usize = 5;

struct Item {
    strip: Strip,
    x: i32,
    y: i32,
}

pub struct TitleScreen {
    base: Picture,
    mask: Option<HitMask>,
    /// By hit value; a key the cfg does not list is empty.
    items: Vec<Option<Item>>,
    hover: Hover,
    press: Press,
    opened_ms: u64,
}

impl TitleScreen {
    /// Loads the title from the game's cfg. `None` when the game has no
    /// `[title phase]` with a base picture; the BGM is started here.
    pub fn open(ctx: &mut ScreenCtx) -> Option<TitleScreen> {
        let sec = ctx.cfg?.section("title phase")?;
        let (w, h) = ctx.size;
        let base = load_picture(ctx.assets, sec.get("base")?, w, h)?;
        let mask = sec
            .get("hit table")
            .and_then(|n| load_picture(ctx.assets, n, w, h))
            .and_then(|p| HitMask::from_picture(&p, button::HIT_NONE));
        let mut items = Vec::new();
        for key in KEYS {
            let f = sec.list(key);
            let item = (|| {
                let pic = load_picture(ctx.assets, f.first()?, w, h)?;
                let frames = f.get(1)?.parse().unwrap_or(TITLE_FRAMES);
                let x = sec.int_list(key).get(2).copied().flatten()? as i32;
                let y = sec.int_list(key).get(3).copied().flatten()? as i32;
                Some(Item {
                    strip: Strip::split(&pic, frames)?,
                    x,
                    y,
                })
            })();
            items.push(item);
        }
        let bgm = sec.get("bgm name").map(str::to_string);
        if let (Some(name), Some(sound)) = (bgm, ctx.sound.as_mut()) {
            sound.bgm_play(BGM_FADE, &name);
        }
        Some(TitleScreen {
            base,
            mask,
            items,
            hover: Hover::default(),
            press: Press::default(),
            opened_ms: ctx.now_ms,
        })
    }

    fn lookup(&self, x: i32, y: i32) -> Option<usize> {
        let i = title_hit(self.mask.as_ref()?, x, y)?;
        self.items.get(i)?.as_ref().map(|_| i)
    }

    fn paint(&self, canvas: &mut Canvas, hover: Option<usize>, buttons: bool) {
        blit(canvas, &self.base, 0, 0, 255);
        if buttons {
            for (i, it) in self.items.iter().enumerate() {
                if let Some(it) = it {
                    it.strip
                        .draw(canvas, it.x, it.y, usize::from(hover == Some(i)), 255);
                }
            }
        }
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, i: usize) {
        if i != QUIT {
            button::play(ctx, SysSound::Done);
        }
        match i {
            OP | START => {
                // Leaving for the game: the BGM fades out, then the VM is
                // reset (stack, `#` variables and choices; `@` variables
                // stay) and goes to the label.
                if let Some(s) = ctx.sound.as_mut() {
                    s.bgm_stop(BGM_LEAVE_FADE);
                }
                let label = if i == OP {
                    LABEL_OPENING
                } else {
                    LABEL_PROLOGUE
                };
                ctx.close(ScreenResult::ResetJump(label.to_string()));
            }
            LOAD => match super::saveload_screen(ctx) {
                Some(s) => ctx.push(s),
                None => ctx.report("title: load screen"),
            },
            MUSEUM => match super::museum::Museum::open(ctx) {
                Some(m) => ctx.push(Box::new(m)),
                None => ctx.report("title: museum"),
            },
            CONFIG => match super::config::ConfigScreen::open(ctx) {
                Some(c) => ctx.push(Box::new(c)),
                None => ctx.report("title: config screen"),
            },
            QUIT => ctx.push(Box::new(Confirm::new(
                "終了しますか？",
                Yes::Quit,
                ctx.size,
            ))),
            _ => {}
        }
    }
}

impl Screen for TitleScreen {
    fn name(&self) -> &str {
        "title"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => {
                let at = self.lookup(x, y);
                self.hover.update(ctx, at);
            }
            Input::Down(x, y) => {
                let at = self.lookup(x, y);
                self.hover.update(ctx, at);
                self.press.down(at);
            }
            Input::Up(x, y) => {
                let at = self.lookup(x, y);
                self.hover.update(ctx, at);
                if let Some(i) = self.press.up(at) {
                    self.fire(ctx, i);
                }
            }
            Input::Key(KeyCode::Escape) => {}
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        let elapsed = ctx.now_ms.saturating_sub(self.opened_ms);
        if elapsed >= FADE_MS {
            self.paint(canvas, self.hover.current(), true);
            return;
        }
        // Cross-fade: the title is drawn on a copy and mixed over the scene.
        let mut shown = canvas.clone();
        self.paint(&mut shown, self.hover.current(), true);
        let t = (elapsed * 255 / FADE_MS) as u32;
        for (d, s) in canvas.rgba.iter_mut().zip(&shown.rgba) {
            *d = ((*d as u32 * (255 - t) + *s as u32 * t + 127) / 255) as u8;
        }
    }

    /// Under another screen only the picture shows, without the buttons.
    fn draw_below(&self, _ctx: &DrawCtx, canvas: &mut Canvas) {
        self.paint(canvas, None, false);
    }

    fn buttons(&self) -> Vec<(i32, i32)> {
        self.items
            .iter()
            .map(|it| match it {
                Some(it) => (
                    it.x + it.strip.width as i32 / 2,
                    it.y + it.strip.height as i32 / 2,
                ),
                None => (-1, -1),
            })
            .collect()
    }
}
