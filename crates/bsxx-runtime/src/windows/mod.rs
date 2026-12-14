//! The windows drawn over the scene: message window with name, text, face
//! and click-wait glyph, the select window, and the game, information and
//! extra windows.
//!
//! Windows are not part of the composed scene. They are drawn at the moment a
//! picture of the screen is asked for, in the order message, game, information,
//! extra (Guess: the order of their numbers), then the select window.

pub mod cfg;
pub mod text;

use crate::compose::{blit_part, Canvas};
use crate::picture::{load_picture, Assets, Part, Picture, BLEND_ALPHA};
use cfg::{IconCfg, PlainWindowCfg, WindowsCfg};
use std::collections::HashMap;
use std::rc::Rc;
use text::{Bitmap, Fonts, Layout, Style};

/// What the session tells the windows when it draws them.
#[derive(Debug, Clone, Copy)]
pub struct DrawState {
    pub now_ms: u64,
    /// The engine waits for a click on a message.
    pub waiting_click: bool,
    /// The engine waits for a choice.
    pub selecting: bool,
    pub auto: bool,
    /// Which of the four windows are on: message, game, info, extra.
    pub shown: [bool; 4],
}

struct Message {
    name: Layout,
    text: Layout,
    revealed: usize,
    last_tick: u64,
    /// When the last glyph was shown.
    done_ms: Option<u64>,
}

struct Select {
    items: Vec<Layout>,
    design: usize,
}

/// Window state and settings.
pub struct Windows {
    pub cfg: WindowsCfg,
    fonts: Fonts,
    pics: HashMap<String, Rc<Picture>>,
    screen: (i32, i32),
    style: Style,
    text_ready: bool,
    message: Option<Message>,
    select: Option<Select>,
}

fn crop(part: &Part, x: i32, y: i32, w: i32, h: i32) -> Part {
    let mut rgba = vec![0u8; w.max(0) as usize * h.max(0) as usize * 4];
    for j in 0..h.max(0) {
        for i in 0..w.max(0) {
            let (sx, sy) = (x + i, y + j);
            if (0..part.width as i32).contains(&sx) && (0..part.height as i32).contains(&sy) {
                let s = ((sy as usize * part.width as usize) + sx as usize) * 4;
                let d = ((j as usize * w as usize) + i as usize) * 4;
                rgba[d..d + 4].copy_from_slice(&part.rgba[s..s + 4]);
            }
        }
    }
    Part {
        x: 0,
        y: 0,
        width: w.max(0) as u32,
        height: h.max(0) as u32,
        rgba,
        blend: part.blend,
        opacity: part.opacity,
    }
}

fn blit_bitmap(canvas: &mut Canvas, b: &Bitmap, x: i32, y: i32) {
    let part = Part {
        x: 0,
        y: 0,
        width: b.w as u32,
        height: b.h as u32,
        rgba: b.rgba.clone(),
        blend: BLEND_ALPHA,
        opacity: 255,
    };
    blit_part(canvas, &part, x, y, 255);
}

fn rgb(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

impl Windows {
    /// The fonts of the text drawing, for screens that draw text.
    pub fn fonts(&self) -> &text::Fonts {
        &self.fonts
    }

    /// Reads the settings and loads what the windows draw with. Returns the
    /// windows and notes for the caller to report. `None` when the game has
    /// no `bsxx.cfg`.
    pub fn load(
        assets: &mut dyn Assets,
        screen: (u32, u32),
        main_font: Option<Vec<u8>>,
    ) -> Option<(Windows, Vec<String>)> {
        let bytes = assets.file("bsxx.cfg")?;
        let cfg = cfg::load(&bytes);
        let mut notes = Vec::new();
        let f = &cfg.font;
        let text_ready = f.size > 0
            && f.width > 0
            && f.height > 0
            && f.line_length > 0
            && !f.eudcfontface.is_empty();
        if !text_ready {
            notes.push("font settings incomplete: no text is drawn".to_string());
        }
        let eudc = assets.file(&f.eudcfontface);
        if !f.eudcfontface.is_empty() && eudc.is_none() {
            notes.push(format!("font file {:?} not found", f.eudcfontface));
        }
        if main_font.is_none() {
            notes.push(format!(
                "font face {:?} is not available: only the game's own font file draws",
                f.fontface
            ));
        }
        let style = Style {
            width: f.width,
            height: f.height,
            line_length: f.line_length,
            prohibited: text::prohibited_set(&f.prohibited),
        };
        let mut w = Windows {
            fonts: Fonts::new(main_font, eudc),
            pics: HashMap::new(),
            screen: (screen.0 as i32, screen.1 as i32),
            style,
            text_ready,
            message: None,
            select: None,
            cfg,
        };
        let mut names: Vec<String> = Vec::new();
        {
            let c = &w.cfg;
            names.push(c.message.base_window.clone());
            names.extend(c.message.unagashi_icon.clone());
            names.push(c.game.base.clone());
            for i in [&c.game.autoex, &c.game.cut_in, &c.game.hold, &c.info.hold]
                .into_iter()
                .chain([&c.extra.hold])
                .flatten()
            {
                names.push(i.name.clone());
            }
            names.push(c.info.base.clone());
            names.push(c.extra.base.clone());
            for d in c.select.designs.iter().flatten() {
                names.push(d.item.clone());
                names.push(format!("{}_hit", d.item));
                if d.header_footer {
                    names.push(format!("{}_head", d.item));
                    names.push(format!("{}_foot", d.item));
                }
                names.extend(d.icon_name.clone());
            }
        }
        names.retain(|n| !n.is_empty());
        names.sort();
        names.dedup();
        for n in names {
            match load_picture(assets, &n, screen.0, screen.1) {
                Some(p) => {
                    w.pics.insert(n, Rc::new(p));
                }
                None => notes.push(format!("window picture not found: {n:?}")),
            }
        }
        Some((w, notes))
    }

    fn pic(&self, name: &str) -> Option<&Rc<Picture>> {
        self.pics.get(name)
    }

    fn px(&self) -> i32 {
        text::pixel_size(self.cfg.font.size)
    }

    // ---- message text ----

    /// A new message. Text is shown from the start (one glyph at a time)
    /// unless `speed_factor` is 0 or skipping, which shows all at once.
    /// Returns notes to report.
    pub fn set_message(
        &mut self,
        name: Option<&str>,
        text_str: &str,
        now_ms: u64,
        speed_factor: f32,
        skip: bool,
    ) -> Vec<String> {
        let text = text::layout(text_str, &self.style, [255; 3]);
        let name = text::layout(name.unwrap_or(""), &self.style, [255; 3]);
        let mut notes = text.reports.clone();
        for r in &name.reports {
            if !notes.contains(r) {
                notes.push(r.clone());
            }
        }
        let mut m = Message {
            name,
            text,
            revealed: 0,
            last_tick: now_ms,
            done_ms: None,
        };
        if skip || speed_factor <= 0.0 || m.text.glyphs.is_empty() {
            m.revealed = m.text.glyphs.len();
            m.done_ms = Some(now_ms);
        }
        self.message = Some(m);
        notes
    }

    /// The message window was switched off: its content goes.
    pub fn clear_message(&mut self) {
        self.message = None;
    }

    /// Whether glyphs are still to be revealed.
    pub fn revealing(&self) -> bool {
        self.message
            .as_ref()
            .is_some_and(|m| m.revealed < m.text.glyphs.len())
    }

    fn interval(&self, factor: f32) -> u64 {
        (self.cfg.message.speed as f32 * factor).max(0.0) as u64
    }

    /// One frame of the reveal: at most one glyph, once the time since the
    /// last one is at least `(int)(speed * factor)` ms.
    pub fn step(&mut self, now_ms: u64, factor: f32, skip: bool) {
        let interval = self.interval(factor);
        let Some(m) = &mut self.message else {
            return;
        };
        let total = m.text.glyphs.len();
        if m.revealed >= total {
            return;
        }
        if skip || factor <= 0.0 {
            m.revealed = total;
        } else if now_ms.saturating_sub(m.last_tick) >= interval {
            m.revealed += 1;
            m.last_tick = now_ms;
        }
        if m.revealed >= total {
            m.done_ms = Some(now_ms);
        }
    }

    /// The time the next glyph may appear, while revealing.
    pub fn next_reveal_ms(&self, factor: f32) -> Option<u64> {
        let m = self.message.as_ref()?;
        (m.revealed < m.text.glyphs.len()).then(|| m.last_tick + self.interval(factor))
    }

    /// Shows all the text now (a click during the reveal).
    pub fn flush(&mut self, now_ms: u64) {
        if let Some(m) = &mut self.message {
            m.revealed = m.text.glyphs.len();
            m.done_ms.get_or_insert(now_ms);
        }
    }

    /// When all text was shown.
    pub fn revealed_at(&self) -> Option<u64> {
        self.message.as_ref().and_then(|m| m.done_ms)
    }

    // ---- select ----

    /// The design number for the first choice's kind field.
    pub fn design_for(&self, kind: i32) -> usize {
        let k = match kind {
            -2 => self.cfg.select.auto_type,
            0..=9 => kind,
            i32::MIN..=-101 => -100 - kind,
            _ => 0,
        };
        if (0..10).contains(&k) {
            k as usize
        } else {
            0
        }
    }

    /// Shows the choices (texts in order).
    pub fn set_select(&mut self, kind: i32, items: &[String]) -> Vec<String> {
        let design = self.design_for(kind);
        let mut notes = Vec::new();
        let items = items
            .iter()
            .map(|t| {
                let l = text::layout(t, &self.style, [255; 3]);
                notes.extend(l.reports.iter().cloned());
                l
            })
            .collect();
        self.select = Some(Select { items, design });
        notes
    }

    pub fn clear_select(&mut self) {
        self.select = None;
    }

    // ---- drawing ----

    fn text_bitmap(&self, l: &Layout, w: i32, h: i32, origin: (i32, i32), n: usize) -> Bitmap {
        let mut b = Bitmap::new(w, h);
        if self.text_ready {
            let f = &self.cfg.font;
            let n = n.min(l.glyphs.len());
            text::draw_glyphs(
                &mut b,
                &self.fonts,
                &l.glyphs[..n],
                origin,
                self.px(),
                f.edge,
                f.shadow,
            );
        }
        b
    }

    /// Text for the screens that draw message-style text of their own (the
    /// backlog): lays `text` out with the game's font, wrapped at `wrap_px`
    /// pixels, and draws all of it into a bitmap of `w` x `h` starting at
    /// `origin`. `tint` multiplies the colour when it is not 0 (the same
    /// rule as the speaker name). Returns the bitmap, how many lines the
    /// text took and the notes to report. The bitmap is empty when the
    /// game's text settings are incomplete.
    pub fn text_block(
        &self,
        text: &str,
        wrap_px: i32,
        (w, h): (i32, i32),
        origin: (i32, i32),
        tint: u32,
    ) -> (Bitmap, i32, Vec<String>) {
        let mut style = self.style.clone();
        if style.width > 0 {
            style.line_length = (wrap_px / style.width).max(1);
        }
        let l = text::layout(text, &style, [255; 3]);
        let lines = l
            .glyphs
            .iter()
            .map(|g| g.y / style.height.max(1))
            .max()
            .map_or(0, |m| m + 1);
        let mut b = self.text_bitmap(&l, w, h, origin, l.glyphs.len());
        if tint & 0xFFFFFF != 0 {
            b.tint(rgb(tint));
        }
        (b, lines, l.reports)
    }

    /// Line pitch of the game's text in pixels.
    pub fn line_height(&self) -> i32 {
        self.style.height
    }

    /// Where a window picture sits: its own position, or centred and resting
    /// on the bottom edge.
    fn base_pos(&self, pos: Option<(i32, i32)>, pic: &Picture) -> (i32, i32) {
        pos.unwrap_or((
            (self.screen.0 - pic.width as i32) / 2,
            self.screen.1 - pic.height as i32,
        ))
    }

    /// One frame of a strip of `frames` pictures stacked vertically.
    fn draw_strip(&self, canvas: &mut Canvas, name: &str, frames: i32, k: i32, x: i32, y: i32) {
        let Some(p) = self.pic(name) else { return };
        let Some(part) = p.first() else { return };
        let fh = part.height as i32 / frames.max(1);
        let k = k.clamp(0, frames.max(1) - 1);
        blit_part(
            canvas,
            &crop(part, 0, k * fh, part.width as i32, fh),
            x,
            y,
            255,
        );
    }

    fn draw_message(&self, canvas: &mut Canvas, st: &DrawState) {
        let c = &self.cfg.message;
        let Some(base) = self.pic(&c.base_window) else {
            return;
        };
        let (bx, by) = self.base_pos(c.base_pos, base);
        crate::compose::blit(canvas, base, bx, by, 255);
        let Some(m) = &self.message else { return };
        // Face: Unknown where the face name comes from, so none is drawn.
        let (tw, th) = (base.width as i32, base.height as i32);
        let t = self.text_bitmap(&m.text, tw, th, (c.text.x, c.text.y), m.revealed);
        blit_bitmap(canvas, &t, bx, by);
        if !m.name.glyphs.is_empty() {
            let mut n = self.text_bitmap(&m.name, c.name.w, c.name.h, (0, 0), m.name.glyphs.len());
            // Guess: the tint multiplies the colour and keeps the alpha; a
            // colour of 0 means no tint.
            if c.name_color & 0xFFFFFF != 0 {
                n.tint(rgb(c.name_color));
            }
            blit_bitmap(canvas, &n, bx + c.name.x, by + c.name.y);
        }
        if st.waiting_click && !st.auto && m.revealed >= m.text.glyphs.len() {
            self.draw_unagashi(canvas, st, (bx, by), m.done_ms.unwrap_or(0));
        }
    }

    fn draw_unagashi(&self, canvas: &mut Canvas, st: &DrawState, base: (i32, i32), since: u64) {
        let c = &self.cfg.message;
        let Some(p) = c.unagashi_icon.as_ref().and_then(|n| self.pic(n)) else {
            return;
        };
        let Some(part) = p.first() else { return };
        let info = c.unagashi_info.unwrap_or(cfg::StripCfg {
            frame_w: 0,
            frame_h: 0,
            columns: 1,
            count: 1,
        });
        let (cols, count) = (info.columns.max(1), info.count.max(1));
        // A single number in the settings means frames stacked vertically at
        // the full width.
        let fw = if info.frame_w > 0 {
            info.frame_w
        } else {
            part.width as i32
        };
        let fh = if info.frame_h > 0 {
            info.frame_h
        } else {
            part.height as i32 / count
        };
        let step = c.unagashi_speed.max(1) as u64;
        let k = ((st.now_ms.saturating_sub(since) / step) % count as u64) as i32;
        let frame = crop(part, (k % cols) * fw, (k / cols) * fh, fw, fh);
        blit_part(
            canvas,
            &frame,
            base.0 + c.unagashi_pos.0,
            base.1 + c.unagashi_pos.1,
            255,
        );
    }

    fn draw_icon(&self, canvas: &mut Canvas, icon: &Option<IconCfg>, k: i32) {
        if let Some(i) = icon {
            self.draw_strip(canvas, &i.name, 2, k, i.pos.0, i.pos.1);
        }
    }

    fn draw_plain(&self, canvas: &mut Canvas, c: &PlainWindowCfg) {
        if let Some(p) = self.pic(&c.base) {
            let (x, y) = self.base_pos(c.base_pos, p);
            crate::compose::blit(canvas, p, x, y, 255);
        }
        self.draw_icon(canvas, &c.hold, 0);
    }

    fn draw_select(&self, canvas: &mut Canvas, s: &Select) {
        let Some(d) = self
            .cfg
            .select
            .designs
            .get(s.design)
            .and_then(|d| d.as_ref())
            .or_else(|| self.cfg.select.designs.iter().flatten().next())
        else {
            return;
        };
        let Some(item) = self.pic(&d.item).and_then(|p| p.first()) else {
            return;
        };
        let (fw, fh) = (item.width as i32, item.height as i32 / 2);
        let hit = self
            .pic(&format!("{}_hit", d.item))
            .and_then(|p| p.first())
            .map_or((fw, fh), |p| (p.width as i32, p.height as i32));
        let size = |n: &str| {
            self.pic(&format!("{}_{n}", d.item))
                .map_or(0, |p| p.height as i32)
        };
        let (head, foot) = if d.header_footer {
            (size("head"), size("foot"))
        } else {
            (0, 0)
        };
        let n = s.items.len() as i32;
        if n == 0 {
            return;
        }
        let total = n * hit.1 + (n - 1) * d.interval + head + foot;
        let top = self.cfg.select.vertical_datum_line - total / 2;
        let style = &self.style;
        for (i, text) in s.items.iter().enumerate() {
            let i = i as i32;
            let y = top + head + i * (hit.1 + d.interval);
            let x = (self.screen.0 - hit.0) / 2 - ((n - 1) * d.interval_width) / 2
                + i * d.interval_width;
            // Guess: the frame is the first one; which items get the second
            // (already chosen) is not known.
            self.draw_strip(canvas, &d.item, 2, 0, x, y);
            let mut l = text.clone();
            text::align_lines(&mut l, style, d.alignment);
            let mut b = self.text_bitmap(&l, fw, fh, d.text_pos, l.glyphs.len());
            if d.default_color & 0xFFFFFF != 0xFFFFFF {
                b.tint(rgb(d.default_color));
            }
            blit_bitmap(canvas, &b, x, y);
            if let Some(icon) = &d.icon_name {
                if let Some(p) = self.pic(icon) {
                    crate::compose::blit(canvas, p, x - p.width as i32, y, 255);
                }
            }
        }
    }

    /// Draws all windows that are on, in order, over `canvas`.
    pub fn draw(&self, canvas: &mut Canvas, st: &DrawState) {
        if st.shown[0] {
            self.draw_message(canvas, st);
        }
        if st.shown[1] {
            let g = &self.cfg.game;
            if let Some(p) = self.pic(&g.base) {
                let (x, y) = self.base_pos(g.base_pos, p);
                crate::compose::blit(canvas, p, x, y, 255);
            }
            // The first frame of each lamp is off. Guess: the frame of the
            // auto lamp follows the auto mode; the others stay at 0 because
            // the settings they follow are not modelled.
            self.draw_icon(canvas, &g.autoex, st.auto as i32);
            self.draw_icon(canvas, &g.cut_in, 0);
            self.draw_icon(canvas, &g.hold, 0);
        }
        if st.shown[2] {
            self.draw_plain(canvas, &self.cfg.info);
        }
        if st.shown[3] {
            self.draw_plain(canvas, &self.cfg.extra);
        }
        if st.selecting {
            if let Some(s) = &self.select {
                self.draw_select(canvas, s);
            }
        }
    }
}

#[cfg(test)]
mod tests;
