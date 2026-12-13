//! A yes/no box over the other screens. The original shows a system message
//! box for these questions; the runtime draws its own.

use super::button::Press;
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit_part, Canvas};
use crate::picture::{Part, BLEND_ALPHA};
use crate::windows::text::{put_glyph, Bitmap};
use crate::windows::Windows;

/// What a yes does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Yes {
    Quit,
    /// Restart the script, as the save and load screen's title button does.
    Reset,
    ResetJump(String),
}

const PANEL: (i32, i32) = (420, 150);
const BUTTON: (i32, i32) = (140, 36);
const FONT_PX: i32 = 20;

pub struct Confirm {
    message: String,
    yes: Yes,
    size: (u32, u32),
    hover: Option<usize>,
    press: Press,
}

impl Confirm {
    pub fn new(message: &str, yes: Yes, size: (u32, u32)) -> Confirm {
        Confirm {
            message: message.to_string(),
            yes,
            size,
            hover: None,
            press: Press::default(),
        }
    }

    fn panel(&self) -> (i32, i32) {
        (
            (self.size.0 as i32 - PANEL.0) / 2,
            (self.size.1 as i32 - PANEL.1) / 2,
        )
    }

    /// The rectangle of button 0 (yes) or 1 (no).
    fn rect(&self, i: usize) -> (i32, i32, i32, i32) {
        let (px, py) = self.panel();
        let x = px + 40 + i as i32 * (PANEL.0 - 80 - BUTTON.0);
        (x, py + PANEL.1 - BUTTON.1 - 20, BUTTON.0, BUTTON.1)
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        (0..2).find(|&i| {
            let (rx, ry, w, h) = self.rect(i);
            (rx..rx + w).contains(&x) && (ry..ry + h).contains(&y)
        })
    }

    fn answer(&self, ctx: &mut ScreenCtx, yes: bool) {
        if !yes {
            ctx.close(ScreenResult::Resume);
            return;
        }
        ctx.close(match &self.yes {
            Yes::Quit => ScreenResult::Quit,
            Yes::Reset => ScreenResult::Reset,
            Yes::ResetJump(l) => ScreenResult::ResetJump(l.clone()),
        });
    }
}

fn fill(canvas: &mut Canvas, rect: (i32, i32, i32, i32), rgba: [u8; 4]) {
    let part = Part {
        x: 0,
        y: 0,
        width: rect.2.max(0) as u32,
        height: rect.3.max(0) as u32,
        rgba: rgba.repeat(rect.2.max(0) as usize * rect.3.max(0) as usize),
        blend: BLEND_ALPHA,
        opacity: 255,
    };
    blit_part(canvas, &part, rect.0, rect.1, 255);
}

/// Draws a line of text with the game's font; nothing without a font.
/// `x` is the left edge, `y` the top.
pub fn draw_text(ui: Option<&Windows>, canvas: &mut Canvas, text: &str, x: i32, y: i32, px: i32) {
    let Some(ui) = ui else { return };
    let fonts = ui.fonts();
    let w = text.chars().count() as i32 * px + 4;
    let mut bmp = Bitmap::new(w, px * 2);
    let mut pen = 0;
    for ch in text.chars() {
        if let Some(g) = fonts.glyph(ch, px, 1.0) {
            put_glyph(&mut bmp, &g, pen + g.dx, g.dy, [255, 255, 255], false, 0);
        }
        pen += px;
    }
    let part = Part {
        x: 0,
        y: 0,
        width: bmp.w as u32,
        height: bmp.h as u32,
        rgba: bmp.rgba,
        blend: BLEND_ALPHA,
        opacity: 255,
    };
    blit_part(canvas, &part, x, y, 255);
}

impl Screen for Confirm {
    fn name(&self) -> &str {
        "confirm"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => self.hover = self.at(x, y),
            Input::Down(x, y) => {
                self.hover = self.at(x, y);
                self.press.down(self.hover);
            }
            Input::Up(x, y) => {
                self.hover = self.at(x, y);
                if let Some(i) = self.press.up(self.hover) {
                    self.answer(ctx, i == 0);
                }
            }
            // The default button of the original box is yes.
            Input::Key(KeyCode::Enter) => self.answer(ctx, true),
            Input::Key(KeyCode::Escape) => self.answer(ctx, false),
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        fill(
            canvas,
            (0, 0, self.size.0 as i32, self.size.1 as i32),
            [0, 0, 0, 110],
        );
        let (px, py) = self.panel();
        fill(
            canvas,
            (px - 2, py - 2, PANEL.0 + 4, PANEL.1 + 4),
            [255, 255, 255, 255],
        );
        fill(canvas, (px, py, PANEL.0, PANEL.1), [24, 24, 32, 255]);
        let text_w = self.message.chars().count() as i32 * FONT_PX;
        draw_text(
            ctx.ui,
            canvas,
            &self.message,
            px + (PANEL.0 - text_w) / 2,
            py + 30,
            FONT_PX,
        );
        for (i, label) in ["はい", "いいえ"].into_iter().enumerate() {
            let r = self.rect(i);
            let shade = if self.hover == Some(i) { 120 } else { 70 };
            fill(canvas, r, [shade, shade, shade + 20, 255]);
            let w = label.chars().count() as i32 * FONT_PX;
            draw_text(ctx.ui, canvas, label, r.0 + (r.2 - w) / 2, r.1 + 6, FONT_PX);
        }
    }

    fn buttons(&self) -> Vec<(i32, i32)> {
        (0..2)
            .map(|i| {
                let r = self.rect(i);
                (r.0 + r.2 / 2, r.1 + r.3 / 2)
            })
            .collect()
    }
}
