//! The colour picker of the free messages: a target (text or edge) and four
//! bars for red, green, blue and alpha.

use super::super::button::Strip;
use super::super::cg::{layout_strip, Placed};
use super::{points, BuRoom, ScreenCtx};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, IndexMap, Picture};
use bsxx_format::layout::Value;

/// Picker ids are this plus the value of the hit picture.
pub(super) const ID_PICK: u32 = 0x8000;
const CLOSE: u32 = 125;
const BAR0: u32 = 100;
/// The bits of the four channels in an ARGB word, in the order of the bars.
const SHIFT: [u32; 4] = [16, 8, 0, 24];

struct Bar {
    bar: Option<Placed<Strip>>,
    min: Option<Placed<Strip>>,
    max: Option<Placed<Strip>>,
}

pub(super) struct Picker {
    base: Option<Picture>,
    hit: Option<IndexMap>,
    radio: Option<Strip>,
    targets: Vec<(i32, i32)>,
    close: Option<Placed<Strip>>,
    bars: Vec<Bar>,
    /// Where it is, when it is open.
    pub at: Option<(i32, i32)>,
    /// 0 the text colour, 1 the edge colour.
    target: usize,
    /// The bar held.
    pub drag: Option<usize>,
}

impl Picker {
    pub fn load(ctx: &mut ScreenCtx, root: &Value) -> Picker {
        let (w, h) = ctx.size;
        let at = "edit_message.color_picker";
        let name = |k: &str| {
            root.get(&format!("{at}.{k}"))
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let radio = name("radio_button")
            .and_then(|n| load_picture(ctx.assets, &n, w, h))
            .and_then(|p| Strip::split(&p, 1));
        let hit = name("hit").and_then(|n| ctx.assets.index_map(&n));
        let bars = root
            .get(&format!("{at}.color_bar"))
            .and_then(Value::as_list)
            .map(|l| {
                l.iter()
                    .map(|b| {
                        let mut s = |k: &str| b.get(k).and_then(|v| layout_strip(ctx, v));
                        Bar {
                            bar: s("bar"),
                            min: s("min"),
                            max: s("max"),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        Picker {
            base: super::picture(ctx, root, &format!("{at}.base")),
            hit,
            radio,
            targets: points(root.get(&format!("{at}.target"))),
            close: root
                .get(&format!("{at}.close"))
                .and_then(|v| layout_strip(ctx, v)),
            bars,
            at: None,
            target: 0,
            drag: None,
        }
    }

    /// Opens at a place, pushed inside the screen.
    pub fn open(&mut self, x: i32, y: i32, screen: (u32, u32)) {
        let (w, h) = self.base.as_ref().map_or((0, 0), |b| (b.width, b.height));
        let fit = |v: i32, size: u32, room: u32| v.clamp(0, (room as i32 - size as i32).max(0));
        self.at = Some((fit(x, w, screen.0), fit(y, h, screen.1)));
        (self.target, self.drag) = (0, None);
    }

    pub fn close(&mut self) {
        (self.at, self.drag) = (None, None);
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<u32> {
        let at = self.at?;
        let v = self.hit.as_ref()?.at(x - at.0, y - at.1);
        u32::try_from(v).ok().map(|v| ID_PICK + v)
    }
}

impl BuRoom {
    /// The colour the picker works on.
    fn picked(&mut self) -> Option<&mut u32> {
        let m = self.msg.free.get_mut(self.msg.current?)?;
        Some(if self.msg.picker.target == 0 {
            &mut m.colour
        } else {
            &mut m.edge
        })
    }

    fn set_channel(&mut self, bar: usize, value: f32) {
        let byte = (value.clamp(0.0, 1.0) * 255.0) as u32;
        let shift = SHIFT[bar];
        if let Some(c) = self.picked() {
            *c = *c & !(0xff << shift) | byte << shift;
        }
    }

    pub(super) fn drag_picker(&mut self) {
        let p = &self.msg.picker;
        let (Some(i), Some(at)) = (p.drag, p.at) else {
            return;
        };
        let Some(b) = p.bars.get(i).and_then(|b| b.bar.as_ref()) else {
            return;
        };
        let span = (b.item.width.max(2) - 1) as f32;
        let v = (self.mouse.0 - at.0 - b.x) as f32 / span;
        self.set_channel(i, v);
    }

    pub(super) fn click_picker(&mut self, id: u32) {
        match id.wrapping_sub(ID_PICK) {
            t @ 0..=1 => self.msg.picker.target = t as usize,
            // The end buttons: even ids are the minimum.
            v @ 2..=9 => self.set_channel((v as usize - 2) / 2, (v % 2) as f32),
            v if (BAR0..BAR0 + 4).contains(&v) => {
                self.msg.picker.drag = Some((v - BAR0) as usize);
                self.drag_picker();
            }
            CLOSE => {
                self.msg.picker.close();
                self.msg.caret_since = self.now;
            }
            _ => {}
        }
    }

    pub(super) fn draw_picker(&self, canvas: &mut Canvas, hover: Option<u32>) {
        let p = &self.msg.picker;
        let Some((x, y)) = p.at else { return };
        let Some(m) = self.msg.current.and_then(|i| self.msg.free.get(i)) else {
            return;
        };
        let colour = if p.target == 0 { m.colour } else { m.edge };
        let over = |v: u32| usize::from(hover == Some(ID_PICK + v));
        if let Some(b) = &p.base {
            blit(canvas, b, x, y, 255);
        }
        if let (Some(r), Some(t)) = (&p.radio, p.targets.get(p.target)) {
            r.draw(canvas, x + t.0, y + t.1, 0, 255);
        }
        if let Some(c) = &p.close {
            c.item.draw(canvas, x + c.x, y + c.y, over(CLOSE), 255);
        }
        for (i, b) in p.bars.iter().enumerate().take(4) {
            if let Some(s) = &b.bar {
                let value = (colour >> SHIFT[i] & 0xff) as f32 / 255.0;
                let cols = (s.item.width as f32 * value).round() as u32;
                s.item.draw_clipped(canvas, x + s.x, y + s.y, 0, cols);
            }
            for (k, e) in [&b.min, &b.max].into_iter().enumerate() {
                if let Some(e) = e {
                    let frame = over(2 + 2 * i as u32 + k as u32);
                    e.item.draw(canvas, x + e.x, y + e.y, frame, 255);
                }
            }
        }
    }
}
