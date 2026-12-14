//! The museum's background voice room: five columns, one for each
//! character, each with a list of voices to play, a volume slider with
//! minimum, maximum and stop buttons, and a scroll bar. A row at the bottom
//! has the same controls for all voices.
//!
//! The layout comes from the brace file `bgv_layout` of the game's
//! resources. Voices play as looping background voices of the character
//! (Read: the same voice kind as the `bgv` opcode); the sliders move the
//! options' volumes, the same ones the config screen has.

use super::button::Strip;
use super::cg::{inside, layout_strip, Placed};
use super::config::push_volumes;
use super::draw::fill;
use super::museum::Room;
use super::{DrawCtx, ScreenCtx};
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{load_picture, Part, Picture, BLEND_ALPHA};
use crate::windows::text::Bitmap;
use bsxx_format::layout::{self, Value};
use std::cell::RefCell;
use std::collections::HashMap;

/// Rows a wheel notch moves a column.
const WHEEL_ROWS: usize = 3;

type Rect = (i32, i32, i32, i32);

#[derive(Default)]
struct Control {
    stop: Option<Placed<Strip>>,
    min: Option<Placed<Strip>>,
    max: Option<Placed<Strip>>,
    volume: Option<(Placed<Strip>, Rect)>,
}

impl Control {
    fn read(ctx: &mut ScreenCtx, v: Option<&Value>) -> Control {
        let Some(v) = v else {
            return Control::default();
        };
        let volume = v.get("volume").and_then(|n| {
            let r = n.get("hit_region")?.as_rect()?;
            Some((
                layout_strip(ctx, n)?,
                (r.0 as i32, r.1 as i32, r.2 as i32, r.3 as i32),
            ))
        });
        Control {
            stop: v.get("stop").and_then(|n| layout_strip(ctx, n)),
            min: v.get("min").and_then(|n| layout_strip(ctx, n)),
            max: v.get("max").and_then(|n| layout_strip(ctx, n)),
            volume,
        }
    }

    /// Which part of the control is under a point (0 stop, 1 min, 2 max, 3
    /// volume).
    fn hit(&self, x: i32, y: i32) -> Option<u32> {
        let on = |p: &Option<Placed<Strip>>| {
            p.as_ref()
                .is_some_and(|p| inside(x, y, p.x, p.y, p.item.width, p.item.height))
        };
        if on(&self.stop) {
            return Some(0);
        }
        if on(&self.min) {
            return Some(1);
        }
        if on(&self.max) {
            return Some(2);
        }
        let (_, r) = self.volume.as_ref()?;
        inside(x, y, r.0, r.1, r.2 as u32, r.3 as u32).then_some(3)
    }

    /// The slider's value for a pointer x.
    fn value_at(&self, x: i32) -> Option<f32> {
        let (_, r) = self.volume.as_ref()?;
        Some(((x - r.0) as f32 / r.2.max(1) as f32).clamp(0.0, 1.0))
    }

    fn draw(&self, canvas: &mut Canvas, hover: Option<u32>, value: f32) {
        for (k, p) in [(0, &self.stop), (1, &self.min), (2, &self.max)] {
            if let Some(p) = p {
                // The first frame is a plain mask (Read); the button at
                // rest is the second and under the pointer the third.
                p.item
                    .draw(canvas, p.x, p.y, 1 + usize::from(hover == Some(k)), 255);
            }
        }
        if let Some((p, r)) = &self.volume {
            let cols = (value.clamp(0.0, 1.0) * r.2 as f32).round() as u32;
            p.item.draw_clipped(canvas, p.x, p.y, 0, cols);
        }
    }
}

struct Column {
    /// The character's number counted from 0 (the signature `01` is 0).
    speaker: usize,
    control: Control,
    bar: Option<Placed<Strip>>,
    /// Where the first row sits and its size.
    view: Rect,
    interval: (i32, i32),
    lines: usize,
    /// Label and voice file of each row.
    list: Vec<(String, String)>,
}

impl Column {
    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let (vx, vy, vw, _) = self.view;
        let step = self.interval.1.max(1);
        if x < vx || x >= vx + vw || y < vy {
            return None;
        }
        let r = ((y - vy) / step) as usize;
        (r < self.lines).then_some(r)
    }
}

pub struct BgvRoom {
    global: Control,
    cols: Vec<Column>,
    /// First visible row of each column.
    top: Vec<usize>,
    /// The voice each column plays: its row.
    playing: Vec<Option<usize>>,
    /// The slider being dragged: the column, or None for the global one.
    held: Option<Option<usize>>,
    /// Row bitmaps by column and row.
    texts: RefCell<HashMap<(usize, usize), Bitmap>>,
    /// The overlay look (`overlay_mode`): a base picture and a close
    /// button. Used where another screen holds this room (the bu editor).
    overlay_base: Option<Picture>,
    overlay_close: Option<Placed<Strip>>,
}

const GLOBAL: u32 = 0;

fn id(col: usize, part: u32) -> u32 {
    0x100 * (col as u32 + 1) + part
}

impl BgvRoom {
    /// `None` when the game has no `bgv_layout` file.
    pub fn open(ctx: &mut ScreenCtx) -> Option<BgvRoom> {
        let name = ctx
            .cfg
            .and_then(|c| c.get("museum phase - bgv", "layout"))
            .unwrap_or("bgv_layout")
            .to_string();
        let bytes = ctx.assets.script(&name)?;
        let root = match layout::parse(&bytes) {
            Ok(r) => r,
            Err(e) => {
                ctx.report(format!("bgv layout: {e}"));
                return None;
            }
        };
        let global = Control::read(ctx, root.get("control"));
        let (w, h) = ctx.size;
        let overlay_base = root
            .get("overlay_mode.base")
            .and_then(Value::as_str)
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        let overlay_close = root
            .get("overlay_mode.close")
            .and_then(|c| layout_strip(ctx, c));
        let mut cols = Vec::new();
        for c in root.get("characters")?.as_list()? {
            let n: usize = c
                .get("signature")
                .and_then(Value::as_str)
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(cols.len() + 1);
            let view = c
                .get("view.pos")
                .and_then(Value::as_rect)
                .map(|r| (r.0 as i32, r.1 as i32, r.2 as i32, r.3 as i32))
                .unwrap_or((0, 0, 0, 0));
            let interval = c
                .get("view.interval")
                .and_then(Value::as_point)
                .map(|p| (p.0 as i32, p.1 as i32))
                .unwrap_or((0, view.3));
            let list = c
                .get("list")
                .and_then(Value::as_map)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            cols.push(Column {
                speaker: n.saturating_sub(1),
                control: Control::read(ctx, c.get("control")),
                bar: c
                    .get("control.scroll_bar")
                    .and_then(|b| layout_strip(ctx, b)),
                view,
                interval,
                lines: c
                    .get("view.lines")
                    .and_then(Value::as_i64)
                    .unwrap_or(1)
                    .max(1) as usize,
                list,
            });
        }
        let n = cols.len();
        Some(BgvRoom {
            global,
            cols,
            top: vec![0; n],
            playing: vec![None; n],
            held: None,
            texts: RefCell::new(HashMap::new()),
            overlay_base,
            overlay_close,
        })
    }

    /// Whether a point is on the close button of the overlay look.
    pub fn close_hit(&self, x: i32, y: i32) -> bool {
        self.overlay_close
            .as_ref()
            .is_some_and(|c| inside(x, y, c.x, c.y, c.item.width, c.item.height))
    }

    /// Draws the room as an overlay: its base picture, the room, then the
    /// close button (`close_hover`: the pointer is over it).
    pub fn draw_overlay(
        &self,
        ctx: &DrawCtx,
        canvas: &mut Canvas,
        hover: Option<u32>,
        close_hover: bool,
    ) {
        if let Some(b) = &self.overlay_base {
            blit(canvas, b, 0, 0, 255);
        }
        self.draw(ctx, canvas, hover);
        if let Some(c) = &self.overlay_close {
            c.item
                .draw(canvas, c.x, c.y, 1 + usize::from(close_hover), 255);
        }
    }

    pub fn columns(&self) -> usize {
        self.cols.len()
    }

    fn max_top(&self, col: usize) -> usize {
        self.cols[col]
            .list
            .len()
            .saturating_sub(self.cols[col].lines)
    }

    fn stop_column(&mut self, ctx: &mut ScreenCtx, col: usize) {
        if let Some(row) = self.playing[col].take() {
            if let (Some(s), Some((_, voice))) = (ctx.sound.as_mut(), self.cols[col].list.get(row))
            {
                s.loop_voice_stop(Some(voice));
            }
        }
    }

    fn play_row(&mut self, ctx: &mut ScreenCtx, col: usize, row: usize) {
        let Some((_, voice)) = self.cols[col].list.get(row).cloned() else {
            return;
        };
        self.stop_column(ctx, col);
        self.playing[col] = Some(row);
        if let Some(s) = ctx.sound.as_mut() {
            s.loop_voice_start(&voice, 0, Some(self.cols[col].speaker));
        }
    }

    fn actor_slot(&self, col: usize) -> usize {
        self.cols[col].speaker.min(5)
    }

    fn volume_of(opts: &super::super::session::Options, col: Option<usize>, slot: usize) -> f32 {
        match col {
            Some(_) => opts.actor_bgv[slot],
            None => opts.bgv_volume,
        }
    }

    fn set_volume(&mut self, ctx: &mut ScreenCtx, col: Option<usize>, v: f32) {
        let v = v.clamp(0.0, 1.0);
        match col {
            Some(c) => {
                let slot = self.actor_slot(c);
                ctx.options.actor_bgv[slot] = v;
            }
            None => ctx.options.bgv_volume = v,
        }
        if let Some(s) = ctx.sound.as_mut() {
            push_volumes(ctx.options, s);
        }
    }

    fn control(&self, col: Option<usize>) -> &Control {
        match col {
            Some(c) => &self.cols[c].control,
            None => &self.global,
        }
    }

    fn row_bitmap(&self, ctx: &DrawCtx, col: usize, row: usize) -> Option<Bitmap> {
        let ui = ctx.ui?;
        if let Some(b) = self.texts.borrow().get(&(col, row)) {
            return Some(b.clone());
        }
        let c = &self.cols[col];
        let (label, _) = c.list.get(row)?;
        let size = (c.view.2, c.interval.1.max(1));
        let y = ((size.1 - ui.line_height()) / 2).max(0);
        let (b, _, _) = ui.text_block(label, size.0 * 4, size, (0, y), 0);
        self.texts.borrow_mut().insert((col, row), b.clone());
        Some(b)
    }

    /// Splits a hit id into the column (None for the global row) and part.
    fn split(id: u32) -> (Option<usize>, u32) {
        match id {
            GLOBAL..=0xff => (None, id),
            _ => (Some((id / 0x100) as usize - 1), id % 0x100),
        }
    }
}

impl Room for BgvRoom {
    fn hit(&self, x: i32, y: i32) -> Option<u32> {
        if let Some(p) = self.global.hit(x, y) {
            return Some(p);
        }
        for (c, col) in self.cols.iter().enumerate() {
            if let Some(p) = col.control.hit(x, y) {
                return Some(id(c, p));
            }
            if let Some(b) = &col.bar {
                if inside(
                    x,
                    y,
                    b.x,
                    b.y,
                    b.item.width,
                    col.lines as u32 * col.interval.1 as u32,
                ) {
                    return Some(id(c, 4));
                }
            }
            if let Some(r) = col.row_at(x, y) {
                if self.top[c] + r < col.list.len() {
                    return Some(id(c, 0x10 + r as u32));
                }
            }
        }
        None
    }

    fn click(&mut self, ctx: &mut ScreenCtx, hit: u32) {
        let (col, part) = Self::split(hit);
        match (part, col) {
            (0, None) => {
                for c in 0..self.cols.len() {
                    self.stop_column(ctx, c);
                }
                if let Some(s) = ctx.sound.as_mut() {
                    s.loop_voice_stop(None);
                }
            }
            (0, Some(c)) => self.stop_column(ctx, c),
            (1, c) => self.set_volume(ctx, c, 0.0),
            (2, c) => self.set_volume(ctx, c, 1.0),
            (4, Some(c)) => {
                // A click on the bar pages the list toward the pointer.
                let _ = c;
            }
            (p, Some(c)) if p >= 0x10 => {
                let row = self.top[c] + (p - 0x10) as usize;
                self.play_row(ctx, c, row);
            }
            _ => {}
        }
    }

    fn press(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) -> bool {
        let Some(h) = self.hit(x, y) else {
            return false;
        };
        let (col, part) = Self::split(h);
        if part != 3 {
            return false;
        }
        self.held = Some(col);
        if let Some(v) = self.control(col).value_at(x) {
            self.set_volume(ctx, col, v);
        }
        true
    }

    fn drag(&mut self, ctx: &mut ScreenCtx, x: i32, _y: i32) {
        if let Some(col) = self.held {
            if let Some(v) = self.control(col).value_at(x) {
                self.set_volume(ctx, col, v);
            }
        }
    }

    fn wheel(&mut self, _ctx: &mut ScreenCtx, x: i32, y: i32, delta: i32) {
        for c in 0..self.cols.len() {
            let col = &self.cols[c];
            let (vx, vy, vw, _) = col.view;
            let h = col.lines as i32 * col.interval.1;
            if x >= vx && x < vx + vw + 20 && y >= vy && y < vy + h {
                let max = self.max_top(c);
                let t = &mut self.top[c];
                *t = if delta > 0 {
                    t.saturating_sub(WHEEL_ROWS)
                } else {
                    (*t + WHEEL_ROWS).min(max)
                };
                return;
            }
        }
    }

    fn leave(&mut self, ctx: &mut ScreenCtx) {
        if self.playing.iter().any(Option::is_some) {
            for c in 0..self.cols.len() {
                self.stop_column(ctx, c);
            }
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>) {
        let o = ctx.options;
        let (hc, hp) = hover.map_or((None, u32::MAX), |h| {
            let (c, p) = Self::split(h);
            (Some(c), p)
        });
        let part_for = |col: Option<usize>| match hc {
            Some(c) if c == col => Some(hp),
            _ => None,
        };
        self.global
            .draw(canvas, part_for(None), Self::volume_of(o, None, 0));
        for (c, col) in self.cols.iter().enumerate() {
            col.control.draw(
                canvas,
                part_for(Some(c)),
                Self::volume_of(o, Some(c), self.actor_slot(c)),
            );
            let (vx, vy, vw, _) = col.view;
            for r in 0..col.lines {
                let row = self.top[c] + r;
                let Some(_) = col.list.get(row) else { break };
                let y = vy + r as i32 * col.interval.1;
                let mark = if self.playing[c] == Some(row) {
                    Some(70)
                } else if part_for(Some(c)) == Some(0x10 + r as u32) {
                    Some(40)
                } else {
                    None
                };
                if let Some(a) = mark {
                    fill(canvas, (vx, y, vw, col.interval.1), [255, 255, 255, a]);
                }
                if let Some(b) = self.row_bitmap(ctx, c, row) {
                    let part = Part {
                        x: 0,
                        y: 0,
                        width: b.w.max(0) as u32,
                        height: b.h.max(0) as u32,
                        rgba: b.rgba.clone(),
                        blend: BLEND_ALPHA,
                        opacity: 255,
                    };
                    blit_part(canvas, &part, vx, y, 255);
                }
            }
            if let Some(b) = &col.bar {
                // The bar and, drawn again over its part, the knob (as in
                // the backlog).
                b.item.draw(canvas, b.x, b.y, 0, 255);
                let len = b.item.height;
                let (start, klen) = super::backlog::knob(
                    self.top[c],
                    self.max_top(c),
                    col.lines,
                    col.list.len(),
                    len,
                );
                if let Some(f) = b.item.frame(0) {
                    let part = super::draw::crop_rows(f, start, start + klen);
                    blit_part(canvas, &part, b.x, b.y + start as i32, 255);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, strip_pic, vm_after, Rig};

    const LAYOUT: &str = r#"{
        control: {
            stop: { name:"st", max_state:3, pos:[0, 90] }
            volume: { name:"vol", max_state:1, pos:[40, 90], hit_region:[40, 90, 20, 5] }
        }
        characters: [
            {
                signature: "01"
                control: {
                    stop: { name:"st", max_state:3, pos:[0, 80] }
                    max: { name:"st", max_state:3, pos:[10, 80] }
                    volume: { name:"vol", max_state:1, pos:[20, 80], hit_region:[20, 80, 20, 5] }
                }
                view: { pos:[0, 0, 30, 10] interval:[0, 10] lines:3 }
                list: { "a":"v1" "b":"v2" "c":"v3" "d":"v4" "e":"v5" }
            }
            {
                signature: "02"
                control: { stop: { name:"st", max_state:3, pos:[100, 80] } }
                view: { pos:[100, 0, 30, 10] interval:[0, 10] lines:3 }
                list: { "x":"w1" }
            }
        ]
    }"#;

    fn rig() -> Rig {
        let mut r = Rig::new(
            vm_after(&[msg("x")], &[]),
            "[museum phase - bgv]\nlayout = bgv_layout\n",
            (200, 100),
        );
        r.assets.add_script("bgv_layout", LAYOUT);
        r.assets.add("st", strip_pic(8, 6, 3));
        r.assets.add("vol", strip_pic(20, 5, 1));
        r
    }

    #[test]
    fn rows_play_and_the_wheel_scrolls_the_column_under_the_pointer() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut room = BgvRoom::open(&mut ctx).unwrap();
        assert_eq!(room.columns(), 2);
        assert_eq!(room.hit(5, 15), Some(id(0, 0x11)));
        assert_eq!(room.hit(105, 5), Some(id(1, 0x10)));
        // The second column has one row only.
        assert_eq!(room.hit(105, 15), None);
        room.click(&mut ctx, id(0, 0x11));
        assert_eq!(room.playing, [Some(1), None]);
        room.wheel(&mut ctx, 5, 5, -1);
        assert_eq!(room.top, [2, 0]);
        // Scrolling stops at the end of the list.
        room.wheel(&mut ctx, 5, 5, -1);
        assert_eq!(room.top, [2, 0]);
        room.wheel(&mut ctx, 5, 5, 1);
        assert_eq!(room.top, [0, 0]);
        // Row 0 of the view is row `top` of the list.
        room.wheel(&mut ctx, 5, 5, -1);
        room.click(&mut ctx, id(0, 0x10));
        assert_eq!(room.playing[0], Some(2));
        // The column's stop button.
        room.click(&mut ctx, id(0, 0));
        assert_eq!(room.playing[0], None);
    }

    #[test]
    fn sliders_move_the_character_and_the_global_volume() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut room = BgvRoom::open(&mut ctx).unwrap();
        // The global slider (40..60) and the character's (20..40).
        assert!(room.press(&mut ctx, 50, 92));
        assert!((ctx.options.bgv_volume - 0.5).abs() < 1e-6);
        assert!(room.press(&mut ctx, 25, 82));
        assert!((ctx.options.actor_bgv[0] - 0.25).abs() < 1e-6);
        room.drag(&mut ctx, 100, 82);
        assert_eq!(ctx.options.actor_bgv[0], 1.0);
        // Max and min on the character's control.
        room.click(&mut ctx, id(0, 1));
        room.click(&mut ctx, id(0, 2));
        assert_eq!(ctx.options.actor_bgv[0], 1.0);
        assert!(!room.press(&mut ctx, 5, 5));
    }
}
