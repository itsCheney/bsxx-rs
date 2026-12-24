//! The museum's bu mode: the standing picture editor.
//!
//! It is a stage (a backdrop and up to five characters) under a row of
//! menu buttons at the top. Done here: the background select (pictures to
//! use as the backdrop) and the placement of characters (a switch for each
//! of the five; the standing picture is the first outfit, pose and face of
//! the character) and the background voice setting, which is the
//! background voice room of the museum shown as an overlay (Read: the
//! editor starts the same layout object; its `overlay_mode` entry of
//! `bgv_layout` gives the base and a close button). The data store keeps
//! arrangements in slot files (see `bu_store`). The message editing entry is
//! drawn but reports that it is not done.
//!
//! The layout comes from the brace file the `layout` key of
//! `[museum phase - bu]` names.

use super::bgv::BgvRoom;
use super::bu_store::{self as store, Slot, StoreUi, COMMANDS, OUTPUT_SLOTS};
use super::button::Strip;
use super::cg::{inside, layout_strip, picture_name, variant_stage, Placed, SLOTS};
use super::draw::{fill, scale_box};
use super::museum::Room;
use super::{DrawCtx, ScreenCtx};
use crate::bustup;
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{load_picture, Part, Picture};
use bsxx_format::cgdat::CgDat;
use bsxx_format::layout::{self, Value};
use bsxx_format::scenedat::SceneDat;
use std::rc::Rc;

/// The menu entries, in the order of the ids.
const MENU: [(&str, &str); 6] = [
    ("setting_bgv", "background voice setting"),
    ("bg_select", "background select"),
    ("setting_bu", "character placement"),
    ("edit_message", "message editing"),
    ("data_store", "data store"),
    ("back_to_thumbs", "back"),
];
const ID_VOICE: u32 = 0;
const ID_BG: u32 = 1;
const ID_BU: u32 = 2;
const ID_DATA: u32 = 4;
const ID_BACK: u32 = 5;
const ID_TAB0: u32 = 0x40;
const ID_ICON0: u32 = 0x80;
const ID_THUMB0: u32 = 0x100;
/// Ids of the data store: the slots, the slots set for output, the two
/// buttons and the commands of the slot menu.
const ID_SLOT0: u32 = 0x200;
const ID_OUT0: u32 = 0x300;
const ID_OUTPUT: u32 = 0x400;
const ID_CLEAR: u32 = 0x401;
const ID_CMD0: u32 = 0x410;
/// Ids of the voice overlay: its close button, and the room's own ids
/// shifted up.
const ID_VOICE_CLOSE: u32 = 0x7fff;
const ID_VOICE0: u32 = 0x1_0000;
/// Characters of the placement screen.
const CHARACTERS: usize = 5;
/// Pages of backgrounds that are not CG pages (the first two tabs).
const BG_PAGES: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sub {
    Menu,
    Voice,
    Background,
    Characters,
    Data,
}

/// What a thumbnail of the background select stands for.
#[derive(Clone)]
enum Source {
    Picture(String),
    /// A CG: page, CG, variant.
    Cg(usize, usize, usize),
}

pub struct BuRoom {
    menu: Vec<Option<Placed<Strip>>>,
    sub: Sub,
    bg_base: Option<Picture>,
    tabs: Vec<Placed<Strip>>,
    thumb_pos: Vec<(i32, i32)>,
    bu_base: Option<Picture>,
    icons: Vec<Placed<Strip>>,
    page: usize,
    /// The thumbnails of the page and what each stands for.
    entries: Vec<(Part, Source)>,
    /// Background pictures that are not CGs, in pages of the grid.
    pictures: Vec<String>,
    cg: Option<(Rc<CgDat>, Vec<u8>)>,
    backdrop: Option<Canvas>,
    /// The background voice room, opened with the first visit.
    voice: Option<BgvRoom>,
    /// What the backdrop was made from, for the data store.
    backdrop_src: Option<Source>,
    /// The colour the backdrop gives the characters.
    tint: crate::tint::Adjust,
    store_ui: StoreUi,
    /// Size of a slot thumbnail.
    thumb: (u32, u32),
    /// Size of a thumbnail of the background select.
    museum_thumb: (u32, u32),
    slots: Vec<Option<Slot>>,
    /// Slots set for the image output, in order.
    output: Vec<usize>,
    /// The slot whose menu is open.
    popup: Option<usize>,
    shown: [bool; CHARACTERS],
    figures: Vec<Option<Picture>>,
    size: (u32, u32),
    done: bool,
    reported: [bool; MENU.len()],
    output_noted: bool,
}

impl BuRoom {
    /// `None` when the game has no layout file for the mode.
    pub fn open(ctx: &mut ScreenCtx) -> Option<BuRoom> {
        let name = ctx
            .cfg
            .and_then(|c| c.get("museum phase - bu", "layout"))
            .unwrap_or("museum_buex_layout")
            .to_string();
        let bytes = ctx.assets.script(&name)?;
        let root = match layout::parse(&bytes) {
            Ok(r) => r,
            Err(e) => {
                ctx.report(format!("bu layout: {e}"));
                return None;
            }
        };
        let (w, h) = ctx.size;
        let menu = MENU
            .iter()
            .map(|(k, _)| {
                root.get(&format!("main_menu.{k}"))
                    .and_then(|n| layout_strip(ctx, n))
            })
            .collect();
        let pic = |ctx: &mut ScreenCtx, path: &str| {
            let n = root.get(path)?.as_str()?;
            load_picture(ctx.assets, n, w, h)
        };
        let bg_base = pic(ctx, "bg_select.base");
        let bu_base = pic(ctx, "setting_bu.base");
        let tabs = root
            .get("bg_select.page_select")
            .and_then(Value::as_list)
            .map(|groups| {
                groups
                    .iter()
                    .filter_map(Value::as_list)
                    .flatten()
                    .filter_map(|n| layout_strip(ctx, n))
                    .collect()
            })
            .unwrap_or_default();
        let thumb_pos = root
            .get("bg_select.thumb_pos")
            .and_then(Value::as_list)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_point)
                    .map(|p| (p.0 as i32, p.1 as i32))
                    .collect()
            })
            .unwrap_or_default();
        let icons = root
            .get("setting_bu.characters")
            .and_then(Value::as_list)
            .map(|l| {
                l.iter()
                    .filter_map(|c| layout_strip(ctx, c.get("icon")?))
                    .collect()
            })
            .unwrap_or_default();
        let store_ui = StoreUi::load(ctx, &root);
        // The pictures of the first two pages: the backgrounds that the
        // scene list uses for its thumbnails. The original takes
        // the names from a list of the game state (the one `random bg`
        // draws from); where that list is filled was not found.
        let mut pictures: Vec<String> = Vec::new();
        if let Some(d) = ctx
            .assets
            .file("scene.dat")
            .and_then(|b| SceneDat::parse(&b).ok())
        {
            for s in &d.scenes {
                for i in &s.images {
                    let n = picture_name(i).to_string();
                    if n.starts_with("bg") && !pictures.contains(&n) {
                        pictures.push(n);
                    }
                }
            }
        }
        let cg = ctx
            .assets
            .file("cg.dat")
            .and_then(|b| CgDat::parse(&b).ok())
            .map(|d| (Rc::new(d), ctx.options.cg_seen.clone()));
        Some(BuRoom {
            menu,
            sub: Sub::Menu,
            bg_base,
            tabs,
            thumb_pos,
            bu_base,
            icons,
            page: 0,
            entries: Vec::new(),
            pictures,
            cg,
            backdrop: None,
            backdrop_src: None,
            tint: (0, 0),
            store_ui,
            thumb: super::saveload::thumbnail_size(ctx.cfg, (w, h)),
            museum_thumb: super::cg::thumb_size(ctx),
            slots: Vec::new(),
            output: Vec::new(),
            popup: None,
            voice: None,
            shown: [false; CHARACTERS],
            figures: (0..CHARACTERS).map(|_| None).collect(),
            size: (w, h),
            done: false,
            reported: [false; MENU.len()],
            output_noted: false,
        })
    }

    pub fn sub(&self) -> usize {
        self.sub as usize
    }

    /// What the thumbnails of a page stand for.
    fn page_sources(&self, page: usize) -> Vec<Source> {
        if page < BG_PAGES {
            return self
                .pictures
                .iter()
                .skip(page * SLOTS)
                .take(SLOTS)
                .cloned()
                .map(Source::Picture)
                .collect();
        }
        let Some((dat, seen)) = &self.cg else {
            return Vec::new();
        };
        let Some(cgs) = dat.pages.get(page - BG_PAGES) else {
            return Vec::new();
        };
        cgs.iter()
            .enumerate()
            .take(SLOTS)
            .filter_map(|(i, cg)| {
                let v = *dat.unlocked_variants(cg, seen).first()?;
                Some(Source::Cg(page - BG_PAGES, i, v))
            })
            .collect()
    }

    fn compose(&self, ctx: &mut ScreenCtx, s: &Source) -> Option<Canvas> {
        let (w, h) = self.size;
        match s {
            Source::Picture(n) => {
                let p = load_picture(ctx.assets, n, w, h)?;
                let mut c = Canvas::new(w, h);
                blit(&mut c, &p, 0, 0, 255);
                Some(c)
            }
            Source::Cg(p, i, v) => {
                let (dat, _) = self.cg.as_ref()?;
                let dat = dat.clone();
                let images = dat.pages.get(*p)?.get(*i)?.variants.get(*v)?.images.clone();
                Some(variant_stage(ctx, &dat, &images).compose(self.size, ctx.options.effects))
            }
        }
    }

    fn build_page(&mut self, ctx: &mut ScreenCtx) {
        self.entries.clear();
        for s in self.page_sources(self.page) {
            if let Some(c) = self.compose(ctx, &s) {
                self.entries
                    .push((scale_box(&c, self.museum_thumb.0, self.museum_thumb.1), s));
            }
        }
    }

    fn enter(&mut self, ctx: &mut ScreenCtx, sub: Sub) {
        self.sub = sub;
        match sub {
            Sub::Background => self.build_page(ctx),
            Sub::Voice => {
                if self.voice.is_none() {
                    self.voice = BgvRoom::open(ctx);
                }
                if self.voice.is_none() {
                    ctx.report("museum bu: no background voice layout");
                    self.sub = Sub::Menu;
                }
            }
            Sub::Data => {
                let dir = ctx.options.save_dir.clone();
                let count = self.store_ui.thumb_pos.len();
                self.slots = store::read_all(dir.as_deref(), count, self.thumb);
                self.popup = None;
            }
            _ => {}
        }
    }

    /// The stage: the backdrop and the characters, without any controls.
    fn paint_stage(&self, canvas: &mut Canvas) {
        fill(
            canvas,
            (0, 0, canvas.width as i32, canvas.height as i32),
            [0, 0, 0, 255],
        );
        if let Some(b) = &self.backdrop {
            canvas.rgba.clone_from(&b.rgba);
        }
        let n = self.shown.iter().filter(|&&s| s).count();
        let mut slot = 0;
        for (i, p) in self.figures.iter().enumerate() {
            let (true, Some(pic)) = (self.shown[i], p) else {
                continue;
            };
            slot += 1;
            if let Some(part) = pic.first() {
                // Shown characters stand side by side along the
                // bottom edge.
                let cx = canvas.width as i32 * slot / (n as i32 + 1);
                let x = cx - part.width as i32 / 2;
                let y = canvas.height as i32 - part.height as i32;
                let mut part = part.clone();
                crate::tint::apply(&mut part.rgba, self.tint);
                blit_part(canvas, &part, x, y, 255);
            }
        }
    }

    /// Shows `src` behind the characters, which take its colour.
    fn set_backdrop(&mut self, ctx: &mut ScreenCtx, src: Option<Source>) {
        self.backdrop = src.as_ref().and_then(|s| self.compose(ctx, s));
        let name = match &src {
            Some(Source::Picture(n)) => Some(n.as_str()),
            Some(Source::Cg(p, i, v)) => self
                .cg
                .as_ref()
                .and_then(|(dat, _)| {
                    let set = dat.pages.get(*p)?.get(*i)?.variants.get(*v)?;
                    dat.names.get(*set.images.first()? as usize)
                })
                .map(|n| n.as_str()),
            None => None,
        };
        self.tint = name.map_or((0, 0), |n| crate::tint::of_background(ctx.cfg, n));
        self.backdrop_src = src;
    }

    /// The backdrop as the four bytes of a slot file: a CG flag, then page,
    /// index and variant (Read: for a plain picture the page and the place
    /// in the page; 255 for none is the runtime's choice, the editor starts
    /// with zeros).
    fn backdrop_bytes(&self) -> [u8; 4] {
        match &self.backdrop_src {
            Some(Source::Cg(p, i, v)) => [1, *p as u8, *i as u8, *v as u8],
            Some(Source::Picture(n)) => match self.pictures.iter().position(|x| x == n) {
                Some(k) => [0, (k / SLOTS) as u8, (k % SLOTS) as u8, 0],
                None => [0, 255, 255, 0],
            },
            None => [0, 255, 255, 0],
        }
    }

    fn backdrop_from(&self, b: [u8; 4]) -> Option<Source> {
        if b[0] != 0 {
            return Some(Source::Cg(b[1] as usize, b[2] as usize, b[3] as usize));
        }
        let k = b[1] as usize * SLOTS + b[2] as usize;
        self.pictures.get(k).cloned().map(Source::Picture)
    }

    /// The arrangement as a slot file holds it.
    fn capture(&self, ctx: &ScreenCtx) -> bsxx_format::budata::BuStore {
        use bsxx_format::budata::{BuCharacter, BuStore};
        let mut stage = Canvas::new(self.size.0, self.size.1);
        self.paint_stage(&mut stage);
        BuStore {
            thumbnail: super::saveload::make_thumbnail(&stage, self.thumb),
            backdrop: self.backdrop_bytes(),
            // The head words are the character number, the switch
            // for showing it and a reserved word.
            characters: self
                .shown
                .iter()
                .enumerate()
                .map(|(i, &on)| BuCharacter {
                    head: [i as u32 + 1, u32::from(on), 0],
                    switches: vec![0; 6],
                })
                .collect(),
            option_flags: 0,
            dress_counters: ctx.options.dress.counters(),
            dress_stage: ctx.options.dress.stage_bytes(),
            ..Default::default()
        }
    }

    /// Takes an arrangement from a slot.
    fn apply(&mut self, ctx: &mut ScreenCtx, data: &bsxx_format::budata::BuStore) {
        self.set_backdrop(ctx, self.backdrop_from(data.backdrop));
        for (i, on) in self.shown.iter_mut().enumerate() {
            *on = data
                .characters
                .iter()
                .find(|c| c.head[0] == i as u32 + 1)
                .is_some_and(|c| c.head[1] != 0);
        }
        for i in 0..CHARACTERS {
            if self.shown[i] && self.figures[i].is_none() {
                self.shown[i] = !self.shown[i];
                self.toggle(ctx, i);
            }
        }
        ctx.options.dress.set_counters(data.dress_counters);
        ctx.options.dress.apply_stage(&data.dress_stage);
    }

    /// Keeps the arrangement in a slot (and in its file when the session has
    /// a save folder).
    fn store_into(&mut self, ctx: &mut ScreenCtx, i: usize) {
        let data = self.capture(ctx);
        if let Some(dir) = ctx.options.save_dir.clone() {
            if let Err(e) = store::write(&dir, i, &data) {
                ctx.report(format!(
                    "museum bu: cannot write {}: {e}",
                    store::file_name(i)
                ));
            }
        }
        if self.slots.len() <= i {
            self.slots.resize_with(i + 1, || None);
        }
        self.slots[i] = Some(Slot::new(data, self.thumb));
    }

    /// The slot menu of a slot: place and size.
    fn popup_rect(&self, i: usize) -> (i32, i32, u32, u32) {
        let at = self.store_ui.thumb_pos.get(i).copied().unwrap_or((0, 0));
        let (w, h) = self
            .store_ui
            .menu_base
            .as_ref()
            .and_then(|b| b.first())
            .map_or((130, 62), |p| (p.width, p.height));
        let (x, y) = store::menu_place(at, self.thumb.1, (w, h), self.size);
        (x, y, w, h)
    }

    /// Switches a character on the stage on or off.
    fn toggle(&mut self, ctx: &mut ScreenCtx, i: usize) {
        if i >= CHARACTERS {
            return;
        }
        self.shown[i] = !self.shown[i];
        if self.shown[i] && self.figures[i].is_none() {
            let name = format!("bu{:02}f0011a01", i + 1);
            self.figures[i] = bustup::load_bustup(ctx.assets, &name, &bustup::Options::default());
            if self.figures[i].is_none() {
                ctx.report(format!("bu mode: no standing picture {name}"));
            }
        }
    }

    /// The command of the slot menu of slot `i` under a point.
    fn command_at(&self, i: usize, x: i32, y: i32) -> Option<usize> {
        let (mx, my, _, mh) = self.popup_rect(i);
        let cmd = self.store_ui.commands.first()?;
        let top = my + (mh as i32 - (cmd.height as i32 * COMMANDS as i32)) / 2;
        (0..COMMANDS.min(self.store_ui.commands.len())).find(|&k| {
            inside(
                x,
                y,
                mx,
                top + k as i32 * cmd.height as i32,
                cmd.width,
                cmd.height,
            )
        })
    }

    fn store_hit(&self, x: i32, y: i32) -> Option<u32> {
        for (id, b) in [
            (ID_OUTPUT, &self.store_ui.output),
            (ID_CLEAR, &self.store_ui.clear),
        ] {
            if let Some(b) = b {
                let r = Self::rect(b);
                if inside(x, y, r.0, r.1, r.2, r.3) {
                    return Some(id);
                }
            }
        }
        let (tw, th) = self.thumb;
        for (i, &(px, py)) in self
            .store_ui
            .slot_pos
            .iter()
            .enumerate()
            .take(self.output.len())
        {
            if inside(x, y, px, py, tw, th) {
                return Some(ID_OUT0 + i as u32);
            }
        }
        self.store_ui
            .thumb_pos
            .iter()
            .position(|&(px, py)| inside(x, y, px, py, tw, th))
            .map(|i| ID_SLOT0 + i as u32)
    }

    fn click_store(&mut self, ctx: &mut ScreenCtx, id: u32) {
        if let Some(slot) = self.popup.take() {
            // While the menu is open a click either picks a command or
            // closes it.
            match id.checked_sub(ID_CMD0) {
                Some(0) => self.store_into(ctx, slot),
                Some(1) => {
                    if let Some(d) = self
                        .slots
                        .get(slot)
                        .and_then(|s| s.as_ref())
                        .map(|s| s.data.clone())
                    {
                        self.apply(ctx, &d);
                    }
                }
                Some(2) if self.output.len() < OUTPUT_SLOTS => self.output.push(slot),
                _ => {}
            }
            return;
        }
        match id {
            ID_OUTPUT => {
                // Read: the engine draws the arrangements of the output
                // slots over each other into one picture and saves it as a
                // JPEG file; there is no JPEG writer here.
                if !self.output_noted {
                    self.output_noted = true;
                    ctx.report("museum bu: image output is not done");
                }
            }
            ID_CLEAR => self.output.clear(),
            i if (ID_OUT0..ID_OUTPUT).contains(&i) => {
                let k = (i - ID_OUT0) as usize;
                if k < self.output.len() {
                    self.output.remove(k);
                }
            }
            i if (ID_SLOT0..ID_OUT0).contains(&i) => {
                let k = (i - ID_SLOT0) as usize;
                if self.slots.get(k).is_some_and(|s| s.is_some()) {
                    self.popup = Some(k);
                } else {
                    self.store_into(ctx, k);
                }
            }
            _ => {}
        }
    }

    fn rect(p: &Placed<Strip>) -> (i32, i32, u32, u32) {
        (p.x, p.y, p.item.width, p.item.height)
    }
}

impl BuRoom {
    fn draw_store(&self, canvas: &mut Canvas, hover: Option<u32>) {
        if let Some(b) = &self.store_ui.base {
            blit(canvas, b, 0, 0, 255);
        }
        for (i, slot) in self.slots.iter().enumerate() {
            if let (Some(s), Some(&(x, y))) = (slot, self.store_ui.thumb_pos.get(i)) {
                blit_part(canvas, &s.thumb, x, y, 255);
            }
        }
        for (k, &i) in self.output.iter().enumerate() {
            let at = self.store_ui.slot_pos.get(k);
            if let (Some(Some(s)), Some(&(x, y))) = (self.slots.get(i), at) {
                blit_part(canvas, &s.thumb, x, y, 255);
            }
        }
        for (id, b) in [
            (ID_OUTPUT, &self.store_ui.output),
            (ID_CLEAR, &self.store_ui.clear),
        ] {
            if let Some(b) = b {
                b.item
                    .draw(canvas, b.x, b.y, 1 + usize::from(hover == Some(id)), 255);
            }
        }
        if let Some(i) = self.popup {
            let (x, y, _, h) = self.popup_rect(i);
            if let Some(b) = &self.store_ui.menu_base {
                blit(canvas, b, x, y, 255);
            }
            if let Some(c) = self.store_ui.commands.first() {
                let top = y + (h as i32 - c.height as i32 * COMMANDS as i32) / 2;
                for (k, c) in self.store_ui.commands.iter().enumerate() {
                    let on = hover == Some(ID_CMD0 + k as u32);
                    c.draw(
                        canvas,
                        x,
                        top + k as i32 * c.height as i32,
                        1 + usize::from(on),
                        255,
                    );
                }
            }
        }
    }
}

impl Room for BuRoom {
    fn modal(&self) -> bool {
        true
    }

    fn hit(&self, x: i32, y: i32) -> Option<u32> {
        if self.sub == Sub::Voice {
            // The overlay's close button takes the place of the
            // menu, which sits at the same spot.
            let v = self.voice.as_ref()?;
            if v.close_hit(x, y) {
                return Some(ID_VOICE_CLOSE);
            }
            return v.hit(x, y).map(|h| ID_VOICE0 + h);
        }
        if self.sub == Sub::Data {
            if let Some(i) = self.popup {
                if let Some(k) = self.command_at(i, x, y) {
                    return Some(ID_CMD0 + k as u32);
                }
            }
        }
        for (i, m) in self.menu.iter().enumerate() {
            if let Some(m) = m {
                let r = Self::rect(m);
                if inside(x, y, r.0, r.1, r.2, r.3) {
                    return Some(i as u32);
                }
            }
        }
        match self.sub {
            Sub::Menu | Sub::Voice => None,
            Sub::Data => self.store_hit(x, y),
            Sub::Background => {
                for (i, t) in self.tabs.iter().enumerate() {
                    let r = Self::rect(t);
                    if inside(x, y, r.0, r.1, r.2, r.3) {
                        return Some(ID_TAB0 + i as u32);
                    }
                }
                self.thumb_pos
                    .iter()
                    .take(self.entries.len())
                    .position(|&(px, py)| {
                        inside(x, y, px, py, self.museum_thumb.0, self.museum_thumb.1)
                    })
                    .map(|i| ID_THUMB0 + i as u32)
            }
            Sub::Characters => self
                .icons
                .iter()
                .position(|p| {
                    let r = Self::rect(p);
                    inside(x, y, r.0, r.1, r.2, r.3)
                })
                .map(|i| ID_ICON0 + i as u32),
        }
    }

    fn click(&mut self, ctx: &mut ScreenCtx, id: u32) {
        if self.sub == Sub::Voice {
            if id == ID_VOICE_CLOSE {
                self.sub = Sub::Menu;
            } else if let (Some(v), Some(h)) = (self.voice.as_mut(), id.checked_sub(ID_VOICE0)) {
                v.click(ctx, h);
            }
            return;
        }
        if self.sub == Sub::Data && id >= ID_SLOT0 {
            return self.click_store(ctx, id);
        }
        self.popup = None;
        match id {
            ID_DATA => self.enter(ctx, Sub::Data),
            ID_VOICE => self.enter(ctx, Sub::Voice),
            ID_BACK => self.done = true,
            ID_BG => self.enter(ctx, Sub::Background),
            ID_BU => self.enter(ctx, Sub::Characters),
            i if (i as usize) < MENU.len() => {
                if !self.reported[i as usize] {
                    self.reported[i as usize] = true;
                    ctx.report(format!("museum bu: {} is not done", MENU[i as usize].1));
                }
            }
            i if (ID_TAB0..ID_TAB0 + 16).contains(&i) => {
                let p = (i - ID_TAB0) as usize;
                if p < self.tabs.len() && p != self.page {
                    self.page = p;
                    self.build_page(ctx);
                }
            }
            i if (ID_ICON0..ID_ICON0 + 16).contains(&i) => {
                self.toggle(ctx, (i - ID_ICON0) as usize)
            }
            i if i >= ID_THUMB0 => {
                let src = self
                    .entries
                    .get((i - ID_THUMB0) as usize)
                    .map(|e| e.1.clone());
                if let Some(s) = src {
                    self.set_backdrop(ctx, Some(s));
                }
            }
            _ => {}
        }
    }

    fn press(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) -> bool {
        match (self.sub, self.voice.as_mut()) {
            (Sub::Voice, Some(v)) => v.press(ctx, x, y),
            _ => false,
        }
    }

    fn drag(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) {
        if let (Sub::Voice, Some(v)) = (self.sub, self.voice.as_mut()) {
            v.drag(ctx, x, y);
        }
    }

    fn leave(&mut self, ctx: &mut ScreenCtx) {
        if let Some(v) = self.voice.as_mut() {
            v.leave(ctx);
        }
    }

    fn back(&mut self, _ctx: &mut ScreenCtx) -> bool {
        // The way back goes up one level and leaves the mode from the menu.
        self.popup = None;
        if self.sub == Sub::Menu {
            self.done = true;
        } else {
            self.sub = Sub::Menu;
        }
        true
    }

    fn finished(&self) -> bool {
        self.done
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>) {
        // The editor covers the museum's frame with its stage.
        self.paint_stage(canvas);
        if let (Sub::Voice, Some(v)) = (self.sub, &self.voice) {
            let room = hover
                .and_then(|h| h.checked_sub(ID_VOICE0))
                .filter(|_| hover != Some(ID_VOICE_CLOSE));
            v.draw_overlay(ctx, canvas, room, hover == Some(ID_VOICE_CLOSE));
            return;
        }
        match self.sub {
            Sub::Menu | Sub::Voice => {}
            Sub::Background => {
                if let Some(b) = &self.bg_base {
                    blit(canvas, b, 0, 0, 255);
                }
                for (i, t) in self.tabs.iter().enumerate() {
                    let frame = if i == self.page {
                        3
                    } else {
                        1 + usize::from(hover == Some(ID_TAB0 + i as u32))
                    };
                    t.item.draw(canvas, t.x, t.y, frame, 255);
                }
                for (i, (part, _)) in self.entries.iter().enumerate() {
                    let Some(&(x, y)) = self.thumb_pos.get(i) else {
                        break;
                    };
                    blit_part(canvas, part, x, y, 255);
                    if hover != Some(ID_THUMB0 + i as u32) {
                        fill(
                            canvas,
                            (x, y, self.museum_thumb.0 as i32, self.museum_thumb.1 as i32),
                            [0, 0, 0, 128],
                        );
                    }
                }
            }
            Sub::Data => self.draw_store(canvas, hover),
            Sub::Characters => {
                if let Some(b) = &self.bu_base {
                    blit(canvas, b, 0, 0, 255);
                }
                for (i, p) in self.icons.iter().enumerate() {
                    let frame = if self.shown.get(i) == Some(&true) {
                        3
                    } else {
                        1 + usize::from(hover == Some(ID_ICON0 + i as u32))
                    };
                    p.item.draw(canvas, p.x, p.y, frame, 255);
                }
            }
        }
        // The first frame of the menu pictures is a plain mask (Read); the
        // others are rest, pointer over and chosen.
        for (i, m) in self.menu.iter().enumerate() {
            let Some(m) = m else { continue };
            let chosen = matches!(
                (i as u32, self.sub),
                (ID_VOICE, Sub::Voice)
                    | (ID_BG, Sub::Background)
                    | (ID_BU, Sub::Characters)
                    | (ID_DATA, Sub::Data)
            );
            let frame = if chosen && m.item.len() > 3 {
                3
            } else {
                1 + usize::from(hover == Some(i as u32))
            };
            m.item.draw(canvas, m.x, m.y, frame, 255);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, pic_solid, strip_pic, vm_after, Rig};

    const LAYOUT: &str = r#"{
        main_menu: {
            setting_bgv: { name:"m", max_state:4, pos:[30, 0] }
            bg_select: { name:"m", max_state:4, pos:[0, 0] }
            setting_bu: { name:"m", max_state:4, pos:[10, 0] }
            edit_message: { name:"m", max_state:4, pos:[20, 0] }
            data_store: { name:"m", max_state:4, pos:[40, 0] }
            back_to_thumbs: { name:"b", max_state:3, pos:[90, 0] }
        }
        bg_select: {
            base: "base"
            page_select: [ [ { name:"t", max_state:4, pos:[0, 20] } ], [ { name:"t", max_state:4, pos:[0, 30] } ] ]
            thumb_pos: [ [40, 20], [80, 20] ]
        }
        setting_bu: {
            characters: [ { icon:{ name:"i", max_state:3, pos:[0, 60] } } ]
        }
        data_store: {
            base: "base"
            edit_command: {
                base: { name:"cb" }
                save: { name:"c", max_state:3 }
                load: { name:"c", max_state:3 }
                toslot: { name:"c", max_state:3 }
                output: { name:"o", max_state:3, pos:[0, 70] }
                clear: { name:"o", max_state:3, pos:[20, 70] }
            }
            thumb_pos: [ [40, 20], [60, 20], [40, 40] ]
            slot_pos: [ [0, 20], [0, 40] ]
        }
    }"#;

    fn rig() -> Rig {
        let mut r = Rig::new(
            vm_after(&[msg("x")], &[]),
            "[museum phase - bu]\n",
            (100, 80),
        );
        r.assets.add_script("museum_buex_layout", LAYOUT);
        r.assets.files.insert(
            "scene.dat".into(),
            "0,0,A,,bg1,bu1,la\n0,1,B,,bg2,lb\n1,0,C,,bg1,lc\n".into(),
        );
        r.assets.add_script(
            "bgv_layout",
            r#"{ overlay_mode: { base:"base", close:{ name:"b", max_state:3, pos:[90, 40] } }
                characters: [ { signature:"01"
                    view: { pos:[0, 50, 30, 10] interval:[0, 10] lines:2 }
                    list: { "a":"v1" "b":"v2" "c":"v3" } } ] }"#,
        );
        r.assets.add("m", strip_pic(10, 5, 4));
        r.assets.add("b", strip_pic(10, 5, 3));
        r.assets.add("t", strip_pic(10, 5, 4));
        r.assets.add("i", strip_pic(10, 5, 3));
        r.assets.add("base", pic_solid(100, 80, [0, 0, 0, 0]));
        r.assets.add("cb", pic_solid(20, 14, [9, 9, 9, 255]));
        r.assets.add("c", strip_pic(18, 4, 3));
        r.assets.add("o", strip_pic(10, 5, 3));
        r.assets.add("bg1", pic_solid(100, 80, [200, 0, 0, 255]));
        r.assets.add("bg2", pic_solid(100, 80, [0, 200, 0, 255]));
        r
    }

    #[test]
    fn the_menu_opens_the_screens_and_the_way_back_goes_up() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut room = BuRoom::open(&mut ctx).unwrap();
        assert!(room.modal());
        assert_eq!(room.hit(2, 2), Some(1));
        assert_eq!(room.hit(92, 2), Some(5));
        room.click(&mut ctx, ID_BG);
        assert_eq!(room.sub(), Sub::Background as usize);
        // Two background pictures (bg1 and bg2, once each) on the first
        // page; the thumbnails are the grid's first two slots.
        assert_eq!(room.entries.len(), 2);
        assert_eq!(room.hit(45, 25), Some(ID_THUMB0));
        assert_eq!(room.hit(5, 22), Some(ID_TAB0));
        room.click(&mut ctx, ID_THUMB0 + 1);
        let b = room.backdrop.as_ref().unwrap();
        assert!(b.rgba[0] == 0 && b.rgba[1] > 190 && b.rgba[2] == 0);
        // The way back first returns to the menu, then asks to leave.
        assert!(room.back(&mut ctx));
        assert_eq!(room.sub(), Sub::Menu as usize);
        assert!(!room.finished());
        assert!(room.back(&mut ctx));
        assert!(room.finished());
    }

    #[test]
    fn character_switches_and_entries_that_are_not_done() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut room = BuRoom::open(&mut ctx).unwrap();
        room.click(&mut ctx, ID_BU);
        assert_eq!(room.hit(2, 62), Some(ID_ICON0));
        room.click(&mut ctx, ID_ICON0);
        assert!(room.shown[0]);
        room.click(&mut ctx, ID_ICON0);
        assert!(!room.shown[0]);
        // The message editor is drawn but not done; it is reported once.
        room.click(&mut ctx, 3);
        room.click(&mut ctx, 3);
        let notes = ctx.take_notes();
        assert_eq!(notes.iter().filter(|n| n.contains("not done")).count(), 1);
        room.click(&mut ctx, ID_BACK);
        assert!(room.finished());
    }

    #[test]
    fn the_voice_setting_holds_the_voice_room_under_its_close_button() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut room = BuRoom::open(&mut ctx).unwrap();
        assert_eq!(room.hit(32, 2), Some(ID_VOICE));
        room.click(&mut ctx, ID_VOICE);
        assert_eq!(room.sub(), Sub::Voice as usize);
        // The menu is covered: the close button is at the back button.
        assert_eq!(room.hit(92, 42), Some(ID_VOICE_CLOSE));
        assert_eq!(room.hit(92, 2), None);
        // The first row of the list is the room's own id.
        let row = room.hit(5, 52).unwrap();
        assert!(row >= ID_VOICE0);
        room.click(&mut ctx, row);
        // The way back leaves the overlay first, then the mode.
        room.click(&mut ctx, ID_VOICE_CLOSE);
        assert_eq!(room.sub(), Sub::Menu as usize);
        assert!(!room.finished());
        // A game without the layout stays in the menu and says so.
        let mut r2 = rig();
        r2.assets.scripts.remove("bgv_layout");
        let mut ctx2 = r2.ctx();
        let mut room2 = BuRoom::open(&mut ctx2).unwrap();
        room2.click(&mut ctx2, ID_VOICE);
        assert_eq!(room2.sub(), Sub::Menu as usize);
    }

    fn store_rig(name: &str) -> (Rig, std::path::PathBuf) {
        let mut r = rig();
        let dir = std::env::temp_dir().join(format!("bsxx-bu-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        r.options.save_dir = Some(dir.clone());
        (r, dir)
    }

    #[test]
    fn the_data_store_keeps_an_arrangement_in_a_file_and_brings_it_back() {
        let (mut r, dir) = store_rig("file");
        let mut ctx = r.ctx();
        let mut room = BuRoom::open(&mut ctx).unwrap();
        // Choose a backdrop and a character, then open the store.
        room.click(&mut ctx, ID_BG);
        room.click(&mut ctx, ID_THUMB0 + 1);
        room.click(&mut ctx, ID_BU);
        room.click(&mut ctx, ID_ICON0);
        assert_eq!(room.hit(42, 2), Some(ID_DATA));
        room.click(&mut ctx, ID_DATA);
        assert_eq!(room.sub(), Sub::Data as usize);
        assert_eq!(room.hit(45, 25), Some(ID_SLOT0));
        assert_eq!(room.hit(65, 25), Some(ID_SLOT0 + 1));
        // An empty slot takes the state at once and writes its file.
        room.click(&mut ctx, ID_SLOT0);
        assert!(room.slots[0].is_some());
        let bytes = std::fs::read(dir.join("buex_ds00.dat")).unwrap();
        let len = room.thumb.0 as usize * room.thumb.1 as usize * 4;
        let file = bsxx_format::budata::BuStore::parse(&bytes, len).unwrap();
        assert_eq!(file.backdrop, [0, 0, 1, 0]);
        assert_eq!(file.characters[0].head, [1, 1, 0]);
        assert_eq!(file.to_bytes(), bytes);
        // Change the state, then load the slot through its menu.
        room.click(&mut ctx, ID_BU);
        room.click(&mut ctx, ID_ICON0);
        room.click(&mut ctx, ID_BG);
        room.click(&mut ctx, ID_THUMB0);
        room.click(&mut ctx, ID_DATA);
        assert!(!room.shown[0]);
        room.click(&mut ctx, ID_SLOT0);
        assert_eq!(room.popup, Some(0));
        // The menu sits under the slot; its second command loads.
        let (mx, my, _, mh) = room.popup_rect(0);
        assert_eq!((mx, my), (40, 20 + room.thumb.1 as i32));
        let top = my + (mh as i32 - 12) / 2;
        assert_eq!(room.hit(mx + 2, top + 4 + 1), Some(ID_CMD0 + 1));
        room.click(&mut ctx, ID_CMD0 + 1);
        assert!(room.popup.is_none());
        assert!(room.shown[0]);
        assert!(matches!(&room.backdrop_src, Some(Source::Picture(n)) if n == "bg2"));
        // A fresh room reads the same file back.
        let mut room2 = BuRoom::open(&mut ctx).unwrap();
        room2.click(&mut ctx, ID_DATA);
        assert!(room2.slots[0].is_some() && room2.slots[1].is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slots_are_set_for_output_and_cleared() {
        let (mut r, dir) = store_rig("output");
        let mut ctx = r.ctx();
        let mut room = BuRoom::open(&mut ctx).unwrap();
        room.click(&mut ctx, ID_DATA);
        for k in 0..3 {
            room.click(&mut ctx, ID_SLOT0 + k);
        }
        // Set slot 2 and slot 0 for the output (third command).
        for k in [2, 0] {
            room.click(&mut ctx, ID_SLOT0 + k);
            room.click(&mut ctx, ID_CMD0 + 2);
        }
        assert_eq!(room.output, vec![2, 0]);
        // An output place is hit only while it holds something.
        assert_eq!(room.hit(2, 22), Some(ID_OUT0));
        assert_eq!(room.hit(2, 42), Some(ID_OUT0 + 1));
        room.click(&mut ctx, ID_OUT0);
        assert_eq!(room.output, vec![0]);
        assert_eq!(room.hit(2, 42), None);
        // A click that is no command closes the menu and does nothing else.
        room.click(&mut ctx, ID_SLOT0);
        room.click(&mut ctx, ID_CLEAR);
        assert!(room.popup.is_none() && room.output == vec![0]);
        room.click(&mut ctx, ID_CLEAR);
        assert!(room.output.is_empty());
        // The image output is not done; it is said once.
        room.click(&mut ctx, ID_OUTPUT);
        room.click(&mut ctx, ID_OUTPUT);
        let n = ctx.take_notes();
        assert_eq!(n.iter().filter(|t| t.contains("image output")).count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_slot_file_that_does_not_parse_is_an_empty_slot() {
        let (mut r, dir) = store_rig("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("buex_ds01.dat"), b"not a store").unwrap();
        let mut ctx = r.ctx();
        let mut room = BuRoom::open(&mut ctx).unwrap();
        room.click(&mut ctx, ID_DATA);
        assert!(room.slots.iter().all(|s| s.is_none()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
