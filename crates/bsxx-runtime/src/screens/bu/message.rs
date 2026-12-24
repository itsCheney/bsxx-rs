//! The message editing screen: the text of the message window and messages
//! placed freely on the scene, both typed by the player.

use super::super::button::Strip;
use super::super::cg::{inside, layout_strip, Placed};
use super::super::config::FX_CUTIN;
use super::super::draw::{blit_bitmap, fill};
use super::picker::Picker;
use super::text::{body_limits, cell, scale, Edit, Text};
use super::{on, strip, BuRoom, DrawCtx, Notice, ScreenCtx};
use crate::compose::{blit, Canvas};
use crate::picture::Picture;
use crate::windows::text::{prohibited_set, put_glyph, Bitmap};
use crate::windows::{DrawState, Windows};
use bsxx_format::budata::BuStore;
use bsxx_format::layout::Value;

/// Ids: the two sub-menu entries, the commands of the panel, the two text
/// places of the window, the empty scene and the free messages.
pub(super) const ID_SUB0: u32 = 0x10;
pub(super) const ID_COMMAND0: u32 = 0x20;
pub(super) const ID_NAME: u32 = 0x40;
pub(super) const ID_BODY: u32 = 0x41;
pub(super) const ID_EMPTY: u32 = 0x100;
pub(super) const ID_FREE0: u32 = 0x1000;

/// The commands of the panel, in the order of the ids.
const COMMANDS: [&str; 5] = ["fontsize", "fontcolor", "typesetting", "balloon", "delete"];
const SIZE: usize = 0;
const COLOUR: usize = 1;
const VERTICAL: usize = 2;
const BALLOON: usize = 3;
const DELETE: usize = 4;

/// Half a caret blink in ms.
const BLINK_MS: u64 = 500;

type Rect = (i32, i32, i32, i32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FreeMsg {
    /// 0 none, 1 rectangle, 2 ellipse.
    pub balloon: u32,
    pub size: i32,
    pub colour: u32,
    pub edge: u32,
    pub text: Text,
}

/// What the keys type into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Name,
    Body,
    Free,
}

pub(super) struct Messages {
    base: Option<Picture>,
    subs: Vec<Option<Placed<Strip>>>,
    commands: Vec<Option<Strip>>,
    name_rect: Rect,
    body_rect: Rect,
    prohibited: Vec<char>,
    /// Size index of the window body: -1, 0 or 1.
    pub size: i32,
    pub name: Text,
    pub body: Text,
    pub free: Vec<FreeMsg>,
    pub free_mode: bool,
    /// The free message worked on.
    pub current: Option<usize>,
    pub edit: Option<Target>,
    pub caret_since: u64,
    dragging: bool,
    pub picker: Picker,
}

/// The name and body places of the message window on the screen.
fn window_rects(ctx: &mut ScreenCtx) -> (Rect, Rect) {
    let Some(sec) = ctx.cfg.and_then(|c| c.section("message window")) else {
        return Default::default();
    };
    let ints = |key: &str| -> Vec<i32> {
        sec.int_list(key)
            .into_iter()
            .map(|v| v.unwrap_or(0) as i32)
            .collect()
    };
    let base = ints("base pos");
    let origin = if base.len() >= 2 {
        (base[0], base[1])
    } else {
        // Centred on the bottom edge.
        let (w, h) = ctx.size;
        sec.get("base window")
            .and_then(|n| crate::picture::load_picture(ctx.assets, n, w, h))
            .map_or((0, 0), |p| {
                ((w as i32 - p.width as i32) / 2, h as i32 - p.height as i32)
            })
    };
    let rect = |v: Vec<i32>| {
        let g = |i: usize| v.get(i).copied().unwrap_or(0);
        (origin.0 + g(0), origin.1 + g(1), g(2), g(3))
    };
    (rect(ints("name")), rect(ints("text")))
}

impl Messages {
    pub fn load(ctx: &mut ScreenCtx, root: &Value) -> Messages {
        let subs = root
            .get("edit_message.sub_menu")
            .and_then(Value::as_list)
            .map(|l| l.iter().map(|n| layout_strip(ctx, n)).collect())
            .unwrap_or_default();
        let commands = COMMANDS
            .iter()
            .map(|k| strip(ctx, root, &format!("edit_message.edit_command.{k}")))
            .collect();
        let (name_rect, body_rect) = window_rects(ctx);
        let prohibited = ctx
            .cfg
            .and_then(|c| c.get("default font", "prohibited"))
            .map(prohibited_set)
            .unwrap_or_default();
        Messages {
            base: super::picture(ctx, root, "edit_message.base"),
            subs,
            commands,
            name_rect,
            body_rect,
            prohibited,
            size: 0,
            name: Text::new(0, name_rect.0, name_rect.1),
            body: Text::new(0, body_rect.0, body_rect.1),
            free: Vec::new(),
            free_mode: false,
            current: None,
            edit: None,
            caret_since: 0,
            dragging: false,
            picker: Picker::load(ctx, root),
        }
    }
}

impl BuRoom {
    /// The text object the keys type into.
    fn editing(&mut self) -> Option<&mut Text> {
        let m = &mut self.msg;
        match m.edit? {
            Target::Name => Some(&mut m.name),
            Target::Body => Some(&mut m.body),
            Target::Free => m.free.get_mut(m.current?).map(|f| &mut f.text),
        }
    }

    fn edited(&self) -> Option<&Text> {
        let m = &self.msg;
        match m.edit? {
            Target::Name => Some(&m.name),
            Target::Body => Some(&m.body),
            Target::Free => m.free.get(m.current?).map(|f| &f.text),
        }
    }

    fn open_edit(&mut self, target: Target) {
        self.msg.edit = Some(target);
        self.msg.caret_since = self.now;
        if let Some(t) = self.editing() {
            (t.col, t.row) = (0, 0);
        }
    }

    pub(super) fn enter_message(&mut self) {
        self.msg.free_mode = false;
        self.open_edit(Target::Body);
    }

    /// Removes the messages without text; `keep` moves along.
    fn remove_empty(&mut self, keep: Option<usize>) -> Option<usize> {
        let mut kept = None;
        let mut n = 0;
        let mut i = 0;
        self.msg.free.retain(|m| {
            let stays = !m.text.is_empty();
            if stays {
                if keep == Some(i) {
                    kept = Some(n);
                }
                n += 1;
            }
            i += 1;
            stays
        });
        kept
    }

    /// Ends the text entry, as on any change of screen.
    pub(super) fn msg_close(&mut self) {
        self.msg.edit = None;
        self.msg.current = None;
        self.msg.dragging = false;
        self.msg.picker.close();
        self.remove_empty(None);
    }

    pub(super) fn load_messages(&mut self, data: &BuStore) {
        self.msg_close();
        let m = &mut self.msg;
        m.size = (data.window_word as i32).clamp(-1, 1);
        let [name, body] = &data.window_text;
        m.name = Text::from_file(name);
        m.body = Text::from_file(body);
        // A file without window texts leaves the places as they are.
        for (t, rect, size) in [
            (&mut m.name, m.name_rect, 0),
            (&mut m.body, m.body_rect, m.size),
        ] {
            if t.cw <= 0 {
                (t.cw, t.lh, t.x, t.y) = (cell(size), cell(size), rect.0, rect.1);
            }
        }
        m.free = data
            .free_messages
            .iter()
            .map(|f| FreeMsg {
                balloon: f.head[0] % 3,
                size: (f.head[1] as i32).clamp(-1, 1),
                colour: f.tail[0],
                edge: f.tail[1],
                text: Text::from_file(&f.text),
            })
            .collect();
    }

    /// Fits the window texts to their places.
    fn lay_out(&mut self) {
        let m = &mut self.msg;
        match m.edit {
            Some(Target::Name) => m.name.cut_name(),
            Some(Target::Body) => {
                let (limit, lines) = body_limits(m.size);
                m.body.wrap(limit, lines, &m.prohibited);
            }
            _ => {}
        }
        m.caret_since = self.now;
    }

    pub(super) fn message_text(&mut self, ctx: &mut ScreenCtx, s: &str) {
        self.now = ctx.now_ms;
        if self.hidden || self.picker_open() {
            return;
        }
        if let Some(t) = self.editing() {
            t.insert(s);
            self.lay_out();
        }
    }

    pub(super) fn message_key(&mut self, ctx: &mut ScreenCtx, key: super::KeyCode) -> bool {
        use super::KeyCode as K;
        self.now = ctx.now_ms;
        let e = match key {
            K::Enter => Edit::Enter,
            K::Left => Edit::Left,
            K::Right => Edit::Right,
            K::Up => Edit::Up,
            K::Down => Edit::Down,
            K::Other(0x08) => Edit::Backspace,
            K::Other(0x2e) => Edit::Delete,
            _ => return false,
        };
        if self.hidden || self.picker_open() {
            return true;
        }
        if let Some(t) = self.editing() {
            t.edit(e);
            self.lay_out();
        }
        true
    }

    pub(super) fn picker_open(&self) -> bool {
        self.msg.picker.at.is_some()
    }

    pub(super) fn picker_hit(&self, x: i32, y: i32) -> Option<u32> {
        self.msg.picker.hit(x, y)
    }

    /// The panel's buttons with their places, when it is shown.
    fn panel(&self) -> Vec<(usize, i32, i32)> {
        let m = &self.msg;
        if self.picker_open() {
            return Vec::new();
        }
        let (list, at): (&[usize], (i32, i32)) = if !m.free_mode {
            if m.edit.is_none() {
                return Vec::new();
            }
            (&[SIZE, DELETE], (m.name_rect.0, m.name_rect.1))
        } else {
            let Some(f) = m.current.and_then(|i| m.free.get(i)) else {
                return Vec::new();
            };
            (
                &[SIZE, COLOUR, VERTICAL, BALLOON, DELETE],
                (f.text.x, f.text.y),
            )
        };
        let buttons: Vec<(usize, &Strip)> = list
            .iter()
            .filter_map(|&i| Some((i, m.commands.get(i)?.as_ref()?)))
            .collect();
        let Some((_, first)) = buttons.first() else {
            return Vec::new();
        };
        let (step, h) = (first.width as i32, first.height as i32);
        let width = step * buttons.len() as i32;
        let screen = self.size.0 as i32;
        let mut x = at.0.max(0);
        if x + width > screen {
            x = screen - width - 1;
        }
        let y = (at.1 - h).max(0);
        buttons
            .iter()
            .enumerate()
            .map(|(k, &(i, _))| (i, x + k as i32 * step, y))
            .collect()
    }

    pub(super) fn message_hit(&self, x: i32, y: i32) -> Option<u32> {
        let m = &self.msg;
        if let Some(i) = m.subs.iter().position(|s| {
            s.as_ref()
                .is_some_and(|s| on(s, x, y) && s.item.pixel(0, x - s.x, y - s.y)[3] > 0)
        }) {
            return Some(ID_SUB0 + i as u32);
        }
        for (i, px, py) in self.panel() {
            let s = m.commands[i].as_ref()?;
            if inside(x, y, px, py, s.width, s.height) {
                return Some(ID_COMMAND0 + i as u32);
            }
        }
        let within = |r: Rect| inside(x, y, r.0, r.1, r.2.max(0) as u32, r.3.max(0) as u32);
        if m.free_mode {
            // A later message is over an earlier one.
            let at = m.free.iter().rposition(|f| within(f.text.bounds()));
            Some(at.map_or(ID_EMPTY, |i| ID_FREE0 + i as u32))
        } else if within(m.name_rect) {
            Some(ID_NAME)
        } else if within(m.body_rect) {
            Some(ID_BODY)
        } else {
            None
        }
    }

    pub(super) fn click_message(&mut self, ctx: &mut ScreenCtx, id: u32) {
        self.now = ctx.now_ms;
        if self.picker_open() {
            return self.click_picker(id);
        }
        match id {
            i if i == ID_SUB0 => {
                self.msg_close();
                self.msg.free_mode = false;
                self.open_edit(Target::Body);
            }
            i if i == ID_SUB0 + 1 => {
                self.msg_close();
                self.msg.free_mode = true;
                self.show_notice(Notice::Free, Some(ID_SUB0 + 1));
            }
            i if (ID_COMMAND0..ID_COMMAND0 + 5).contains(&i) => {
                self.command((i - ID_COMMAND0) as usize)
            }
            ID_NAME => self.open_edit(Target::Name),
            ID_BODY => self.open_edit(Target::Body),
            ID_EMPTY => {
                self.remove_empty(None);
                let (x, y) = self.mouse;
                // White text with a black edge.
                self.msg.free.push(FreeMsg {
                    balloon: 0,
                    size: 0,
                    colour: 0xffff_ffff,
                    edge: 0xff00_0000,
                    text: Text::new(0, x, y),
                });
                self.msg.current = Some(self.msg.free.len() - 1);
                self.open_edit(Target::Free);
            }
            i if i >= ID_FREE0 => {
                let at = (i - ID_FREE0) as usize;
                if self.msg.current == Some(at) {
                    self.msg.dragging = true;
                } else if at < self.msg.free.len() {
                    self.msg.current = self.remove_empty(Some(at));
                    self.open_edit(Target::Free);
                }
            }
            _ => {}
        }
    }

    fn command(&mut self, command: usize) {
        if !self.msg.free_mode {
            let m = &mut self.msg;
            match command {
                SIZE => {
                    m.size = if m.size >= 1 { -1 } else { m.size + 1 };
                    (m.body.cw, m.body.lh) = (cell(m.size), cell(m.size));
                    let (limit, lines) = body_limits(m.size);
                    m.body.wrap(limit, lines, &m.prohibited);
                }
                DELETE => {
                    for t in [&mut m.name, &mut m.body] {
                        t.lines.clear();
                        (t.col, t.row) = (0, 0);
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(at) = self.msg.current else { return };
        let Some(f) = self.msg.free.get_mut(at) else {
            return;
        };
        match command {
            SIZE => {
                f.size = if f.size >= 1 { -1 } else { f.size + 1 };
                (f.text.cw, f.text.lh) = (cell(f.size), cell(f.size));
            }
            COLOUR => {
                let t = &f.text;
                let (x, y) = if t.vertical {
                    (t.x + t.cw, t.y)
                } else {
                    (t.x, t.y + t.lh)
                };
                let size = self.size;
                self.msg.picker.open(x, y, size);
            }
            VERTICAL => f.text.vertical = !f.text.vertical,
            BALLOON => f.balloon = (f.balloon + 1) % 3,
            DELETE => {
                self.msg.free.remove(at);
                (self.msg.current, self.msg.edit) = (None, None);
            }
            _ => {}
        }
    }

    /// The pointer moved by (dx, dy).
    pub(super) fn drag_message(&mut self, dx: i32, dy: i32) {
        if self.msg.picker.drag.is_some() {
            return self.drag_picker();
        }
        if !self.msg.dragging {
            return;
        }
        if let Some(f) = self.msg.current.and_then(|i| self.msg.free.get_mut(i)) {
            f.text.x += dx;
            f.text.y += dy;
        }
    }

    pub(super) fn release_message(&mut self) {
        self.msg.dragging = false;
        self.msg.picker.drag = None;
    }

    /// The cell of the caret, inside the screen.
    pub(super) fn caret(&self) -> Option<Rect> {
        if self.picker_open() {
            return None;
        }
        let t = self.edited()?;
        let (x, y) = t.cell_at(t.col, t.row);
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x + t.cw + 1).min(w), (y + t.lh + 1).min(h));
        (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
    }

    /// Whether the message window is part of the scene.
    pub(super) fn window_shown(&self) -> bool {
        let m = &self.msg;
        (self.sub == super::Sub::Message && !m.free_mode)
            || !m.name.is_empty()
            || !m.body.is_empty()
    }

    /// The message window with the typed texts, drawn by the game's windows.
    pub(super) fn paint_window(
        &self,
        canvas: &mut Canvas,
        ui: Option<&Windows>,
        effects: u32,
        colour: [u8; 4],
    ) {
        let Some(ui) = ui else { return };
        let join = |t: &Text| {
            let lines: Vec<String> = t.lines.iter().map(|l| l.iter().collect()).collect();
            lines.join("\\n")
        };
        let prefix = match self.msg.size {
            s if s < 0 => "\\s",
            0 => "",
            _ => "\\b",
        };
        let body = format!("{prefix}{}", join(&self.msg.body));
        let buttons = vec![0; ui.buttons().len()];
        let st = DrawState {
            now_ms: 0,
            waiting_click: false,
            selecting: false,
            auto: false,
            shown: [true, true, false, false],
            buttons: &buttons,
            lamps: [0, u8::from(effects & FX_CUTIN != 0)],
            hold: [false; 4],
            counters: &[],
            day: None,
            time: None,
            window_color: colour,
        };
        ui.draw_typed(canvas, &join(&self.msg.name), &body, &st);
    }

    /// The free messages: all balloons, then all texts.
    pub(super) fn paint_free(&self, canvas: &mut Canvas, ui: Option<&Windows>) {
        for f in self.msg.free.iter().filter(|f| !f.text.is_empty()) {
            let b = f.text.bounds();
            paint_balloon(canvas, f.balloon, (b.0 - 8, b.1 - 8, b.2 + 16, b.3 + 16));
        }
        let Some(ui) = ui else { return };
        for f in self.msg.free.iter().filter(|f| !f.text.is_empty()) {
            paint_text(canvas, ui, f);
        }
    }

    pub(super) fn draw_message_edit(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>) {
        let m = &self.msg;
        if let Some(b) = &m.base {
            blit(canvas, b, 0, 0, 255);
        }
        let caret = self.caret();
        if let Some((x, y, w, h)) = caret {
            if (ctx.now_ms.saturating_sub(m.caret_since) / BLINK_MS) & 1 == 0 {
                invert(canvas, (x, y, w, h));
            }
        }
        if !m.free_mode {
            outline(canvas, m.name_rect, [255, 0, 0]);
            outline(canvas, m.body_rect, [255, 255, 0]);
        } else if let Some(f) = hover
            .and_then(|h| h.checked_sub(ID_FREE0))
            .and_then(|i| m.free.get(i as usize))
        {
            outline(canvas, f.text.bounds(), [0, 255, 0]);
        }
        for (i, s) in m.subs.iter().enumerate() {
            let Some(s) = s else { continue };
            let frame = if m.free_mode == (i == 1) {
                3
            } else {
                1 + usize::from(hover == Some(ID_SUB0 + i as u32))
            };
            s.item.draw(canvas, s.x, s.y, frame, 255);
        }
        for (i, x, y) in self.panel() {
            if let Some(s) = &m.commands[i] {
                let f = 1 + usize::from(hover == Some(ID_COMMAND0 + i as u32));
                s.draw(canvas, x, y, f, 255);
            }
        }
        self.draw_picker(canvas, hover);
    }
}

/// Inverts the colours of a rectangle.
fn invert(canvas: &mut Canvas, (x, y, w, h): Rect) {
    for row in y.max(0)..(y + h).min(canvas.height as i32) {
        for col in x.max(0)..(x + w).min(canvas.width as i32) {
            let o = (row as usize * canvas.width as usize + col as usize) * 4;
            for c in &mut canvas.rgba[o..o + 3] {
                *c = !*c;
            }
        }
    }
}

/// A frame one pixel wide through the corners of a rectangle.
fn outline(canvas: &mut Canvas, (x, y, w, h): Rect, c: [u8; 3]) {
    if w <= 0 || h <= 0 {
        return;
    }
    let c = [c[0], c[1], c[2], 255];
    fill(canvas, (x, y, w + 1, 1), c);
    fill(canvas, (x, y + h, w + 1, 1), c);
    fill(canvas, (x, y, 1, h + 1), c);
    fill(canvas, (x + w, y, 1, h + 1), c);
}

/// A white balloon on the box `p`: 1 a rounded rectangle, 2 an ellipse
/// around it.
fn paint_balloon(canvas: &mut Canvas, kind: u32, p: Rect) {
    const RADIUS: i32 = 8;
    let (x, y, w, h) = p;
    match kind {
        1 => {
            for row in 0..h {
                let d = (RADIUS - row).max(row - (h - 1 - RADIUS)).max(0);
                let inset = RADIUS - (f64::from(RADIUS * RADIUS - d * d)).sqrt().round() as i32;
                fill(canvas, (x + inset, y + row, w - 2 * inset, 1), [255; 4]);
            }
        }
        2 => {
            let (cx, cy) = (x + w / 2, y + h / 2);
            let (rx, ry) = radii(w, h);
            for dy in -ry..=ry {
                let t = 1.0 - f64::from(dy * dy) / f64::from(ry * ry).max(1.0);
                let half = (f64::from(rx) * t.max(0.0).sqrt()).round() as i32;
                fill(canvas, (cx - half, cy + dy, 2 * half + 1, 1), [255; 4]);
            }
        }
        _ => {}
    }
}

/// The radii of the ellipse around a box of `w` x `h` (Read).
fn radii(w: i32, h: i32) -> (i32, i32) {
    let (fw, fh) = (f64::from(w), f64::from(h));
    // The radii for a box that is longer along `long`.
    let pair = |long: f64, short: f64| {
        let half = short / 2.0;
        let s = (long * long + half * half).sqrt() + half;
        let along = ((s - long) / 2.0 + long / 2.0).floor();
        let across = ((s / 2.0).powi(2) - (long / 2.0).powi(2)).sqrt().floor();
        (along as i32, across as i32)
    };
    if h / 2 < w / 2 {
        pair(fw, fh)
    } else if h / 2 > w / 2 {
        let (ry, rx) = pair(fh, fw);
        (rx, ry)
    } else {
        let r = (2.0 * (fh / 2.0).powi(2)).sqrt().floor() as i32;
        (r, r)
    }
}

/// The text of a free message with its one pixel edge, glyph by glyph on the
/// fixed grid. In vertical writing the glyphs stay upright.
fn paint_text(canvas: &mut Canvas, ui: &Windows, m: &FreeMsg) {
    let fonts = ui.fonts();
    let font = &ui.cfg.font;
    let px = crate::windows::text::pixel_size(font.size);
    let face = fonts.face_for(m.text.lines.iter().flatten().copied());
    let (bx, by, bw, bh) = m.text.bounds();
    let pad = m.text.cw;
    let mut bmp = Bitmap::new(bw + 2 * pad, bh + 2 * pad);
    for (row, line) in m.text.lines.iter().enumerate() {
        for (col, &ch) in line.iter().enumerate() {
            let (x, y) = m.text.cell_at(col, row);
            if let Some(g) = fonts.glyph_weight(face, ch, px, scale(m.size), font.weight) {
                let (x, y) = (x - bx + pad + g.dx, y - by + pad + g.dy);
                put_glyph(&mut bmp, &g, x, y, [255; 3], true, 0);
            }
        }
    }
    // The red channel now tells the glyph from its edge.
    for p in bmp.rgba.chunks_exact_mut(4) {
        let t = u32::from(p[0]);
        let mix = |shift: u32| {
            let (a, b) = (m.edge >> shift & 0xff, m.colour >> shift & 0xff);
            ((a * (255 - t) + b * t) / 255) as u8
        };
        let alpha = (u32::from(p[3]) * u32::from(mix(24)) / 255) as u8;
        p.copy_from_slice(&[mix(16), mix(8), mix(0), alpha]);
    }
    blit_bitmap(canvas, &bmp, bx - pad, by - pad);
}
