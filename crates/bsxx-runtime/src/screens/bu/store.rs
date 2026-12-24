//! The data store screen, and the arrangement as a data file holds it.

use super::super::bu_store::{self as files, Slot, StoreUi, COMMANDS, OUTPUT_SLOTS};
use super::super::cg::inside;
use super::{on, BuRoom, ScreenCtx, Sub};
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{load_picture, Picture};
use bsxx_format::budata::{BuCharacter, BuFreeMessage, BuStore};
use bsxx_format::layout::Value;

/// Ids: the slots, the places set for output, the two buttons and the
/// commands of the slot menu.
pub(super) const ID_SLOT0: u32 = 0x200;
pub(super) const ID_OUT0: u32 = 0x300;
pub(super) const ID_OUTPUT: u32 = 0x400;
pub(super) const ID_CLEAR: u32 = 0x401;
pub(super) const ID_CMD0: u32 = 0x410;

pub(super) struct Store {
    pub ui: StoreUi,
    /// The picture over a four panel output.
    pub komaban: Option<Picture>,
    /// Size of a slot thumbnail.
    pub thumb: (u32, u32),
    pub slots: Vec<Option<Slot>>,
    /// Slots set for the image output, in order.
    pub output: Vec<usize>,
    /// The slot whose menu is open.
    pub popup: Option<usize>,
    /// The screen the voice overlay goes back to.
    pub before_voice: Sub,
}

impl Store {
    pub fn load(ctx: &mut ScreenCtx, root: &Value) -> Store {
        let (w, h) = ctx.size;
        let komaban = root
            .get("data_store.komaban")
            .and_then(Value::as_str)
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        Store {
            ui: StoreUi::load(ctx, root),
            komaban,
            thumb: super::super::saveload::thumbnail_size(ctx.cfg, (w, h)),
            slots: Vec::new(),
            output: Vec::new(),
            popup: None,
            before_voice: Sub::Characters,
        }
    }
}

impl BuRoom {
    /// Entering the screen reads all files anew and empties the output list.
    pub(super) fn read_slots(&mut self, ctx: &mut ScreenCtx) {
        let s = &mut self.store;
        let dir = ctx.options.save_dir.clone();
        s.slots = files::read_all(dir.as_deref(), s.ui.thumb_pos.len(), s.thumb);
        s.popup = None;
        s.output.clear();
    }

    /// The arrangement as a data file holds it.
    pub(super) fn capture(&self, ctx: &ScreenCtx) -> BuStore {
        let dress = &ctx.options.dress;
        let scene = self.scene(ctx.ui, ctx.options.effects, ctx.options.window_color);
        let characters = self
            .place
            .order
            .iter()
            .map(|&k| {
                let c = &self.place.chars[k];
                let mut switches: Vec<u32> = c.sel.iter().map(|&v| v as u32).collect();
                switches[super::place::STAGE] = self.place.stage(dress, k) as u32;
                BuCharacter {
                    head: [c.number, c.flags, c.x.to_bits()],
                    switches,
                }
            })
            .collect();
        let free_messages = self
            .msg
            .free
            .iter()
            .filter(|m| !m.text.is_empty())
            .map(|m| {
                let b = m.text.bounds();
                let mut rect = [0; 16];
                for (d, v) in rect.chunks_exact_mut(4).zip([b.0, b.1, b.2, b.3]) {
                    d.copy_from_slice(&v.to_le_bytes());
                }
                BuFreeMessage {
                    head: [m.balloon, m.size as u32],
                    rect,
                    tail: [m.colour, m.edge],
                    text: m.text.to_file(),
                }
            })
            .collect();
        BuStore {
            thumbnail: super::super::saveload::make_thumbnail(&scene, self.store.thumb),
            backdrop: self.back.current,
            characters,
            window_word: self.msg.size as u32,
            window_text: [self.msg.name.to_file(), self.msg.body.to_file()],
            free_messages,
            option_flags: ctx.options.effects,
            dress_counters: dress.counters(),
            dress_stage: dress.stage_bytes(),
        }
    }

    /// Takes an arrangement over.
    pub(super) fn apply(&mut self, ctx: &mut ScreenCtx, data: &BuStore) {
        ctx.options.effects = data.option_flags;
        ctx.options.dress.set_counters(data.dress_counters);
        ctx.options.dress.apply_stage(&data.dress_stage);
        self.back.current = data.backdrop;
        let mut order = Vec::new();
        for c in &data.characters {
            let number = c.head[0];
            let Some(k) = self.place.chars.iter().position(|p| p.number == number) else {
                continue;
            };
            if order.contains(&k) {
                continue;
            }
            order.push(k);
            let p = &mut self.place.chars[k];
            p.flags = c.head[1] & super::place::HIDDEN;
            let x = f32::from_bits(c.head[2]);
            p.x = if x.is_finite() {
                x.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            for (d, &v) in p.sel.iter_mut().zip(&c.switches) {
                *d = v as usize;
            }
            // A value past the end of its row gives the first entry.
            for row in [
                super::place::POSE,
                super::place::VIEW,
                super::place::OUTFIT,
                super::place::UNDER,
                super::place::FACE,
            ] {
                if self.place.chars[k].sel[row] >= self.place.row_len(k, row) {
                    self.place.chars[k].sel[row] = 0;
                }
            }
        }
        for k in 0..self.place.chars.len() {
            if !order.contains(&k) {
                self.place.chars[k].flags = super::place::HIDDEN;
                order.push(k);
            }
        }
        self.place.order = order;
        self.place.selected = None;
        self.load_messages(data);
        self.refresh(ctx);
    }

    /// Keeps the arrangement in a slot (and in its file when the session has
    /// a save folder).
    fn store_into(&mut self, ctx: &mut ScreenCtx, i: usize) {
        let data = self.capture(ctx);
        if let Some(dir) = ctx.options.save_dir.clone() {
            if let Err(e) = files::write(&dir, i, &data) {
                ctx.report(format!(
                    "museum bu: cannot write {}: {e}",
                    files::file_name(i)
                ));
            }
        }
        let s = &mut self.store;
        if s.slots.len() <= i {
            s.slots.resize_with(i + 1, || None);
        }
        s.slots[i] = Some(Slot::new(data, s.thumb));
    }

    /// The slot menu of a slot: place and size.
    pub(super) fn popup_rect(&self, i: usize) -> (i32, i32, u32, u32) {
        let s = &self.store;
        let at = s.ui.thumb_pos.get(i).copied().unwrap_or((0, 0));
        let (w, h) =
            s.ui.menu_base
                .as_ref()
                .and_then(|b| b.first())
                .map_or((130, 62), |p| (p.width, p.height));
        let (x, y) = files::menu_place(at, s.thumb.1, (w, h), self.size);
        (x, y, w, h)
    }

    /// The command of the open slot menu under a point.
    pub(super) fn command_hit(&self, x: i32, y: i32) -> Option<u32> {
        let i = self.store.popup?;
        let (mx, top, _, _) = self.popup_rect(i);
        let cmd = self.store.ui.commands.first()?;
        (0..COMMANDS.min(self.store.ui.commands.len()))
            .find(|&k| {
                let y0 = top + k as i32 * cmd.height as i32;
                inside(x, y, mx, y0, cmd.width, cmd.height)
            })
            .map(|k| ID_CMD0 + k as u32)
    }

    pub(super) fn store_hit(&self, x: i32, y: i32) -> Option<u32> {
        let s = &self.store;
        for (id, b) in [(ID_OUTPUT, &s.ui.output), (ID_CLEAR, &s.ui.clear)] {
            if b.as_ref().is_some_and(|b| on(b, x, y)) {
                return Some(id);
            }
        }
        let (tw, th) = s.thumb;
        for (i, &(px, py)) in s.ui.slot_pos.iter().enumerate().take(s.output.len()) {
            if inside(x, y, px, py, tw, th) {
                return Some(ID_OUT0 + i as u32);
            }
        }
        s.ui.thumb_pos
            .iter()
            .position(|&(px, py)| inside(x, y, px, py, tw, th))
            .map(|i| ID_SLOT0 + i as u32)
    }

    pub(super) fn click_store(&mut self, ctx: &mut ScreenCtx, id: u32) {
        if let Some(slot) = self.store.popup.take() {
            // While the menu is open a click either picks a command or
            // closes it.
            match id.checked_sub(ID_CMD0) {
                Some(0) => self.store_into(ctx, slot),
                Some(1) => {
                    let data = self.store.slots.get(slot).and_then(|s| s.as_ref());
                    if let Some(d) = data.map(|s| s.data.clone()) {
                        self.apply(ctx, &d);
                    }
                }
                Some(2) if self.store.output.len() < OUTPUT_SLOTS => self.store.output.push(slot),
                _ => {}
            }
            return;
        }
        match id {
            ID_OUTPUT => self.write_image(ctx),
            ID_CLEAR => self.store.output.clear(),
            i if (ID_OUT0..ID_OUTPUT).contains(&i) => {
                let k = (i - ID_OUT0) as usize;
                if k < self.store.output.len() {
                    self.store.output.remove(k);
                }
            }
            i if (ID_SLOT0..ID_OUT0).contains(&i) => {
                let k = (i - ID_SLOT0) as usize;
                if self.store.slots.get(k).is_some_and(|s| s.is_some()) {
                    self.store.popup = Some(k);
                } else {
                    self.store_into(ctx, k);
                }
            }
            _ => {}
        }
    }

    pub(super) fn draw_store(&self, canvas: &mut Canvas, hover: Option<u32>) {
        let s = &self.store;
        if let Some(b) = &s.ui.base {
            blit(canvas, b, 0, 0, 255);
        }
        for (slot, &(x, y)) in s.slots.iter().zip(&s.ui.thumb_pos) {
            if let Some(slot) = slot {
                blit_part(canvas, &slot.thumb, x, y, 255);
            }
        }
        for (&i, &(x, y)) in s.output.iter().zip(&s.ui.slot_pos) {
            if let Some(Some(slot)) = s.slots.get(i) {
                blit_part(canvas, &slot.thumb, x, y, 255);
            }
        }
        for (id, b) in [(ID_OUTPUT, &s.ui.output), (ID_CLEAR, &s.ui.clear)] {
            if let Some(b) = b {
                b.item
                    .draw(canvas, b.x, b.y, 1 + usize::from(hover == Some(id)), 255);
            }
        }
        if let Some(i) = s.popup {
            let (x, y, _, _) = self.popup_rect(i);
            if let Some(b) = &s.ui.menu_base {
                blit(canvas, b, x, y, 255);
            }
            for (k, c) in s.ui.commands.iter().enumerate() {
                let on = hover == Some(ID_CMD0 + k as u32);
                let y = y + k as i32 * c.height as i32;
                c.draw(canvas, x, y, 1 + usize::from(on), 255);
            }
        }
    }
}
