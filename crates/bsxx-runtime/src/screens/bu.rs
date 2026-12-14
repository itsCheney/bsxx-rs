//! The museum's bu mode: the standing picture editor.
//!
//! It is a stage (a backdrop and up to five characters) under a row of
//! menu buttons at the top. Done here: the background select (pictures to
//! use as the backdrop) and the placement of characters (a switch for each
//! of the five; the standing picture is the first outfit, pose and face of
//! the character, Guess) and the background voice setting, which is the
//! background voice room of the museum shown as an overlay (Read: the
//! editor starts the same layout object; its `overlay_mode` entry of
//! `bgv_layout` gives the base and a close button). The other two menu
//! entries (message editing, data store) are drawn but report that they are
//! not done.
//!
//! The layout comes from the brace file the `layout` key of
//! `[museum phase - bu]` names.

use super::bgv::BgvRoom;
use super::button::Strip;
use super::cg::{compose_variant, inside, layout_strip, merged_seen, picture_name, Placed, SLOTS};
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
const ID_BACK: u32 = 5;
const ID_TAB0: u32 = 0x40;
const ID_ICON0: u32 = 0x80;
const ID_THUMB0: u32 = 0x100;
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
    shown: [bool; CHARACTERS],
    figures: Vec<Option<Picture>>,
    size: (u32, u32),
    done: bool,
    reported: [bool; MENU.len()],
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
        // The pictures of the first two pages: the backgrounds that the
        // scene list uses for its thumbnails (Guess: the original's list is
        // not known).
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
            .map(|d| {
                let seen = merged_seen(&d, &ctx.options.cg_seen, &ctx.options.cg_seen_names);
                (Rc::new(d), seen)
            });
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
            voice: None,
            shown: [false; CHARACTERS],
            figures: (0..CHARACTERS).map(|_| None).collect(),
            size: (w, h),
            done: false,
            reported: [false; MENU.len()],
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
                Some(compose_variant(ctx, &dat, &images, self.size))
            }
        }
    }

    fn build_page(&mut self, ctx: &mut ScreenCtx) {
        self.entries.clear();
        for s in self.page_sources(self.page) {
            if let Some(c) = self.compose(ctx, &s) {
                self.entries
                    .push((scale_box(&c, super::cg::THUMB.0, super::cg::THUMB.1), s));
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
            _ => {}
        }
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

    fn rect(p: &Placed<Strip>) -> (i32, i32, u32, u32) {
        (p.x, p.y, p.item.width, p.item.height)
    }
}

impl Room for BuRoom {
    fn modal(&self) -> bool {
        true
    }

    fn hit(&self, x: i32, y: i32) -> Option<u32> {
        if self.sub == Sub::Voice {
            // Guess: the overlay's close button takes the place of the
            // menu, which sits at the same spot.
            let v = self.voice.as_ref()?;
            if v.close_hit(x, y) {
                return Some(ID_VOICE_CLOSE);
            }
            return v.hit(x, y).map(|h| ID_VOICE0 + h);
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
                        inside(x, y, px, py, super::cg::THUMB.0, super::cg::THUMB.1)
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
        match id {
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
                    self.backdrop = self.compose(ctx, &s);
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

    fn wheel(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32, delta: i32) {
        if let (Sub::Voice, Some(v)) = (self.sub, self.voice.as_mut()) {
            v.wheel(ctx, x, y, delta);
        }
    }

    fn leave(&mut self, ctx: &mut ScreenCtx) {
        if let Some(v) = self.voice.as_mut() {
            v.leave(ctx);
        }
    }

    fn back(&mut self, _ctx: &mut ScreenCtx) -> bool {
        // The way back goes up one level and leaves the mode from the menu.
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
                // Guess: shown characters stand side by side along the
                // bottom edge.
                let cx = canvas.width as i32 * slot / (n as i32 + 1);
                let x = cx - part.width as i32 / 2;
                let y = canvas.height as i32 - part.height as i32;
                blit_part(canvas, part, x, y, 255);
            }
        }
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
                            (x, y, super::cg::THUMB.0 as i32, super::cg::THUMB.1 as i32),
                            [0, 0, 0, 128],
                        );
                    }
                }
            }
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
        // others are rest, pointer over and chosen (Guess for the last).
        for (i, m) in self.menu.iter().enumerate() {
            let Some(m) = m else { continue };
            let chosen = matches!(
                (i as u32, self.sub),
                (ID_VOICE, Sub::Voice) | (ID_BG, Sub::Background) | (ID_BU, Sub::Characters)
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
}
