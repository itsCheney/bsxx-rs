//! The museum's scene mode: a gallery of the scenes the player has seen, and
//! the playlist of scenes to replay.
//!
//! The list comes from `scene.dat` (see `bsxx_format::scenedat`); which
//! scenes are unlocked comes from the seen flags (one byte per line of the
//! list), which the session keeps (see `Session::mark_scene`). A click on a scene either plays it now or adds it to the playlist,
//! as the two switches at the top say. A replay is the ordinary script run
//! from the label of the scene's name (the script has one such label for
//! every line of `scene.dat`); the session does that (see
//! [`ScreenResult::Replay`]).

use super::button::Strip;
use super::cg::{draw_base, inside, picture_name, strip_entry, Placed, PAGE_ICONS, SLOTS, THUMB};
use super::draw::{draw_number, fill, scale_box};
use super::museum::Room;
use super::{DrawCtx, ScreenCtx, ScreenResult};
use crate::bustup;
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{load_picture, Part, Picture};
use bsxx_format::scenedat::SceneDat;
use std::collections::HashMap;
use std::rc::Rc;

/// Pages of the scene gallery (Read: twelve tabs).
pub const PAGES: usize = 12;
/// Playlists of the overlay (Read: one for each page button; the add
/// path has no size limit).
pub const PLAYLISTS: usize = 10;

/// Hit ids of the gallery (the numbers of the original's hit table).
pub const HIT_NOW: u32 = 0x3c;
pub const HIT_ADD: u32 = 0x3d;
pub const HIT_LIST: u32 = 0x3e;
pub const HIT_PAGE0: u32 = 0x40;
/// Ids of the overlay, which has its own table in the original.
const OV_PLAY: u32 = 0x80;
const OV_CLOSE: u32 = 0x81;
const OV_PAGE0: u32 = 0x90;
const OV_SLOT0: u32 = 0x100;

/// The pictures of a scene drawn over each other and scaled to a thumbnail.
fn make_thumb(ctx: &mut ScreenCtx, images: &[String]) -> Option<Part> {
    let (w, h) = ctx.size;
    let mut canvas = Canvas::new(w, h);
    let mut any = false;
    // The background of the scene colours its characters.
    let tint = images.first().map_or((0, 0), |n| {
        crate::tint::of_background(ctx.cfg, picture_name(n))
    });
    for (n, name) in images.iter().enumerate() {
        if bustup::is_bustup_name(name) {
            // A character as the scene shows it (Read: loaded as kind 3).
            let (eyes, stages) = bustup::cfg_counts(ctx.cfg);
            let base = bustup::Options::default();
            let opts = bustup::Options {
                eye_frames: eyes.unwrap_or(base.eye_frames),
                outfit_stages: stages.unwrap_or(base.outfit_stages),
                start_stage: ctx.options.dress.start_stage(name),
                ..base
            };
            let set = bustup::build_bustup(ctx.assets, name, &opts);
            if let Some(p) = set.map(|b| b.render_tinted(0, tint)) {
                blit(&mut canvas, &p, 0, 0, 255);
                any = true;
            } else {
                ctx.report(format!("scene picture not found: {name:?}"));
            }
        } else if let Some(p) = load_picture(ctx.assets, picture_name(name), w, h) {
            blit(&mut canvas, &p, 0, 0, 255);
            any = true;
        } else if n + 1 < images.len() {
            // The last one is the caption, which some games do not ship.
            ctx.report(format!("scene picture not found: {name:?}"));
        }
    }
    any.then(|| scale_box(&canvas, THUMB.0, THUMB.1))
}

/// The overlay's look.
struct Overlay {
    base: Option<Picture>,
    play: Option<Placed<Strip>>,
    close: Option<Placed<Strip>>,
    pages: Vec<Placed<Strip>>,
    bar: Option<Placed<Strip>>,
    /// Origin and cell size of the thumbnails, and how many fit in a row.
    cell: (i32, i32, i32, i32),
    per_row: usize,
    slots: usize,
}

pub struct SceneGallery {
    dat: Rc<SceneDat>,
    seen: Vec<u8>,
    under: Option<Picture>,
    base: Option<Picture>,
    tabs: Vec<Placed<Strip>>,
    percent: Option<(Strip, i32, i32, i32)>,
    pos: Vec<(i32, i32)>,
    now: Option<Placed<Strip>>,
    add: Option<Placed<Strip>>,
    list: Option<Placed<Strip>>,
    overlay: Option<Overlay>,
    /// Whether the overlay is open.
    open: bool,
    /// Thumbnails by scene (position in the list).
    thumbs: HashMap<usize, Part>,
}

impl SceneGallery {
    /// Loads the settings, `scene.dat` and the seen flags. `None` (with a
    /// report) when the game has no usable `scene.dat`.
    pub fn open(ctx: &mut ScreenCtx) -> Option<SceneGallery> {
        let sec = ctx.cfg?.section("museum phase - scene")?;
        let Some(bytes) = ctx.assets.file("scene.dat") else {
            ctx.report("museum: no scene.dat");
            return None;
        };
        let dat = match SceneDat::parse(&bytes) {
            Ok(d) => d,
            Err(e) => {
                ctx.report(format!("museum: scene.dat: {e}"));
                return None;
            }
        };
        let seen = ctx.options.scene_seen.clone();
        let (w, h) = ctx.size;
        let pic = |ctx: &mut ScreenCtx, key: &str| {
            sec.get(key).and_then(|n| load_picture(ctx.assets, n, w, h))
        };
        let (under, base) = (pic(ctx, "under base"), pic(ctx, "base"));
        let tabs = (0..PAGE_ICONS * 2)
            .map_while(|i| strip_entry(ctx, sec, &format!("page icon{i}")))
            .collect();
        let percent = strip_entry(ctx, sec, "percent number").map(|f| {
            let space = sec
                .int_list("percent number space")
                .first()
                .copied()
                .flatten()
                .unwrap_or(0) as i32;
            (f.item, f.x, f.y, space)
        });
        let pos = (0..SLOTS)
            .map_while(|i| {
                let v = sec.int_list(&format!("thumb{i} pos"));
                Some((
                    v.first().copied().flatten()? as i32,
                    v.get(1).copied().flatten()? as i32,
                ))
            })
            .collect();
        let overlay = ctx.cfg.and_then(|c| c.section("scene playlist")).map(|s| {
            let ints = s.int_list("thumb");
            let n = |i: usize| ints.get(i).copied().flatten().unwrap_or(0) as i32;
            Overlay {
                base: s
                    .get("base")
                    .and_then(|n| load_picture(ctx.assets, n, w, h)),
                play: strip_entry(ctx, s, "play button"),
                close: strip_entry(ctx, s, "close button"),
                pages: (0..10)
                    .map_while(|i| strip_entry(ctx, s, &format!("page button{i}")))
                    .collect(),
                bar: strip_entry(ctx, s, "scroll bar"),
                cell: (n(0), n(1), n(2).max(1), n(3).max(1)),
                per_row: s.int("thumb x count").unwrap_or(7).max(1) as usize,
                slots: s.int("slot max").unwrap_or(42).max(1) as usize,
            }
        });
        let mut g = SceneGallery {
            dat: Rc::new(dat),
            seen,
            under,
            base,
            tabs,
            percent,
            pos,
            now: strip_entry(ctx, sec, "play now"),
            add: strip_entry(ctx, sec, "add playlist"),
            list: strip_entry(ctx, sec, "playlist button"),
            overlay,
            open: false,
            thumbs: HashMap::new(),
        };
        g.resolve_playlist(ctx);
        let page = ctx.options.museum.scene_page.min(g.page_count().max(1) - 1);
        ctx.options.museum.scene_page = page;
        g.build_page(ctx);
        // Scenes already in the playlist need their thumbnails too.
        let queued: Vec<usize> = ctx.options.museum.playlist.concat();
        for i in queued {
            g.ensure_thumb(ctx, i);
        }
        Some(g)
    }

    /// Turns the playlist items of a loaded common file into positions of
    /// the scene list. Items of a scene that is not in the list are dropped
    /// (the original keeps the items as they are and shows no thumbnail for
    /// a scene it cannot find; dropping them is the runtime's choice).
    fn resolve_playlist(&self, ctx: &mut ScreenCtx) {
        let mem = &mut ctx.options.museum;
        if mem.playlist_ready {
            return;
        }
        let mut keys = std::mem::take(&mut mem.playlist_keys);
        keys.resize(PLAYLISTS, Vec::new());
        mem.playlist = vec![Vec::new(); PLAYLISTS];
        mem.playlist_keys = vec![Vec::new(); PLAYLISTS];
        for (n, list) in keys.into_iter().enumerate() {
            for k in list {
                let found = self
                    .dat
                    .scenes
                    .iter()
                    .position(|s| s.page as u32 == k[0] && s.index as u32 == k[1]);
                if let Some(i) = found {
                    mem.playlist[n].push(i);
                    mem.playlist_keys[n].push(k);
                }
            }
        }
        mem.playlist_ready = true;
    }

    pub fn page_count(&self) -> usize {
        self.dat.page_count().min(self.tabs.len().max(1)).min(PAGES)
    }

    fn page(&self, ctx_page: usize) -> Vec<usize> {
        self.dat.page(ctx_page)
    }

    /// Whether the scene (position in the list) is unlocked.
    pub fn seen(&self, scene: usize) -> bool {
        self.seen.get(scene).is_some_and(|&b| b != 0)
    }

    fn ensure_thumb(&mut self, ctx: &mut ScreenCtx, scene: usize) {
        if self.thumbs.contains_key(&scene) || !self.seen(scene) {
            return;
        }
        let Some(s) = self.dat.scenes.get(scene) else {
            return;
        };
        let images = s.images.clone();
        if let Some(p) = make_thumb(ctx, &images) {
            self.thumbs.insert(scene, p);
        }
    }

    fn build_page(&mut self, ctx: &mut ScreenCtx) {
        for scene in self.page(ctx.options.museum.scene_page) {
            self.ensure_thumb(ctx, scene);
        }
    }

    /// The scene in a slot of the page.
    fn slot_scene(&self, page: usize, slot: usize) -> Option<usize> {
        self.page(page).get(slot).copied().filter(|_| slot < SLOTS)
    }

    fn overlay_slot_at(&self, x: i32, y: i32) -> Option<usize> {
        let o = self.overlay.as_ref()?;
        let (ox, oy, cw, ch) = o.cell;
        if x < ox || y < oy {
            return None;
        }
        let (col, row) = (((x - ox) / cw) as usize, ((y - oy) / ch) as usize);
        let slot = row * o.per_row + col;
        (col < o.per_row && slot < o.slots).then_some(slot)
    }

    /// The first row of the shown list that can be at the top: the last
    /// row still fills the window from its top row on.
    fn max_row(&self, queued: usize) -> usize {
        let Some(o) = &self.overlay else { return 0 };
        let rows = queued.div_ceil(o.per_row);
        rows.saturating_sub(o.slots.div_ceil(o.per_row))
    }

    fn draw_overlay(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>) {
        let Some(o) = &self.overlay else { return };
        let mem = &ctx.options.museum;
        if let Some(b) = &o.base {
            blit(canvas, b, 0, 0, 255);
        }
        let btn = |canvas: &mut Canvas, p: &Option<Placed<Strip>>, id: u32| {
            if let Some(p) = p {
                p.item
                    .draw(canvas, p.x, p.y, usize::from(hover == Some(id)), 255);
            }
        };
        btn(canvas, &o.play, OV_PLAY);
        btn(canvas, &o.close, OV_CLOSE);
        let list = mem.playlist_list.min(PLAYLISTS - 1);
        let empty = Vec::new();
        let queue = mem.playlist.get(list).unwrap_or(&empty);
        let first = mem.playlist_row.min(self.max_row(queue.len())) * o.per_row;
        for (i, p) in o.pages.iter().enumerate() {
            let frame = if i == list {
                2
            } else {
                usize::from(hover == Some(OV_PAGE0 + i as u32))
            };
            p.item.draw(canvas, p.x, p.y, frame, 255);
        }
        if let Some(b) = &o.bar {
            b.item.draw(canvas, b.x, b.y, 0, 255);
        }
        let (ox, oy, cw, ch) = o.cell;
        for slot in 0..o.slots {
            let Some(&scene) = queue.get(first + slot) else {
                break;
            };
            let (x, y) = (
                ox + (slot % o.per_row) as i32 * cw,
                oy + (slot / o.per_row) as i32 * ch,
            );
            if let Some(t) = self.thumbs.get(&scene) {
                blit_part(canvas, t, x, y, 255);
                if hover != Some(OV_SLOT0 + slot as u32) {
                    fill(
                        canvas,
                        (x, y, THUMB.0 as i32, THUMB.1 as i32),
                        [0, 0, 0, 128],
                    );
                }
            }
        }
    }
}

impl Room for SceneGallery {
    fn modal(&self) -> bool {
        self.open
    }

    fn wheel(&mut self, ctx: &mut ScreenCtx, _x: i32, _y: i32, delta: i32) {
        if !self.open {
            return;
        }
        let mem = &mut ctx.options.museum;
        let list = mem.playlist_list.min(PLAYLISTS - 1);
        let len = mem.playlist.get(list).map_or(0, Vec::len);
        let row = mem.playlist_row.min(self.max_row(len)) as i64;
        let to = (row - i64::from(delta.signum())).clamp(0, self.max_row(len) as i64);
        mem.playlist_row = to as usize;
    }

    fn hit(&self, x: i32, y: i32) -> Option<u32> {
        if self.open {
            let o = self.overlay.as_ref()?;
            let on = |p: &Option<Placed<Strip>>| {
                p.as_ref()
                    .is_some_and(|p| inside(x, y, p.x, p.y, p.item.width, p.item.height))
            };
            if on(&o.close) {
                return Some(OV_CLOSE);
            }
            if on(&o.play) {
                return Some(OV_PLAY);
            }
            for (i, p) in o.pages.iter().enumerate() {
                if inside(x, y, p.x, p.y, p.item.width, p.item.height) {
                    return Some(OV_PAGE0 + i as u32);
                }
            }
            return self.overlay_slot_at(x, y).map(|s| OV_SLOT0 + s as u32);
        }
        for (i, t) in self.tabs.iter().enumerate().take(self.page_count()) {
            if inside(x, y, t.x, t.y, t.item.width, t.item.height) {
                return Some(HIT_PAGE0 + i as u32);
            }
        }
        for (id, p) in [
            (HIT_NOW, &self.now),
            (HIT_ADD, &self.add),
            (HIT_LIST, &self.list),
        ] {
            if p.as_ref()
                .is_some_and(|p| inside(x, y, p.x, p.y, p.item.width, p.item.height))
            {
                return Some(id);
            }
        }
        for (slot, &(px, py)) in self.pos.iter().enumerate() {
            if inside(x, y, px, py, THUMB.0, THUMB.1) {
                return Some(slot as u32);
            }
        }
        None
    }

    fn click(&mut self, ctx: &mut ScreenCtx, id: u32) {
        let mem_page = ctx.options.museum.scene_page;
        if self.open {
            let per_row = self.overlay.as_ref().map_or(7, |o| o.per_row);
            let list = ctx.options.museum.playlist_list.min(PLAYLISTS - 1);
            ctx.options.museum.playlist.resize(PLAYLISTS, Vec::new());
            ctx.options
                .museum
                .playlist_keys
                .resize(PLAYLISTS, Vec::new());
            let len = ctx.options.museum.playlist[list].len();
            let first = ctx.options.museum.playlist_row.min(self.max_row(len)) * per_row;
            match id {
                OV_CLOSE => self.open = false,
                OV_PLAY => {
                    let labels: Vec<String> = ctx.options.museum.playlist[list]
                        .iter()
                        .filter_map(|&i| self.dat.scenes.get(i).map(|s| s.name.clone()))
                        .collect();
                    if !labels.is_empty() {
                        ctx.close(ScreenResult::Replay(labels));
                    }
                }
                i if (OV_PAGE0..OV_PAGE0 + 10).contains(&i) => {
                    let p = (i - OV_PAGE0) as usize;
                    if p != list {
                        ctx.options.museum.playlist_list = p;
                        ctx.options.museum.playlist_row = 0;
                    }
                }
                i if i >= OV_SLOT0 => {
                    // A click on a queued scene takes it out of the list.
                    let at = first + (i - OV_SLOT0) as usize;
                    if at < len {
                        ctx.options.museum.playlist[list].remove(at);
                        ctx.options.museum.playlist_keys[list].remove(at);
                    }
                }
                _ => {}
            }
            return;
        }
        match id {
            HIT_NOW => ctx.options.museum.scene_add = false,
            HIT_ADD => ctx.options.museum.scene_add = true,
            HIT_LIST => {
                if self.overlay.is_some() {
                    self.open = true;
                }
            }
            i if i >= HIT_PAGE0 && ((i - HIT_PAGE0) as usize) < self.page_count() => {
                ctx.options.museum.scene_page = (i - HIT_PAGE0) as usize;
                self.build_page(ctx);
            }
            slot if (slot as usize) < SLOTS => {
                let Some(scene) = self.slot_scene(mem_page, slot as usize) else {
                    return;
                };
                if !self.seen(scene) {
                    return;
                }
                if ctx.options.museum.scene_add {
                    let mem = &mut ctx.options.museum;
                    mem.playlist.resize(PLAYLISTS, Vec::new());
                    mem.playlist_keys.resize(PLAYLISTS, Vec::new());
                    let list = mem.playlist_list.min(PLAYLISTS - 1);
                    let s = &self.dat.scenes[scene];
                    mem.playlist[list].push(scene);
                    mem.playlist_keys[list].push([s.page as u32, s.index as u32, 0]);
                    self.ensure_thumb(ctx, scene);
                } else if let Some(s) = self.dat.scenes.get(scene) {
                    ctx.close(ScreenResult::Replay(vec![s.name.clone()]));
                }
            }
            _ => {}
        }
    }

    fn back(&mut self, _ctx: &mut ScreenCtx) -> bool {
        // The way back closes the overlay first.
        std::mem::take(&mut self.open)
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>) {
        if self.open {
            self.draw_overlay(ctx, canvas, hover);
            return;
        }
        let mem = &ctx.options.museum;
        if let Some(p) = &self.under {
            blit(canvas, p, 0, 0, 255);
        }
        if let Some(p) = &self.base {
            let entries = self.page(mem.scene_page).len().min(SLOTS);
            draw_base(canvas, p, self.pos.len(), entries);
        }
        for (i, t) in self.tabs.iter().enumerate().take(self.page_count()) {
            let frame = if i == mem.scene_page {
                2
            } else {
                usize::from(hover == Some(HIT_PAGE0 + i as u32))
            };
            t.item.draw(canvas, t.x, t.y, frame, 255);
        }
        // The two switches show the chosen one on the third frame.
        for (id, p, on) in [
            (HIT_NOW, &self.now, !mem.scene_add),
            (HIT_ADD, &self.add, mem.scene_add),
        ] {
            if let Some(p) = p {
                let frame = if on {
                    2
                } else {
                    usize::from(hover == Some(id))
                };
                p.item.draw(canvas, p.x, p.y, frame, 255);
            }
        }
        if let Some(p) = &self.list {
            let frame = usize::from(hover == Some(HIT_LIST));
            p.item.draw(canvas, p.x, p.y, frame, 255);
        }
        if let Some((strip, x, y, space)) = &self.percent {
            draw_number(
                canvas,
                strip,
                self.dat.percent(&self.seen),
                3,
                *x,
                *y,
                *space,
            );
        }
        for slot in 0..SLOTS {
            let Some(scene) = self.slot_scene(mem.scene_page, slot) else {
                break;
            };
            let (Some(part), Some(&(x, y))) = (self.thumbs.get(&scene), self.pos.get(slot)) else {
                // A locked slot draws nothing.
                continue;
            };
            blit_part(canvas, part, x, y, 255);
            if hover != Some(slot as u32) {
                fill(
                    canvas,
                    (x, y, THUMB.0 as i32, THUMB.1 as i32),
                    [0, 0, 0, 128],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, pic_solid, strip_pic, vm_after, Rig};
    use crate::screens::{ScreenStep, SlotsView};

    const DAT: &str = "0,0,S1,,pa,pb,label_a\n0,1,S2,,pb,label_b\n1,0,S3,,pa,label_c\n";

    fn rig() -> Rig {
        let cfg =
            "[museum phase - scene]\npage icon0 = tab, 3, 0, 30\npage icon1 = tab, 3, 0, 36\n\
                   thumb0 pos = 0, 0\nthumb1 pos = 130, 0\n\
                   play now = now, 3, 0, 60\nadd playlist = add, 3, 20, 60\n\
                   playlist button = lst, 2, 40, 60\n\
                   [scene playlist]\nplay button = play, 2, 0, 0\nclose button = close, 2, 90, 0\n\
                   thumb = 0, 10, 135, 103\nthumb x count = 2\nslot max = 4\n\
                   page button0 = pg, 3, 0, 80\npage button1 = pg, 3, 0, 90\n";
        let mut r = Rig::new(vm_after(&[msg("x")], &[]), cfg, (300, 100));
        r.assets.files.insert("scene.dat".into(), DAT.into());
        r.assets.add("pa", pic_solid(300, 100, [200, 0, 0, 255]));
        r.assets.add("pb", pic_solid(300, 100, [0, 200, 0, 255]));
        for n in ["tab", "now", "add", "pg"] {
            r.assets.add(n, strip_pic(10, 5, 3));
        }
        for n in ["lst", "play", "close"] {
            r.assets.add(n, strip_pic(10, 5, 2));
        }
        r
    }

    #[test]
    fn locked_scenes_draw_nothing_and_play_now_asks_for_a_replay() {
        let mut r = rig();
        r.options.scene_seen = vec![0, 1, 0];
        let mut ctx = r.ctx();
        let mut g = SceneGallery::open(&mut ctx).unwrap();
        // The first slot (S1) is locked, the second (S2) is seen.
        assert!(!g.seen(0) && g.seen(1));
        assert_eq!(g.hit(5, 5), Some(0));
        assert_eq!(g.hit(135, 5), Some(1));
        assert_eq!(g.hit(5, 32), Some(HIT_PAGE0));
        assert_eq!(g.hit(5, 62), Some(HIT_NOW));
        assert_eq!(g.hit(25, 62), Some(HIT_ADD));
        assert_eq!(g.hit(45, 62), Some(HIT_LIST));
        let mut canvas = Canvas::new(300, 100);
        let opts = ctx.options.clone();
        let dctx = DrawCtx {
            now_ms: 0,
            size: (300, 100),
            cfg: None,
            ui: None,
            options: &opts,
            vm: &*ctx.vm,
        };
        g.draw(&dctx, &mut canvas, None);
        let alpha = |x: usize, y: usize| canvas.rgba[(y * 300 + x) * 4 + 3];
        assert_eq!(alpha(10, 10), 0);
        assert!(alpha(140, 10) > 0);
        g.click(&mut ctx, 0);
        assert!(ctx.take_request().is_none());
        g.click(&mut ctx, 1);
        match ctx.take_request() {
            Some(ScreenStep::Close(ScreenResult::Replay(l))) => assert_eq!(l, ["S2"]),
            _ => panic!("no replay"),
        }
        let _ = SlotsView::default();
    }

    #[test]
    fn adding_queues_scenes_and_the_overlay_plays_or_removes_them() {
        let mut r = rig();
        r.options.scene_seen = vec![1, 1, 1];
        let mut ctx = r.ctx();
        let mut g = SceneGallery::open(&mut ctx).unwrap();
        g.click(&mut ctx, HIT_ADD);
        g.click(&mut ctx, 0);
        g.click(&mut ctx, 1);
        assert!(ctx.take_request().is_none());
        assert_eq!(ctx.options.museum.playlist[0], [0, 1]);
        // The second page holds the third scene.
        g.click(&mut ctx, HIT_PAGE0 + 1);
        g.click(&mut ctx, 0);
        assert_eq!(ctx.options.museum.playlist[0], [0, 1, 2]);
        // The overlay takes the pointer and its first slot removes a scene.
        g.click(&mut ctx, HIT_LIST);
        assert!(g.modal());
        assert_eq!(g.hit(95, 2), Some(OV_CLOSE));
        assert_eq!(g.hit(5, 15), Some(OV_SLOT0));
        assert_eq!(g.hit(140, 15), Some(OV_SLOT0 + 1));
        g.click(&mut ctx, OV_SLOT0);
        assert_eq!(ctx.options.museum.playlist[0], [1, 2]);
        g.click(&mut ctx, OV_PLAY);
        match ctx.take_request() {
            Some(ScreenStep::Close(ScreenResult::Replay(l))) => {
                assert_eq!(l, ["S2", "S3"])
            }
            _ => panic!("no replay"),
        }
        // The way back closes the overlay and only then the museum.
        assert!(g.back(&mut ctx));
        assert!(!g.back(&mut ctx));
    }

    #[test]
    fn each_page_button_is_a_list_of_its_own_and_adds_go_to_the_shown_one() {
        let mut r = rig();
        r.options.scene_seen = vec![1, 1, 1];
        let mut ctx = r.ctx();
        let mut g = SceneGallery::open(&mut ctx).unwrap();
        g.click(&mut ctx, HIT_ADD);
        g.click(&mut ctx, 0);
        g.click(&mut ctx, HIT_LIST);
        assert_eq!(g.hit(5, 80), Some(OV_PAGE0));
        assert_eq!(g.hit(5, 90), Some(OV_PAGE0 + 1));
        g.click(&mut ctx, OV_PAGE0 + 1);
        assert_eq!(ctx.options.museum.playlist_list, 1);
        // Back on the scene page, the add lands in the second list.
        assert!(g.back(&mut ctx));
        g.click(&mut ctx, 1);
        let lists = &ctx.options.museum.playlist;
        assert_eq!(
            (lists[0].as_slice(), lists[1].as_slice()),
            (&[0][..], &[1][..])
        );
        assert_eq!(ctx.options.museum.playlist_keys[1], [[0, 1, 0]]);
    }

    #[test]
    fn the_playlist_keeps_scene_keys_and_comes_back_from_them() {
        let mut r = rig();
        r.options.scene_seen = vec![1, 1, 1];
        let mut ctx = r.ctx();
        // A queue that was read from a file: the second and third scene
        // (page 0 position 1, page 1 position 0) and one that is unknown.
        ctx.options.museum.playlist_keys = vec![vec![[0, 1, 0], [9, 9, 0], [1, 0, 4]]];
        ctx.options.museum.playlist_ready = false;
        let mut g = SceneGallery::open(&mut ctx).unwrap();
        assert_eq!(ctx.options.museum.playlist[0], [1, 2]);
        assert_eq!(ctx.options.museum.playlist_keys[0], [[0, 1, 0], [1, 0, 4]]);
        // Adding writes the key of the scene; removing takes it out.
        g.click(&mut ctx, HIT_ADD);
        g.click(&mut ctx, 0);
        assert_eq!(ctx.options.museum.playlist[0], [1, 2, 0]);
        assert_eq!(ctx.options.museum.playlist_keys[0][2], [0, 0, 0]);
        g.click(&mut ctx, HIT_LIST);
        g.click(&mut ctx, OV_SLOT0);
        assert_eq!(ctx.options.museum.playlist[0], [2, 0]);
        assert_eq!(ctx.options.museum.playlist_keys[0], [[1, 0, 4], [0, 0, 0]]);
    }
}
