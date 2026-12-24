//! The notice windows that name an unlocked achievement (`[notice]` in
//! `bsxx.cfg`): small windows that fade in over everything, stay a while
//! and fade out. More than fit at once wait in line.

use crate::compose::{blit_part, Canvas};
use crate::picture::{Assets, Part, BLEND_ALPHA};
use crate::windows::text::{pixel_size, Fonts};
use bsxx_format::cfg::Config;
use std::collections::VecDeque;

/// Length of a fade in or out in ms; the opacity is the ms left or gone.
const FADE: u64 = 255;
/// Left edge of the first line; also of a second line without a width.
const LEFT: i32 = 8;
const LINE1: i32 = 8;
const LINE2: i32 = 32;
const ANNOUNCE: &str = "実績を達成しました：";

#[derive(Debug, Clone, Default)]
struct Window {
    /// The picture with its text and the times it starts and ends.
    shown: Option<(Part, u64, u64)>,
    alpha: u8,
    waiting: VecDeque<String>,
}

/// The windows and how they look.
#[derive(Debug, Clone)]
pub struct Notices {
    base: Part,
    pos: (i32, i32),
    next: (i32, i32),
    time: u64,
    announce: String,
    px: i32,
    windows: Vec<Window>,
}

impl Notices {
    /// `None` for a game without the section, its picture or any window.
    pub fn load(cfg: &Config, assets: &mut dyn Assets, screen_w: u32) -> Option<Notices> {
        let s = cfg.section("notice")?;
        let int = |k: &str| s.int(k).map(|v| v as i32);
        let pair = |k: &str| match s.int_list(k)[..] {
            [Some(x), Some(y), ..] => Some((x as i32, y as i32)),
            _ => None,
        };
        let base = assets.picture(s.get("base")?)?.parts.into_iter().next()?;
        let max = int("max").unwrap_or(0).max(0) as usize;
        if max == 0 {
            return None;
        }
        Some(Notices {
            pos: pair("base pos").unwrap_or((screen_w as i32 - base.width as i32, 0)),
            next: pair("next pos").unwrap_or((0, 0)),
            time: int("display time").unwrap_or(0).max(0) as u64,
            announce: s
                .get("announce")
                .filter(|t| !t.is_empty())
                .unwrap_or(ANNOUNCE)
                .to_string(),
            px: pixel_size(int("text size").filter(|&v| v > 0).unwrap_or(12)),
            windows: vec![Window::default(); max],
            base,
        })
    }

    /// Shows `name` in the window with the least to show, or puts it in that
    /// window's line.
    pub fn add(&mut self, fonts: Option<&Fonts>, name: &str, now: u64) {
        let load = |w: &Window| w.shown.is_some() as usize + w.waiting.len();
        // The first of equals.
        let Some(i) = (0..self.windows.len()).min_by_key(|&i| load(&self.windows[i])) else {
            return;
        };
        if self.windows[i].shown.is_some() {
            self.windows[i].waiting.push_back(name.to_string());
        } else {
            self.show(i, fonts, name, now);
            self.windows[i].alpha = 0;
        }
    }

    fn show(&mut self, i: usize, fonts: Option<&Fonts>, name: &str, now: u64) {
        let mut p = self.base.clone();
        if let Some(f) = fonts {
            draw_line(&mut p, f, &self.announce, LEFT, LINE1, self.px);
            let w = line_width(f, name, self.px);
            let x = match w {
                0 => LEFT,
                w => p.width as i32 / 2 - w / 2,
            };
            draw_line(&mut p, f, name, x, LINE2, self.px);
        }
        self.windows[i].shown = Some((p, now, now + self.time));
    }

    /// Moves the windows on to `now`. Returns how many came to rest (each
    /// plays its sound then).
    pub fn step(&mut self, fonts: Option<&Fonts>, now: u64) -> usize {
        let mut rested = 0;
        for i in 0..self.windows.len() {
            let w = &mut self.windows[i];
            let Some((_, start, end)) = w.shown else {
                continue;
            };
            if end <= now {
                w.shown = None;
                // The engine looks at the line only during the fade out.
                // A jump of the clock over it must not leave names behind.
                if let Some(n) = w.waiting.pop_front() {
                    self.show(i, fonts, &n, now);
                    self.windows[i].alpha = 0;
                }
            } else if now - start < FADE {
                w.alpha = (now - start) as u8;
            } else if end - now <= FADE {
                if let Some(n) = w.waiting.pop_front() {
                    self.show(i, fonts, &n, now);
                    self.windows[i].alpha = 0;
                } else {
                    w.alpha = (end - now) as u8;
                }
            } else if w.alpha != 255 {
                w.alpha = 255;
                rested += 1;
            }
        }
        rested
    }

    /// When something next changes: `now` while a window fades, `None` when
    /// nothing is shown.
    pub fn next_change(&self, now: u64) -> Option<u64> {
        self.windows
            .iter()
            .filter_map(|w| {
                let (_, start, end) = w.shown.as_ref()?;
                let out = end.saturating_sub(FADE);
                Some(if w.alpha == 255 && now >= start + FADE && now < out {
                    out
                } else {
                    now
                })
            })
            .min()
    }

    pub fn draw(&self, c: &mut Canvas) {
        for (i, w) in self.windows.iter().enumerate() {
            let Some((p, ..)) = w.shown.as_ref().filter(|_| w.alpha > 0) else {
                continue;
            };
            let i = i as i32;
            let (x, y) = (self.pos.0 + self.next.0 * i, self.pos.1 + self.next.1 * i);
            let p = Part {
                blend: BLEND_ALPHA,
                opacity: 255,
                ..p.clone()
            };
            blit_part(c, &p, x, y, w.alpha);
        }
    }
}

const WEIGHT: i32 = 700;

fn line_width(fonts: &Fonts, text: &str, px: i32) -> i32 {
    let face = fonts.face_for(text.chars());
    text.chars().map(|c| fonts.advance(face, c, px)).sum()
}

/// Draws a line in plain white, without soft edges.
fn draw_line(p: &mut Part, fonts: &Fonts, text: &str, x: i32, y: i32, px: i32) {
    let face = fonts.face_for(text.chars());
    let mut pen = x;
    for ch in text.chars() {
        if let Some(g) = fonts.bits(face, ch, px, WEIGHT) {
            for (n, _) in g.bits.iter().enumerate().filter(|(_, &b)| b) {
                let (i, j) = ((n % g.w) as i32, (n / g.w) as i32);
                let (dx, dy) = (pen + g.dx + i, y + g.dy + j);
                if (0..p.width as i32).contains(&dx) && (0..p.height as i32).contains(&dy) {
                    let o = (dy as usize * p.width as usize + dx as usize) * 4;
                    p.rgba[o..o + 4].fill(255);
                }
            }
        }
        pen += fonts.advance(face, ch, px);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notices(max: usize) -> Notices {
        Notices {
            base: Part {
                x: 0,
                y: 0,
                width: 4,
                height: 2,
                rgba: [10, 20, 30, 255].repeat(8),
                blend: BLEND_ALPHA,
                opacity: 255,
            },
            pos: (0, 0),
            next: (0, 2),
            time: 1000,
            announce: ANNOUNCE.into(),
            px: 16,
            windows: vec![Window::default(); max],
        }
    }

    #[test]
    fn fades_in_rests_and_fades_out() {
        let mut n = notices(1);
        n.add(None, "a", 100);
        assert_eq!(n.step(None, 200), 0);
        assert_eq!(n.windows[0].alpha, 100);
        assert_eq!(n.next_change(200), Some(200));
        assert_eq!(n.step(None, 360), 1);
        assert_eq!(n.step(None, 400), 0);
        assert_eq!(n.windows[0].alpha, 255);
        assert_eq!(n.next_change(400), Some(845));
        assert_eq!(n.step(None, 1000), 0);
        assert_eq!(n.windows[0].alpha, 100);
        n.step(None, 1100);
        assert_eq!(n.next_change(1100), None);
    }

    #[test]
    fn names_go_to_the_window_with_the_least_to_show() {
        let mut n = notices(2);
        for t in ["a", "b", "c", "d", "e"] {
            n.add(None, t, 0);
        }
        assert_eq!(n.windows[0].waiting, ["c", "e"]);
        assert_eq!(n.windows[1].waiting, ["d"]);
        assert_eq!(n.step(None, 300), 2);
        // The next name takes the place of the fade out.
        n.step(None, 750);
        assert_eq!(n.windows[0].waiting, ["e"]);
        assert_eq!(n.windows[0].shown.as_ref().unwrap().1, 750);
        n.step(None, 760);
        assert_eq!(n.windows[0].alpha, 10);
        assert_eq!(n.step(None, 1100), 2);
    }
}
