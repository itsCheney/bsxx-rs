//! The view control of `[free-sight screen]`: three preset buttons (face,
//! bust, hip) and a vertical meter with a knob. The dress screen embeds it
//! (`enable view control`); the free-sight screen is made of it. Both edit
//! `DressState::view`: the free position (0 to 1) and the preset (0 to 2,
//! or 3 for the free position).

use super::button::Strip;
use super::ScreenCtx;
use crate::compose::Canvas;
use crate::dress::DressState;
use crate::picture::load_picture;
use bsxx_format::cfg::Section;

/// Frames of a view button: 0 is only the shape, then normal, hover, selected.
pub(super) const NORMAL: usize = 1;
pub(super) const HOVER: usize = 2;
pub(super) const SELECTED: usize = 3;

/// How far one wheel notch moves the free view position (Guess).
pub(super) const WHEEL_STEP: f32 = 0.05;

/// A strip with its place.
pub(super) struct Item {
    pub strip: Strip,
    pub x: i32,
    pub y: i32,
}

/// Loads `key = picture, frames, x, y` of a section.
pub(super) fn load_item(ctx: &mut ScreenCtx, sec: &Section, key: &str) -> Option<Item> {
    let f = sec.list(key);
    let name = f.first().filter(|n| !n.is_empty())?;
    let frames = sec.int_list(key).get(1).copied().flatten().unwrap_or(1);
    let at = |i: usize| sec.int_list(key).get(i).copied().flatten().unwrap_or(0) as i32;
    let pic = load_picture(ctx.assets, name, ctx.size.0, ctx.size.1)?;
    Some(Item {
        strip: Strip::split(&pic, frames.max(1) as usize)?,
        x: at(2),
        y: at(3),
    })
}

/// What the pointer is over in the control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewHit {
    /// 0 face, 1 bust, 2 hip.
    Preset(usize),
    Meter,
}

/// The pictures and places of the control.
pub(super) struct ViewControl {
    pub presets: [Option<Item>; 3],
    pub knob: Option<Item>,
    /// x0, y0, x1, y1 of the meter.
    pub region: (i32, i32, i32, i32),
}

/// The free view position, 0 to 1.
pub(super) fn view_pos(st: &DressState) -> f32 {
    f32::from_bits(st.view[0]).clamp(0.0, 1.0)
}

/// Sets the free position; the preset becomes the free one (3).
pub(super) fn set_view_pos(st: &mut DressState, v: f32) {
    st.view = [v.clamp(0.0, 1.0).to_bits(), 3];
}

impl ViewControl {
    pub fn load(ctx: &mut ScreenCtx, fs: &Section) -> ViewControl {
        let r = fs.int_list("meter region");
        let g = |i: usize| r.get(i).copied().flatten().unwrap_or(0) as i32;
        ViewControl {
            presets: [
                load_item(ctx, fs, "face button"),
                load_item(ctx, fs, "bust button"),
                load_item(ctx, fs, "hip button"),
            ],
            knob: load_item(ctx, fs, "knob"),
            region: (g(0), g(1), g(2), g(3)),
        }
    }

    /// The meter or the preset button under a point. A button counts where
    /// its normal frame is not clear; the meter is its whole region and
    /// wins (Guess: the original tests the meter first).
    pub fn hit_at(&self, x: i32, y: i32) -> Option<ViewHit> {
        let (x0, y0, x1, y1) = self.region;
        if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
            return Some(ViewHit::Meter);
        }
        self.presets.iter().enumerate().rev().find_map(|(i, it)| {
            let it = it.as_ref()?;
            (it.strip.pixel(NORMAL, x - it.x, y - it.y)[3] > 0).then_some(ViewHit::Preset(i))
        })
    }

    /// The position a point of the meter stands for: the knob's centre is
    /// put at the point (the span is the meter height minus the knob; a
    /// Guess).
    pub fn meter_value(&self, y: i32) -> f32 {
        let kh = self.knob.as_ref().map_or(0, |k| k.strip.height as i32);
        let span = (self.region.3 - self.region.1 - kh).max(1) as f32;
        ((y - self.region.1 - kh / 2) as f32 / span).clamp(0.0, 1.0)
    }

    /// Draws the preset buttons (the chosen one selected, the hovered one
    /// lit) and the knob.
    pub fn paint(&self, canvas: &mut Canvas, st: &DressState, hover: Option<ViewHit>) {
        self.paint_buttons(canvas, st, hover);
        self.paint_knob(canvas, st);
    }

    pub fn paint_buttons(&self, canvas: &mut Canvas, st: &DressState, hover: Option<ViewHit>) {
        for (i, it) in self.presets.iter().enumerate() {
            if let Some(it) = it {
                let f = if st.view[1] as usize == i {
                    SELECTED
                } else if hover == Some(ViewHit::Preset(i)) {
                    HOVER
                } else {
                    NORMAL
                };
                it.strip.draw(canvas, it.x, it.y, f, 255);
            }
        }
    }

    pub fn paint_knob(&self, canvas: &mut Canvas, st: &DressState) {
        if let Some(k) = &self.knob {
            let span = (self.region.3 - self.region.1 - k.strip.height as i32).max(0);
            let y = self.region.1 + (view_pos(st) * span as f32).round() as i32;
            k.strip.draw(canvas, self.region.0, y, 0, 255);
        }
    }
}
