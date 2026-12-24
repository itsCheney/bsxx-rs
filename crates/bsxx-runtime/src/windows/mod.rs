//! The windows drawn over the scene: message window with name, text, face
//! and click-wait glyph, the select window, and the game, information and
//! extra windows.
//!
//! Windows are not part of the composed scene. They are drawn at the moment a
//! picture of the screen is asked for, in the order message, game, information,
//! extra (Read: the message window draws first and then the other windows in
//! the order they were made), then what the windows hold besides (message
//! text, system buttons), then the select window (Read).

pub mod cfg;
pub mod gauge;
pub mod text;

use crate::compose::{blit_part, Canvas};
use crate::picture::{load_picture, Assets, HitMask, Part, Picture, BLEND_ALPHA};
use cfg::{IconCfg, PlainWindowCfg, StripAt, WindowsCfg};
use std::collections::HashMap;
use std::rc::Rc;
use text::{Bitmap, Fonts, Layout, Style};

/// The settings that decide how a day count is shown (`[information
/// window]` and `[slot viewer]` read the same keys).
#[derive(Debug, Clone, Copy, Default)]
pub struct DayRule {
    pub border: i32,
    pub adjustment: i32,
    pub max: i32,
    /// Step between digits; 0 draws no digits.
    pub step: i32,
    /// The week picture is there.
    pub week_no: bool,
    /// The weekday picture is there.
    pub week_day: bool,
}

/// What to draw for a day count: frames of the pictures, in drawing order
/// (special, unit, week, weekday, digits).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DayPlan {
    /// The special picture alone, with its frame.
    pub sp: Option<i32>,
    pub unit: bool,
    pub week_no: Option<i32>,
    pub week_day: Option<i32>,
    /// The digit frames, ones first; each next one is `step` further.
    pub digits: Vec<i32>,
}

/// Works out what a day count shows (Read in the 2014, 2020 and 2023
/// builds). A negative count shows nothing. A multiple of the border (when
/// the border is above 0) shows the special picture with frame
/// `day / border` and nothing else. Otherwise a count above 0 shows the
/// unit, then, with the adjustment added to `v`: the week picture (frame
/// `v / 7`), the weekday picture (frame `v % 7`; the digits then count
/// `v / 7 + 1`), and the digits of the number, cut at `max` when that is
/// above 0.
pub fn day_plan(day: i32, r: &DayRule) -> DayPlan {
    let mut p = DayPlan::default();
    if day < 0 {
        return p;
    }
    if r.border > 0 && day % r.border == 0 {
        p.sp = Some(day / r.border);
        return p;
    }
    if day == 0 {
        return p;
    }
    let mut v = day.saturating_add(r.adjustment);
    p.unit = true;
    if r.week_no {
        p.week_no = Some(v / 7);
    }
    if r.week_day {
        p.week_day = Some(v % 7);
        v = v / 7 + 1;
    }
    if r.max > 0 && v > r.max {
        v = r.max;
    }
    if r.step != 0 {
        loop {
            p.digits.push(v % 10);
            if v / 10 == 0 {
                break;
            }
            v /= 10;
        }
    }
    p
}

/// What the session tells the windows when it draws them.
#[derive(Debug, Clone, Copy)]
pub struct DrawState<'a> {
    pub now_ms: u64,
    /// The engine waits for a click on a message.
    pub waiting_click: bool,
    /// The engine waits for a choice.
    pub selecting: bool,
    pub auto: bool,
    /// Which of the four windows are on: message, game, info, extra.
    pub shown: [bool; 4],
    /// The frame of each system button, in the order of
    /// [`Windows::buttons`]; a missing entry is frame 0.
    pub buttons: &'a [u8],
    /// The frames of the auto and cut-in lamps.
    pub lamps: [u8; 2],
    /// The hold switch of each window, for its lamp.
    pub hold: [bool; 4],
    /// The values of the message window's counters, in the order of its
    /// settings; None when a counter is off or its variable is missing.
    pub counters: &'a [Option<i32>],
    /// The day count and the time of day the information window shows.
    pub day: Option<i32>,
    pub time: Option<i32>,
    /// The message window colour as red, green, blue and alpha (the option
    /// the game starts from `bg color`).
    pub window_color: [u8; 4],
}

/// A button of `[system button]`: its picture, place and hit mask.
pub struct SysButton {
    /// The key of the cfg line (`save`, `view up` ...).
    pub key: String,
    name: String,
    frames: i32,
    /// The screen position of the top left corner.
    pub pos: (i32, i32),
    /// The window it belongs to: message 0, game 1, information 2, extra 3.
    window: Option<usize>,
    size: (i32, i32),
    mask: Option<HitMask>,
}

impl SysButton {
    /// Whether a screen point is on the button (the `_hit` mask, or the
    /// whole frame when there is none).
    pub fn hit(&self, x: i32, y: i32) -> bool {
        let (x, y) = (x - self.pos.0, y - self.pos.1);
        match &self.mask {
            Some(m) => m.at(x, y),
            None => x >= 0 && y >= 0 && x < self.size.0 && y < self.size.1,
        }
    }

    /// Which window the button sits in (0 message, 1 game, 2 information,
    /// 3 extra), if it has one.
    pub fn window(&self) -> Option<usize> {
        self.window
    }
}

struct Message {
    name: Layout,
    text: Layout,
    /// The face picture, drawn under the text (Read).
    face: Option<Rc<Picture>>,
    revealed: usize,
    last_tick: u64,
    /// When the last glyph was shown.
    done_ms: Option<u64>,
}

/// What the message window shows.
#[derive(Clone, Copy)]
enum Content<'a> {
    One(Option<&'a Message>),
    /// The messages of a `sync` group, one per slot.
    Multi(&'a [Message]),
}

struct Select {
    items: Vec<Layout>,
    design: usize,
    /// How often each item was picked before (the engine's byte per
    /// choice): an item picked before shows frame 1 and the `already`
    /// colour (Read).
    counts: Vec<u8>,
    /// The item under the pointer (the last one that hits, Read).
    hover: Option<usize>,
}

/// Where the items of the select window are drawn.
struct SelectLayout {
    /// Top-left of each item's hit picture.
    at: Vec<(i32, i32)>,
    /// Size of one frame of the item picture.
    frame: (i32, i32),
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
    /// The messages of a `sync` group, one per slot; empty otherwise.
    group: Vec<Message>,
    select: Option<Select>,
    buttons: Vec<SysButton>,
    /// The `_hit` masks of the select window's item pictures, by item name.
    select_masks: HashMap<String, HitMask>,
    /// The rows of the extra window's gauge, when its keys name variables.
    gauge: Option<gauge::Gauge>,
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

/// The text colour of a select item (Read): `select color` under the
/// pointer, `already color` for an item picked before, else `default color`.
fn item_color(d: &cfg::SelectDesignCfg, hover: bool, count: u8) -> u32 {
    if hover {
        d.select_color
    } else if count != 0 {
        d.already_color
    } else {
        d.default_color
    }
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
        main_font: Vec<text::FontFile>,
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
        if main_font.is_empty() {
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
            group: Vec::new(),
            select: None,
            buttons: Vec::new(),
            select_masks: HashMap::new(),
            gauge: (!cfg.gauge.vars.is_empty()).then(|| gauge::Gauge::new(cfg.gauge.vars.len())),
            cfg,
        };
        let mut names: Vec<String> = Vec::new();
        // The icons and strips the engine skips without a word when their
        // picture is missing: the window loads and draws without them.
        let mut optional: Vec<String> = Vec::new();
        {
            let c = &w.cfg;
            names.push(c.message.base_window.clone());
            optional.extend(c.message.unagashi_icon.clone());
            optional.extend(c.message.cut_in.iter().map(|i| i.name.clone()));
            optional.extend(c.message.counters.iter().map(|k| k.strip.name.clone()));
            names.push(c.game.base.clone());
            for i in [&c.game.autoex, &c.game.cut_in, &c.game.hold, &c.info.hold]
                .into_iter()
                .chain([&c.extra.hold])
                .flatten()
            {
                optional.push(i.name.clone());
            }
            names.push(c.info.base.clone());
            names.push(c.extra.base.clone());
            let i = &c.info_extra;
            for st in [
                &i.day_no,
                &i.day_unit,
                &i.day_sp,
                &i.week_no,
                &i.week_day,
                &i.time_zone,
            ]
            .into_iter()
            .flatten()
            {
                optional.push(st.name.clone());
            }
            // The gauge pictures: a missing one is skipped without a word.
            let g = &c.gauge;
            for st in [&g.number, &g.unit].into_iter().flatten() {
                optional.push(st.name.clone());
            }
            for r in &g.rows {
                for st in [&r.icon, &r.bar].into_iter().flatten() {
                    optional.push(st.name.clone());
                }
            }
            names.extend(c.buttons.iter().map(|b| b.name.clone()));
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
        optional.retain(|n| !n.is_empty() && !names.contains(n));
        optional.sort();
        optional.dedup();
        for (n, required) in names
            .into_iter()
            .map(|n| (n, true))
            .chain(optional.into_iter().map(|n| (n, false)))
        {
            match load_picture(assets, &n, screen.0, screen.1) {
                Some(p) => {
                    w.pics.insert(n, Rc::new(p));
                }
                None if required => notes.push(format!("window picture not found: {n:?}")),
                None => {}
            }
        }
        w.build_buttons(assets);
        let items: Vec<String> = w
            .cfg
            .select
            .designs
            .iter()
            .flatten()
            .map(|d| d.item.clone())
            .collect();
        for i in items {
            if let Some(m) = assets.hit_mask(&format!("{i}_hit")) {
                w.select_masks.insert(i, m);
            }
        }
        Some((w, notes))
    }

    /// Makes the system buttons whose picture was found. Their place is
    /// the window's base position plus the given place when the window
    /// says `sync button pos`.
    fn build_buttons(&mut self, assets: &mut dyn Assets) {
        let mut out = Vec::new();
        for b in &self.cfg.buttons {
            let Some(pic) = self.pics.get(&b.name) else {
                continue;
            };
            let frames = b.frames.max(1);
            let window = match b.window.as_str() {
                "mesg" => Some(0),
                "game" => Some(1),
                "info" => Some(2),
                "extr" => Some(3),
                _ => None,
            };
            let size = (pic.width as i32, pic.height as i32 / frames);
            let mask = assets.hit_mask(&format!("{}_hit", b.name));
            out.push((b.clone(), window, size, mask));
        }
        let mut list = Vec::new();
        for (b, window, size, mask) in out {
            let origin = window.map_or((0, 0), |w| self.button_origin(w));
            list.push(SysButton {
                key: b.key,
                name: b.name,
                frames: b.frames.max(1),
                pos: (origin.0 + b.pos.0, origin.1 + b.pos.1),
                window,
                size,
                mask,
            });
        }
        self.buttons = list;
    }

    /// Where the children of a window start: the base position of a window
    /// with `sync button pos`, else the screen's corner.
    fn button_origin(&self, window: usize) -> (i32, i32) {
        let (sync, pos, base) = match window {
            0 => (
                true,
                self.cfg.message.base_pos,
                &self.cfg.message.base_window,
            ),
            1 => (
                self.cfg.game.sync_button_pos,
                self.cfg.game.base_pos,
                &self.cfg.game.base,
            ),
            2 => (
                self.cfg.info.sync_button_pos,
                self.cfg.info.base_pos,
                &self.cfg.info.base,
            ),
            _ => (
                self.cfg.extra.sync_button_pos,
                self.cfg.extra.base_pos,
                &self.cfg.extra.base,
            ),
        };
        if !sync {
            return (0, 0);
        }
        match (pos, self.pics.get(base)) {
            (Some(p), _) => p,
            (None, Some(pic)) => self.base_pos(None, pic),
            (None, None) => (0, 0),
        }
    }

    /// The base position of the information window: the children of its
    /// base picture are placed from there (also without `sync button pos`).
    fn info_origin(&self) -> (i32, i32) {
        let c = &self.cfg.info;
        match (c.base_pos, self.pics.get(&c.base)) {
            (Some(p), _) => p,
            (None, Some(pic)) => self.base_pos(None, pic),
            (None, None) => (0, 0),
        }
    }

    /// The system buttons of `[system button]` that have a picture.
    pub fn buttons(&self) -> &[SysButton] {
        &self.buttons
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
            face: None,
            revealed: 0,
            last_tick: now_ms,
            done_ms: None,
        };
        if skip || speed_factor <= 0.0 || m.text.glyphs.is_empty() {
            m.revealed = m.text.glyphs.len();
            m.done_ms = Some(now_ms);
        }
        self.message = Some(m);
        self.group.clear();
        notes
    }

    /// As [`Windows::set_message`] for message `slot` of a `sync` group.
    /// The first one clears the window; a slot the settings do not have
    /// shows as a single message (Read).
    #[allow(clippy::too_many_arguments)]
    pub fn set_group_message(
        &mut self,
        slot: usize,
        name: Option<&str>,
        text_str: &str,
        now_ms: u64,
        speed_factor: f32,
        skip: bool,
    ) -> Vec<String> {
        let before = std::mem::take(&mut self.group);
        let notes = self.set_message(name, text_str, now_ms, speed_factor, skip);
        if slot < self.cfg.message.multi.slots {
            self.group = before;
            self.group.truncate(slot);
            self.group.extend(self.message.take());
        }
        notes
    }

    /// The messages the window holds.
    fn messages(&self) -> impl Iterator<Item = &Message> {
        self.message.iter().chain(&self.group)
    }

    /// Sets the face of the current message (a message without a face
    /// clears it). Does nothing when no message is shown.
    pub fn set_face(&mut self, face: Option<Rc<Picture>>) {
        if let Some(m) = &mut self.message {
            m.face = face;
        }
    }

    /// The message window was switched off: its content goes.
    pub fn clear_message(&mut self) {
        self.message = None;
        self.group.clear();
    }

    /// Whether glyphs are still to be revealed.
    pub fn revealing(&self) -> bool {
        self.messages().any(|m| m.revealed < m.text.glyphs.len())
    }

    fn interval(&self, factor: f32) -> u64 {
        // The engine rounds the product to the nearest whole number (ties
        // to even) in the x87 unit (Read).
        (self.cfg.message.speed as f64 * factor as f64)
            .max(0.0)
            .round_ties_even() as u64
    }

    /// One frame of the reveal: at most one glyph of each message, once the
    /// time since the last one is at least `round(speed * factor)` ms.
    pub fn step(&mut self, now_ms: u64, factor: f32, skip: bool) {
        let interval = self.interval(factor);
        for m in self.message.iter_mut().chain(&mut self.group) {
            let total = m.text.glyphs.len();
            if m.revealed >= total {
                continue;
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
    }

    /// The time the next glyph may appear, while revealing.
    pub fn next_reveal_ms(&self, factor: f32) -> Option<u64> {
        self.messages()
            .filter(|m| m.revealed < m.text.glyphs.len())
            .map(|m| m.last_tick + self.interval(factor))
            .min()
    }

    /// Shows all the text now (a click during the reveal).
    pub fn flush(&mut self, now_ms: u64) {
        for m in self.message.iter_mut().chain(&mut self.group) {
            m.revealed = m.text.glyphs.len();
            m.done_ms.get_or_insert(now_ms);
        }
    }

    /// When all text was shown.
    pub fn revealed_at(&self) -> Option<u64> {
        let mut last = None;
        for m in self.messages() {
            last = last.max(Some(m.done_ms?));
        }
        last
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

    /// Shows the choices (texts in order). `counts` is how often each was
    /// picked before; a missing entry is 0.
    pub fn set_select(&mut self, kind: i32, items: &[String], counts: &[u8]) -> Vec<String> {
        let design = self.design_for(kind);
        let mut notes = Vec::new();
        let items = items
            .iter()
            .map(|t| {
                let l = text::layout(t, &self.style, [255; 3]);
                notes.extend(l.reports.iter().cloned());
                l
            })
            .collect::<Vec<_>>();
        let counts = (0..items.len())
            .map(|i| counts.get(i).copied().unwrap_or(0))
            .collect();
        self.select = Some(Select {
            items,
            design,
            counts,
            hover: None,
        });
        notes
    }

    /// The design of the select window now shown.
    fn select_design(&self, s: &Select) -> Option<&cfg::SelectDesignCfg> {
        self.cfg
            .select
            .designs
            .get(s.design)
            .and_then(|d| d.as_ref())
            .or_else(|| self.cfg.select.designs.iter().flatten().next())
    }

    /// Where the items sit (Read: centred on `vertical datum line`, spaced
    /// by `interval` plus the hit picture's height, staggered sideways by
    /// `interval width`).
    fn select_layout(&self, s: &Select) -> Option<SelectLayout> {
        let d = self.select_design(s)?;
        let item = self.pic(&d.item).and_then(|p| p.first())?;
        let frame = (item.width as i32, item.height as i32 / 2);
        let hit = self
            .pic(&format!("{}_hit", d.item))
            .and_then(|p| p.first())
            .map_or(frame, |p| (p.width as i32, p.height as i32));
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
            return None;
        }
        let total = n * hit.1 + (n - 1) * d.interval + head + foot;
        let top = self.cfg.select.vertical_datum_line - total / 2;
        let at = (0..n)
            .map(|i| {
                let y = top + head + i * (hit.1 + d.interval);
                let x = (self.screen.0 - hit.0) / 2 - ((n - 1) * d.interval_width) / 2
                    + i * d.interval_width;
                (x, y)
            })
            .collect();
        Some(SelectLayout { at, frame })
    }

    /// The item under a screen point: the last one whose `_hit` mask has a
    /// set pixel there. Read: without a mask picture nothing is a hit.
    pub fn select_at(&self, x: i32, y: i32) -> Option<usize> {
        let s = self.select.as_ref()?;
        let d = self.select_design(s)?;
        let mask = self.select_masks.get(&d.item)?;
        let l = self.select_layout(s)?;
        l.at.iter()
            .enumerate()
            .rev()
            .find(|(_, &(ix, iy))| mask.at(x - ix, y - iy))
            .map(|(i, _)| i)
    }

    /// The pointer moved: updates the hovered item. Returns whether it
    /// changed. Read: hovering changes the text colour only; no sound is
    /// played by the select window.
    pub fn select_hover(&mut self, x: i32, y: i32) -> bool {
        let at = self.select_at(x, y);
        match &mut self.select {
            Some(s) if s.hover != at => {
                s.hover = at;
                true
            }
            _ => false,
        }
    }

    /// The item now hovered.
    pub fn hovered_item(&self) -> Option<usize> {
        self.select.as_ref().and_then(|s| s.hover)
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
            let face = self.fonts.face_for(l.glyphs.iter().map(|p| p.ch));
            text::draw_glyphs_in(
                &mut b,
                &self.fonts,
                face,
                &l.glyphs[..n],
                origin,
                (self.px(), f.weight),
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

    /// The message window, in the two passes the engine draws windows in:
    /// the base and the cut-in lamp (`content` false), then the counters,
    /// face, text, name and the click-wait glyph (`content` true).
    fn draw_message(
        &self,
        canvas: &mut Canvas,
        st: &DrawState,
        message: Content<'_>,
        content: bool,
    ) {
        let c = &self.cfg.message;
        let Some(base) = self.pic(&c.base_window) else {
            return;
        };
        let (bx, by) = self.base_pos(c.base_pos, base);
        if !content {
            blit_window_base(canvas, base, bx, by, st.window_color);
            self.draw_icon_at(canvas, &c.cut_in, st.lamps[1] as i32, (bx, by));
            return;
        }
        // A value that is no frame of the strip draws nothing (Read).
        for (k, v) in c.counters.iter().zip(st.counters) {
            let s = &k.strip;
            if let Some(v) = v.filter(|v| (0..s.frames).contains(v)) {
                self.draw_strip(canvas, &s.name, s.frames, v, bx + s.pos.0, by + s.pos.1);
            }
        }
        let m = match message {
            Content::One(Some(m)) => m,
            Content::One(None) | Content::Multi([]) => return,
            Content::Multi(group) => {
                self.draw_group(canvas, group, (bx, by));
                let done = group.iter().all(|m| m.revealed >= m.text.glyphs.len());
                if st.waiting_click && !st.auto && done {
                    let since = group.iter().filter_map(|m| m.done_ms).max();
                    self.draw_unagashi(canvas, st, (bx, by), since.unwrap_or(0));
                }
                return;
            }
        };
        // The face sits at the window's base position plus `face pos`,
        // under the text (Read).
        if let Some(f) = &m.face {
            crate::compose::blit(canvas, f, bx + c.face_pos.0, by + c.face_pos.1, 255);
        }
        let (tw, th) = (base.width as i32, base.height as i32);
        let t = self.text_bitmap(&m.text, tw, th, (c.text.x, c.text.y), m.revealed);
        blit_bitmap(canvas, &t, bx, by);
        if !m.name.glyphs.is_empty() {
            let mut n = self.text_bitmap(&m.name, c.name.w, c.name.h, (0, 0), m.name.glyphs.len());
            // The tint multiplies the colour; its alpha byte scales the
            // alpha (Read). A value of 0 in the cfg is taken as white.
            if c.name_color != 0 {
                n.tint_argb(c.name_color);
            }
            blit_bitmap(canvas, &n, bx + c.name.x, by + c.name.y);
        }
        if st.waiting_click && !st.auto && m.revealed >= m.text.glyphs.len() {
            self.draw_unagashi(canvas, st, (bx, by), m.done_ms.unwrap_or(0));
        }
    }

    /// The messages of a `sync` group. All slots have the same place in the
    /// settings; each starts below the text of the ones before it (Read).
    fn draw_group(&self, canvas: &mut Canvas, group: &[Message], (bx, mut y): (i32, i32)) {
        let c = &self.cfg.message.multi;
        for m in group {
            let t = self.text_bitmap(&m.text, c.text.w, c.text.h, (0, 0), m.revealed);
            blit_bitmap(canvas, &t, bx + c.text.x, y + c.text.y);
            let count = m.name.glyphs.len();
            if count > 0 {
                let f = &self.cfg.font;
                let edge = if f.edge { 2 } else { 0 } + f.shadow;
                let wide = self.style.width * count as i32;
                let x = match c.name_align {
                    1 => c.name.w / 2 - wide / 2 - edge,
                    2 => c.name.w - wide - edge,
                    _ => 0,
                };
                let mut n = self.text_bitmap(&m.name, c.name.w, c.name.h, (x, 0), count);
                if c.name_color != 0 {
                    n.tint_argb(c.name_color);
                }
                blit_bitmap(canvas, &n, bx + c.name.x, y + c.name.y);
            }
            y += m.text.height + c.interval;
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

    /// An icon of a window at the window's own origin.
    fn draw_icon_at(
        &self,
        canvas: &mut Canvas,
        icon: &Option<IconCfg>,
        k: i32,
        origin: (i32, i32),
    ) {
        if let Some(i) = icon {
            self.draw_strip(
                canvas,
                &i.name,
                2,
                k,
                origin.0 + i.pos.0,
                origin.1 + i.pos.1,
            );
        }
    }

    fn draw_buttons(&self, canvas: &mut Canvas, window: usize, st: &DrawState) {
        for (i, b) in self.buttons.iter().enumerate() {
            if b.window == Some(window) {
                let k = st.buttons.get(i).copied().unwrap_or(0) as i32;
                self.draw_strip(canvas, &b.name, b.frames, k, b.pos.0, b.pos.1);
            }
        }
    }

    /// The day count and the time of day of the information window.
    fn draw_info(&self, canvas: &mut Canvas, st: &DrawState, origin: (i32, i32)) {
        let c = &self.cfg.info_extra;
        // A frame outside the strip keeps the frame the picture had before
        // (the first one at the start).
        let put = |canvas: &mut Canvas, s: &StripAt, k: i32, dx: i32| {
            let k = if (0..s.frames).contains(&k) { k } else { 0 };
            let (x, y) = (origin.0 + s.pos.0 + dx, origin.1 + s.pos.1);
            self.draw_strip(canvas, &s.name, s.frames, k, x, y);
        };
        if let Some(day) = st.day.filter(|d| *d >= 0) {
            let rule = DayRule {
                border: c.day_sp_border,
                adjustment: c.day_adjustment,
                max: c.day_no_max,
                step: c.day_no_offset,
                week_no: c.week_no.is_some() && self.has(&c.week_no),
                week_day: c.week_day.is_some() && self.has(&c.week_day),
            };
            let plan = day_plan(day, &rule);
            if let (Some(k), Some(sp)) = (plan.sp, &c.day_sp) {
                put(canvas, sp, k, 0);
            }
            if plan.unit {
                if let Some(u) = &c.day_unit {
                    put(canvas, u, 0, 0);
                }
            }
            if let (Some(k), Some(w)) = (plan.week_no, &c.week_no) {
                put(canvas, w, k, 0);
            }
            if let (Some(k), Some(w)) = (plan.week_day, &c.week_day) {
                put(canvas, w, k, 0);
            }
            if let Some(n) = &c.day_no {
                let mut x = 0;
                for d in &plan.digits {
                    put(canvas, n, *d, x);
                    x += c.day_no_offset;
                }
            }
        }
        if let (Some(t), Some(z)) = (st.time.filter(|t| *t > 0), &c.time_zone) {
            let (lo, hi) = c.time_range;
            if lo == 0 && hi == 0 {
                put(canvas, z, t, 0);
            } else if (lo..=hi).contains(&t) {
                put(canvas, z, t - lo, 0);
            }
        }
    }

    /// Whether the picture of a strip is there.
    fn has(&self, s: &Option<StripAt>) -> bool {
        s.as_ref().is_some_and(|s| self.pics.contains_key(&s.name))
    }

    fn draw_plain(&self, canvas: &mut Canvas, c: &PlainWindowCfg, hold: bool) {
        let mut at = c.base_pos.unwrap_or((0, 0));
        if let Some(p) = self.pic(&c.base) {
            at = self.base_pos(c.base_pos, p);
            crate::compose::blit(canvas, p, at.0, at.1, 255);
        }
        self.draw_icon_at(canvas, &c.hold, hold as i32, at);
    }

    fn draw_select(&self, canvas: &mut Canvas, s: &Select) {
        let Some(d) = self.select_design(s) else {
            return;
        };
        let Some(l) = self.select_layout(s) else {
            return;
        };
        let style = &self.style;
        for (i, text) in s.items.iter().enumerate() {
            let (x, y) = l.at[i];
            let count = s.counts[i];
            // Read: the item is told only whether it was picked before (the
            // count is turned into 0 or 1), and that is its frame.
            let frame = i32::from(count != 0);
            self.draw_strip(canvas, &d.item, 2, frame, x, y);
            let mut t = text.clone();
            text::align_lines(&mut t, style, d.alignment);
            let mut b = self.text_bitmap(&t, l.frame.0, l.frame.1, d.text_pos, t.glyphs.len());
            let color = item_color(d, s.hover == Some(i), count);
            if color & 0xFFFFFF != 0xFFFFFF {
                b.tint(rgb(color));
            }
            blit_bitmap(canvas, &b, x, y);
            if let Some(icon) = &d.icon_name {
                if let Some(p) = self.pic(icon) {
                    crate::compose::blit(canvas, p, x - p.width as i32, y, 255);
                }
            }
        }
    }

    /// The windows with a message of the caller in place of the current
    /// one, shown whole: the bu editor's typed name and text. A line of
    /// either is not wrapped again (`\n` ends a line).
    pub fn draw_typed(&self, canvas: &mut Canvas, name: &str, text: &str, st: &DrawState<'_>) {
        let mut style = self.style.clone();
        style.line_length = i32::MAX / 2;
        let glyphs = text::layout(text, &style, [255; 3]);
        let message = Message {
            name: text::layout(name, &style, [255; 3]),
            revealed: glyphs.glyphs.len(),
            text: glyphs,
            face: None,
            last_tick: 0,
            done_ms: None,
        };
        self.draw_with(canvas, st, Content::One(Some(&message)));
    }

    /// Draws all windows that are on, in order, over `canvas`.
    pub fn draw(&self, canvas: &mut Canvas, st: &DrawState<'_>) {
        let content = if self.group.is_empty() {
            Content::One(self.message.as_ref())
        } else {
            Content::Multi(&self.group)
        };
        self.draw_with(canvas, st, content);
    }

    fn draw_with(&self, canvas: &mut Canvas, st: &DrawState<'_>, message: Content<'_>) {
        // Read: the engine draws every shown window's own picture first
        // (base and lamps or icons, in the order the windows were made), then
        // a second pass that draws what each window holds besides (the
        // message text, the system buttons), then the select window.
        if st.shown[0] {
            self.draw_message(canvas, st, message, false);
        }
        if st.shown[1] {
            let g = &self.cfg.game;
            if let Some(p) = self.pic(&g.base) {
                let (x, y) = self.base_pos(g.base_pos, p);
                crate::compose::blit(canvas, p, x, y, 255);
            }
            // The lamps sit at the window's origin plus their own place; the
            // window's own draw puts them right after its base picture and
            // does not draw the system buttons (Read). Frame 1 is lit.
            let origin = self.button_origin(1);
            self.draw_icon_at(canvas, &g.autoex, st.lamps[0] as i32, origin);
            self.draw_icon_at(canvas, &g.cut_in, st.lamps[1] as i32, origin);
            self.draw_icon_at(canvas, &g.hold, st.hold[1] as i32, origin);
        }
        // Without its base picture the window is not made (the 2020 and 2023
        // builds log "unavailable" and go on; the 2014 build stops).
        if st.shown[2] && self.pic(&self.cfg.info.base).is_some() {
            // The base and the hold icon need a day count of 0 or more; the
            // numbers and the time zone picture follow on their own.
            if st.day.is_some_and(|d| d >= 0) {
                self.draw_plain(canvas, &self.cfg.info, st.hold[2]);
            }
            let origin = self.info_origin();
            self.draw_info(canvas, st, origin);
        }
        if st.shown[3] {
            self.draw_plain(canvas, &self.cfg.extra, st.hold[3]);
            self.draw_gauge_icons(canvas, st.now_ms);
        }
        if st.shown[0] {
            self.draw_message(canvas, st, message, true);
        }
        if st.shown[3] {
            self.draw_gauge_anim(canvas, st.now_ms);
        }
        for w in 1..4 {
            if st.shown[w] && (w != 2 || self.pic(&self.cfg.info.base).is_some()) {
                self.draw_buttons(canvas, w, st);
            }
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

/// Draws the base picture of the message window: the picture's colours are
/// multiplied by the window colour and its alpha by the colour's alpha, then
/// it is blended over the canvas (Read). A colour of all zero draws nothing.
fn blit_window_base(canvas: &mut Canvas, pic: &Picture, x: i32, y: i32, rgba: [u8; 4]) {
    if rgba == [0; 4] {
        return;
    }
    let (cw, ch) = (canvas.width as i64, canvas.height as i64);
    for part in &pic.parts {
        let (px0, py0) = (x as i64 + part.x as i64, y as i64 + part.y as i64);
        for py in 0..part.height as i64 {
            let cy = py0 + py;
            if !(0..ch).contains(&cy) {
                continue;
            }
            for px in 0..part.width as i64 {
                let cx = px0 + px;
                if !(0..cw).contains(&cx) {
                    continue;
                }
                let s = ((py * part.width as i64 + px) * 4) as usize;
                let src = &part.rgba[s..s + 4];
                let mut a = (src[3] as u32 * rgba[3] as u32) >> 8;
                if part.opacity != 255 {
                    a = (a * part.opacity as u32) >> 8;
                }
                if a == 0 {
                    continue;
                }
                let d = ((cy * cw + cx) * 4) as usize;
                let dst = &mut canvas.rgba[d..d + 4];
                for c in 0..3 {
                    let t = ((src[c] as u32 * rgba[c] as u32) >> 8) as i32;
                    let o = dst[c] as i32;
                    dst[c] = (o + (((t - o) * a as i32) >> 8)) as u8;
                }
                dst[3] = dst[3].saturating_add(a as u8);
            }
        }
    }
}
