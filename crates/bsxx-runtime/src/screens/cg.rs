//! The CG gallery (the museum's CG mode) and the CG viewer.
//!
//! The list comes from `cg.dat` (see `bsxx_format::cgdat`); which pictures
//! are unlocked comes from the seen flags of `common.dat`, one byte per name
//! of the list, plus the names the script marked since (opcode 0x25).

use super::button::Strip;
use super::config::{FX_AHE, FX_ALL, FX_CUTIN, FX_JERK, FX_STEAM, FX_UNDER_HAIR};
use super::draw::{draw_number, fill, scale_box};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{load_picture, Part, Picture};
use bsxx_format::cfg::Section;
use bsxx_format::cgdat::CgDat;
use std::rc::Rc;

/// Slots of a page and the grid they sit in (the keys `thumb0 pos` to
/// `thumb35 pos` of the game).
pub const SLOTS: usize = 36;
/// Size of a thumbnail picture; the cell around it is 130 x 98 (Read).
pub const THUMB: (u32, u32) = (128, 96);
/// The pages of the gallery tabs.
pub const PAGE_ICONS: usize = 6;

/// A picture with a place.
pub struct Placed<T> {
    pub item: T,
    pub x: i32,
    pub y: i32,
}

/// Draws the `base` picture of a museum page. When it is a set of slot
/// frames (every part is about one cell big, part `n` belonging to slot
/// `n`), only the frames of the slots that have an entry are drawn, so no
/// empty frame follows the last entry. Any other base is drawn whole.
pub fn draw_base(canvas: &mut Canvas, base: &Picture, entries: usize) {
    let frames = base.parts.len() > 1
        && base
            .parts
            .iter()
            .all(|p| p.width <= THUMB.0 + 16 && p.height <= THUMB.1 + 16);
    if !frames {
        blit(canvas, base, 0, 0, 255);
        return;
    }
    for part in base.parts.iter().take(entries) {
        blit_part(canvas, part, part.x, part.y, 255);
    }
}

/// The seen flags: the saved bytes with the names marked since turned on.
pub fn merged_seen(dat: &CgDat, saved: &[u8], marked: &[String]) -> Vec<u8> {
    let mut seen = saved.to_vec();
    seen.resize(dat.names.len().max(seen.len()), 0);
    for m in marked {
        if let Some(i) = dat.name_index(m) {
            seen[i] = 1;
        }
    }
    seen
}

/// The picture name of a list entry: anything from a `:` on is a tag and not
/// part of the name. Read: the tag picks the class of the layer the picture
/// is loaded into (`:s` steam, `:c` cut-in, `:cs` cut-in with steam, `:j`
/// the class of kind 0x12); the picture is the one without the tag, drawn at
/// the origin. The animation of those classes is not done.
pub fn picture_name(entry: &str) -> &str {
    entry.split(':').next().unwrap_or(entry)
}

/// Draws the pictures of a variant over each other on a canvas.
pub fn compose_variant(
    ctx: &mut ScreenCtx,
    dat: &CgDat,
    images: &[u16],
    size: (u32, u32),
) -> Canvas {
    let mut canvas = Canvas::new(size.0, size.1);
    for &i in images {
        let Some(name) = dat.names.get(i as usize) else {
            continue;
        };
        // A name starting with `*` always counts as seen; the picture is the
        // name without the star (Read: the name getter of the list skips it).
        let name = name.strip_prefix('*').unwrap_or(name);
        match load_picture(ctx.assets, picture_name(name), size.0, size.1) {
            Some(p) => blit(&mut canvas, &p, 0, 0, 255),
            None => ctx.report(format!("cg picture not found: {name:?}")),
        }
    }
    canvas
}

/// The name of the thumbnail cache file of a slot, from the cfg's pattern
/// (`cg_thumb%d_%d`: page, then index).
pub fn thumb_name(pattern: &str, page: usize, index: usize) -> String {
    let mut out = String::new();
    let mut args = [page, index].into_iter();
    let mut rest = pattern;
    while let Some(at) = rest.find("%d") {
        out.push_str(&rest[..at]);
        out.push_str(&args.next().unwrap_or(0).to_string());
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

/// The gallery's state and look. The museum screen owns it and calls it.
pub struct Gallery {
    pub dat: Rc<CgDat>,
    pub seen: Rc<Vec<u8>>,
    pub page: usize,
    under: Option<Picture>,
    base: Option<Picture>,
    /// Page tabs, three frames each: normal, hover, current.
    tabs: Vec<Placed<Strip>>,
    percent: Option<(Strip, i32, i32, i32)>,
    thumb_pattern: String,
    pos: Vec<(i32, i32)>,
    numbers: Option<(Strip, i32, i32, i32)>,
    /// The thumbnails of the page by slot.
    thumbs: Vec<Option<Part>>,
}

impl Gallery {
    /// Loads the settings, `cg.dat` and the seen flags. `None` (with a
    /// report) when the game has no usable `cg.dat`.
    pub fn open(ctx: &mut ScreenCtx) -> Option<Gallery> {
        let sec = ctx.cfg?.section("museum phase - cg")?;
        let Some(bytes) = ctx.assets.file("cg.dat") else {
            ctx.report("museum: no cg.dat");
            return None;
        };
        let dat = match CgDat::parse(&bytes) {
            Ok(d) => d,
            Err(e) => {
                ctx.report(format!("museum: cg.dat: {e}"));
                return None;
            }
        };
        let seen = merged_seen(&dat, &ctx.options.cg_seen, &ctx.options.cg_seen_names);
        let (w, h) = ctx.size;
        let pic = |ctx: &mut ScreenCtx, key: &str| {
            sec.get(key).and_then(|n| load_picture(ctx.assets, n, w, h))
        };
        let (under, base) = (pic(ctx, "under base"), pic(ctx, "base"));
        let tabs = (0..PAGE_ICONS)
            .map_while(|i| {
                let key = format!("page icon{i}");
                strip_entry(ctx, sec, &key)
            })
            .collect();
        let digits = |ctx: &mut ScreenCtx, key: &str, space_key: &str| {
            let f = strip_entry(ctx, sec, key)?;
            let space = sec
                .int_list(space_key)
                .first()
                .copied()
                .flatten()
                .unwrap_or(0) as i32;
            Some((f.item, f.x, f.y, space))
        };
        let percent = digits(ctx, "percent number", "percent number space");
        let numbers = digits(ctx, "thumb number", "thumb number space");
        let pos = (0..SLOTS)
            .map_while(|i| {
                let v = sec.int_list(&format!("thumb{i} pos"));
                Some((
                    v.first().copied().flatten()? as i32,
                    v.get(1).copied().flatten()? as i32,
                ))
            })
            .collect();
        let mut g = Gallery {
            dat: Rc::new(dat),
            seen: Rc::new(seen),
            page: 0,
            under,
            base,
            tabs,
            percent,
            thumb_pattern: sec.get("thumbnail name").unwrap_or("").to_string(),
            pos,
            numbers,
            thumbs: Vec::new(),
        };
        g.build_thumbs(ctx);
        Some(g)
    }

    pub fn page_count(&self) -> usize {
        self.dat.pages.len().min(self.tabs.len().max(1))
    }

    pub fn set_page(&mut self, ctx: &mut ScreenCtx, page: usize) {
        if page < self.page_count() && page != self.page {
            self.page = page;
            self.build_thumbs(ctx);
        }
    }

    /// The CG of a slot of the current page, if the slot has one.
    fn cg(&self, slot: usize) -> Option<&bsxx_format::cgdat::Cg> {
        self.dat.pages.get(self.page)?.get(slot)
    }

    /// Whether the slot holds a CG that is unlocked.
    pub fn slot_seen(&self, slot: usize) -> bool {
        self.cg(slot)
            .is_some_and(|c| self.dat.cg_seen(c, &self.seen))
    }

    /// Slots of the current page.
    pub fn slots(&self) -> usize {
        self.dat
            .pages
            .get(self.page)
            .map_or(0, |p| p.len().min(SLOTS))
    }

    /// Makes the thumbnails of the current page. The game keeps them as
    /// pictures in its `cache` folder (a graphics file of 128 x 96, Read);
    /// a slot without a cache file gets the first variant of its CG (variant
    /// 0, unlocked or not) composed and scaled down (Read: the original's
    /// worker thread looks for the picture by name, then the file in the
    /// cache folder, then composes the layers of variant 0, scales them by
    /// `thumbnail ratio` and writes the file; only slots with an unlocked
    /// variant get a thumbnail at all).
    fn build_thumbs(&mut self, ctx: &mut ScreenCtx) {
        self.thumbs.clear();
        for slot in 0..self.slots() {
            if !self.slot_seen(slot) {
                self.thumbs.push(None);
                continue;
            }
            let cached = (!self.thumb_pattern.is_empty())
                .then(|| thumb_name(&self.thumb_pattern, self.page, slot))
                .and_then(|n| ctx.assets.file(&format!("cache/{n}")))
                .filter(|b| bsxx_format::bsg::is_bsg(b))
                .and_then(|b| bsxx_format::bsg::decode_all(&b).ok())
                .map(Picture::from_frames)
                .and_then(|p| p.first().cloned());
            let part = cached.or_else(|| {
                let cg = self.cg(slot)?;
                let images = cg.variants.first()?.images.clone();
                let dat = self.dat.clone();
                let full = compose_variant(ctx, &dat, &images, ctx.size);
                Some(scale_box(&full, THUMB.0, THUMB.1))
            });
            self.thumbs.push(part);
        }
    }

    /// The tab, thumb or nothing at a point.
    pub fn hit(&self, x: i32, y: i32) -> Option<GalleryHit> {
        for (i, t) in self.tabs.iter().enumerate().take(self.page_count()) {
            if inside(x, y, t.x, t.y, t.item.width, t.item.height) {
                return Some(GalleryHit::Page(i));
            }
        }
        for slot in 0..self.slots() {
            let (px, py) = *self.pos.get(slot)?;
            if inside(x, y, px, py, THUMB.0, THUMB.1) {
                return Some(GalleryHit::Thumb(slot));
            }
        }
        None
    }

    /// Draws the gallery's own parts (not the buttons of the museum).
    pub fn draw(&self, canvas: &mut Canvas, hover: Option<GalleryHit>) {
        if let Some(p) = &self.under {
            blit(canvas, p, 0, 0, 255);
        }
        if let Some(p) = &self.base {
            draw_base(canvas, p, self.slots());
        }
        for (i, t) in self.tabs.iter().enumerate().take(self.page_count()) {
            let frame = if i == self.page {
                2
            } else {
                usize::from(hover == Some(GalleryHit::Page(i)))
            };
            t.item.draw(canvas, t.x, t.y, frame, 255);
        }
        if let Some((strip, x, y, space)) = &self.percent {
            // Three digits, the last at `x` (Read).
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
        for slot in 0..self.slots() {
            let Some(Some(part)) = self.thumbs.get(slot) else {
                // A locked slot draws nothing.
                continue;
            };
            let Some(&(x, y)) = self.pos.get(slot) else {
                continue;
            };
            blit_part(canvas, part, x, y, 255);
            if hover != Some(GalleryHit::Thumb(slot)) {
                fill(
                    canvas,
                    (x, y, THUMB.0 as i32, THUMB.1 as i32),
                    [0, 0, 0, 128],
                );
            }
            if let (Some((digits, nx, ny, space)), Some(cg)) = (&self.numbers, self.cg(slot)) {
                // Read: the number of variants of the CG is drawn first (its
                // ones digit at the place, higher digits `space` further, the
                // space being negative), then the slash, then the number of
                // unlocked variants; so it reads `unlocked / total`.
                let unlocked = self.dat.unlocked_variants(cg, &self.seen).len() as u32;
                let total = cg.variants.len() as u32;
                let (ox, oy) = (x + nx, y + ny);
                let width = total.to_string().len() as i32;
                draw_number(canvas, digits, total, 1, ox, oy, *space);
                digits.draw(canvas, ox + space * width, oy, 10, 255);
                draw_number(
                    canvas,
                    digits,
                    unlocked,
                    1,
                    ox + space * (width + 1),
                    oy,
                    *space,
                );
            }
        }
    }
}

/// What the pointer is over in the gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryHit {
    Page(usize),
    Thumb(usize),
}

pub fn inside(x: i32, y: i32, rx: i32, ry: i32, w: u32, h: u32) -> bool {
    x >= rx && y >= ry && x < rx + w as i32 && y < ry + h as i32
}

/// Reads `name, frames, x, y` of a key and cuts the strip.
pub fn strip_entry(ctx: &mut ScreenCtx, sec: &Section, key: &str) -> Option<Placed<Strip>> {
    let f = sec.list(key);
    let ints = sec.int_list(key);
    let (w, h) = ctx.size;
    let pic = load_picture(ctx.assets, f.first()?, w, h)?;
    let frames = f.get(1)?.parse().ok()?;
    Some(Placed {
        item: Strip::split(&pic, frames)?,
        x: ints.get(2).copied().flatten()? as i32,
        y: ints.get(3).copied().flatten()? as i32,
    })
}

/// A picture from a brace-file node holding `name`, `max_state` (the frame
/// count) and `pos`.
pub fn layout_strip(ctx: &mut ScreenCtx, v: &bsxx_format::layout::Value) -> Option<Placed<Strip>> {
    let name = v.get("name")?.as_str()?;
    let (x, y) = v.get("pos")?.as_point()?;
    let frames = v.get("max_state").and_then(|f| f.as_i64()).unwrap_or(1) as usize;
    let (w, h) = ctx.size;
    let pic = load_picture(ctx.assets, name, w, h)?;
    Some(Placed {
        item: Strip::split(&pic, frames.max(1))?,
        x: x as i32,
        y: y as i32,
    })
}

// ---- the viewer ----

/// A place in the gallery: page, CG, variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At {
    pub page: usize,
    pub cg: usize,
    pub variant: usize,
}

/// Walks the unlocked pictures in order: the variants of a CG, then the
/// next CG that is unlocked, across pages, wrapping from the last to the
/// first (Read).
pub fn step(dat: &CgDat, seen: &[u8], at: At, forward: bool) -> At {
    let mut order: Vec<(usize, usize)> = Vec::new();
    for (p, cgs) in dat.pages.iter().enumerate() {
        for (c, cg) in cgs.iter().enumerate() {
            if dat.cg_seen(cg, seen) {
                order.push((p, c));
            }
        }
    }
    let cg = &dat.pages[at.page][at.cg];
    let variants = dat.unlocked_variants(cg, seen);
    let pos = variants.iter().position(|&v| v == at.variant);
    if let Some(i) = pos {
        if forward && i + 1 < variants.len() {
            return At {
                variant: variants[i + 1],
                ..at
            };
        }
        if !forward && i > 0 {
            return At {
                variant: variants[i - 1],
                ..at
            };
        }
    }
    let Some(here) = order.iter().position(|&o| o == (at.page, at.cg)) else {
        return at;
    };
    let n = order.len();
    let to = if forward {
        (here + 1) % n
    } else {
        (here + n - 1) % n
    };
    let (page, cg) = order[to];
    let list = dat.unlocked_variants(&dat.pages[page][cg], seen);
    // Going back lands on the last unlocked picture of the previous CG
    // (Read: the previous CG sets the variant count, the next CG -1, then
    // the variant step runs).
    let variant = if forward { list.first() } else { list.last() };
    At {
        page,
        cg,
        variant: variant.copied().unwrap_or(0),
    }
}

/// Whether a switch of the viewer shows its "on" frames. Read: the cut-in,
/// steam and jerk switches need the master effect bit too; the under hair
/// and ahe switches test their own bit only.
fn switch_on(effects: u32, bit: u32) -> bool {
    match bit {
        0 => false,
        FX_UNDER_HAIR | FX_AHE => effects & bit != 0,
        _ => effects & FX_ALL != 0 && effects & bit != 0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ViewHit {
    Prev,
    Next,
    Exit,
    /// A button that is drawn but not done (its place in `others`).
    Other(usize),
    Picture,
}

/// The CG viewer: one picture over the whole screen and a control strip at
/// the bottom.
pub struct Viewer {
    dat: Rc<CgDat>,
    seen: Rc<Vec<u8>>,
    at: At,
    picture: Canvas,
    panel: Option<Picture>,
    panel_pos: (i32, i32),
    prev: Option<Placed<Strip>>,
    next: Option<Placed<Strip>>,
    exit: Option<Placed<Strip>>,
    /// Buttons that are drawn but not done, with the effect bit whose state
    /// they show.
    others: Vec<(Placed<Strip>, u32)>,
    digits: Option<Strip>,
    now_pos: (i32, i32, i32),
    all_pos: (i32, i32, i32),
    /// Digits of the two numbers at least (`figures`, 2 when missing).
    figures: usize,
    hover: Option<ViewHit>,
    size: (u32, u32),
    reported: bool,
}

impl Viewer {
    /// Opens the viewer on a CG of the gallery's page.
    pub fn open(ctx: &mut ScreenCtx, g: &Gallery, slot: usize) -> Option<Viewer> {
        let cg = g.cg(slot)?;
        let variant = *g.dat.unlocked_variants(cg, &g.seen).first()?;
        let sec = ctx.cfg?.section("cg viewer")?;
        let (w, h) = ctx.size;
        let panel = sec
            .get("base")
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        let pair = |key: &str| {
            let v = sec.int_list(key);
            (
                v.first().copied().flatten().unwrap_or(0) as i32,
                v.get(1).copied().flatten().unwrap_or(0) as i32,
            )
        };
        let digits = sec
            .get("number")
            .and_then(|n| load_picture(ctx.assets, n, w, h))
            .and_then(|p| Strip::split(&p, sec.int("number patterns").unwrap_or(10) as usize));
        let space = |key: &str| sec.int_list(key).first().copied().flatten().unwrap_or(0) as i32;
        let (now, all) = (pair("now cg no pos"), pair("all thumbs pos"));
        let mut v = Viewer {
            dat: g.dat.clone(),
            seen: g.seen.clone(),
            at: At {
                page: g.page,
                cg: slot,
                variant,
            },
            picture: Canvas::new(w, h),
            panel,
            panel_pos: pair("panel pos"),
            prev: strip_entry(ctx, sec, "prev arrow"),
            next: strip_entry(ctx, sec, "next arrow"),
            exit: strip_entry(ctx, sec, "exit"),
            others: [
                ("cut_in", FX_CUTIN),
                ("hair", FX_UNDER_HAIR),
                ("ahe", FX_AHE),
                ("steam", FX_STEAM),
                ("jerk", FX_JERK),
                ("bgv detail", 0),
            ]
            .iter()
            .filter_map(|(k, bit)| Some((strip_entry(ctx, sec, k)?, *bit)))
            .collect(),
            digits,
            now_pos: (now.0, now.1, space("now cg no space")),
            all_pos: (all.0, all.1, space("all thumbs space")),
            figures: match sec.int("figures") {
                Some(n) if n > 0 => n as usize,
                _ => 2,
            },
            hover: None,
            size: (w, h),
            reported: false,
        };
        v.load(ctx);
        Some(v)
    }

    pub fn at(&self) -> At {
        self.at
    }

    fn load(&mut self, ctx: &mut ScreenCtx) {
        let dat = self.dat.clone();
        let images = dat.pages[self.at.page][self.at.cg].variants[self.at.variant]
            .images
            .clone();
        self.picture = compose_variant(ctx, &dat, &images, self.size);
    }

    fn go(&mut self, ctx: &mut ScreenCtx, forward: bool) {
        let to = step(&self.dat, &self.seen, self.at, forward);
        if to != self.at {
            self.at = to;
            self.load(ctx);
        }
    }

    fn rect_of(&self, p: &Option<Placed<Strip>>) -> Option<(i32, i32, u32, u32)> {
        let p = p.as_ref()?;
        Some((
            self.panel_pos.0 + p.x,
            self.panel_pos.1 + p.y,
            p.item.width,
            p.item.height,
        ))
    }

    fn hit(&self, x: i32, y: i32) -> ViewHit {
        let on =
            |r: Option<(i32, i32, u32, u32)>| r.is_some_and(|r| inside(x, y, r.0, r.1, r.2, r.3));
        if on(self.rect_of(&self.prev)) {
            return ViewHit::Prev;
        }
        if on(self.rect_of(&self.next)) {
            return ViewHit::Next;
        }
        if on(self.rect_of(&self.exit)) {
            return ViewHit::Exit;
        }
        if let Some(i) = self.others.iter().position(|(o, _)| {
            inside(
                x,
                y,
                self.panel_pos.0 + o.x,
                self.panel_pos.1 + o.y,
                o.item.width,
                o.item.height,
            )
        }) {
            return ViewHit::Other(i);
        }
        ViewHit::Picture
    }
}

impl Screen for Viewer {
    fn name(&self) -> &str {
        "cg viewer"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => self.hover = Some(self.hit(x, y)),
            Input::Down(x, y) => match self.hit(x, y) {
                ViewHit::Prev => self.go(ctx, false),
                ViewHit::Next | ViewHit::Picture => self.go(ctx, true),
                ViewHit::Exit => ctx.close(ScreenResult::Resume),
                ViewHit::Other(_) => {
                    if !self.reported {
                        self.reported = true;
                        ctx.report("cg viewer: cut-in, hair, steam and voice buttons");
                    }
                }
            },
            // Wheel up shows the previous picture, wheel down the next.
            Input::Wheel(d) if d > 0 => self.go(ctx, false),
            Input::Wheel(d) if d < 0 => self.go(ctx, true),
            Input::Key(KeyCode::PageUp) => self.go(ctx, false),
            Input::Key(KeyCode::PageDown)
            | Input::Key(KeyCode::Enter)
            | Input::Key(KeyCode::Space) => self.go(ctx, true),
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => ctx.close(ScreenResult::Resume),
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        if self.picture.width == canvas.width && self.picture.height == canvas.height {
            canvas.rgba.clone_from(&self.picture.rgba);
        }
        if let Some(p) = &self.panel {
            blit(canvas, p, self.panel_pos.0, self.panel_pos.1, 255);
        }
        // The first frame of these pictures is a plain white box and is the
        // mask. Read: the arrows and the exit button show frame 1 at rest
        // and 2 under the pointer; a switch has five frames, off and on each
        // at rest and under the pointer (1 to 4).
        let frame = |hit: ViewHit| 1 + usize::from(self.hover == Some(hit));
        for (strip, hit) in [
            (&self.prev, ViewHit::Prev),
            (&self.next, ViewHit::Next),
            (&self.exit, ViewHit::Exit),
        ] {
            if let Some(p) = strip {
                p.item.draw(
                    canvas,
                    self.panel_pos.0 + p.x,
                    self.panel_pos.1 + p.y,
                    frame(hit),
                    255,
                );
            }
        }
        for (i, (o, bit)) in self.others.iter().enumerate() {
            let on = switch_on(ctx.options.effects, *bit);
            o.item.draw(
                canvas,
                self.panel_pos.0 + o.x,
                self.panel_pos.1 + o.y,
                frame(ViewHit::Other(i)) + 2 * usize::from(on),
                255,
            );
        }
        if let Some(d) = &self.digits {
            // Read: the first number is the place of the picture among the
            // variants of its CG (from 1) and the second the number of
            // variants of the CG, both with at least `figures` digits.
            let n = self.dat.pages[self.at.page][self.at.cg].variants.len() as u32;
            let (x, y, s) = self.now_pos;
            draw_number(
                canvas,
                d,
                self.at.variant as u32 + 1,
                self.figures,
                self.panel_pos.0 + x,
                self.panel_pos.1 + y,
                s,
            );
            let (x, y, s) = self.all_pos;
            draw_number(
                canvas,
                d,
                n,
                self.figures,
                self.panel_pos.0 + x,
                self.panel_pos.1 + y,
                s,
            );
        }
    }

    fn buttons(&self) -> Vec<(i32, i32)> {
        [&self.prev, &self.next, &self.exit]
            .into_iter()
            .map(|p| match self.rect_of(p) {
                Some((x, y, w, h)) => (x + w as i32 / 2, y + h as i32 / 2),
                None => (-1, -1),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsxx_format::cgdat::{Cg, Variant};

    fn dat() -> CgDat {
        let cg = |vs: &[&[u16]]| Cg {
            variants: vs
                .iter()
                .map(|v| Variant {
                    flag: 0,
                    images: v.to_vec(),
                    groups: Vec::new(),
                })
                .collect(),
        };
        CgDat {
            pages: vec![
                vec![cg(&[&[0], &[1]]), cg(&[&[2]])],
                vec![cg(&[&[3]]), cg(&[&[4]])],
            ],
            names: ["a", "b", "c", "d", "e"].map(String::from).to_vec(),
        }
    }

    #[test]
    fn slot_frames_stop_after_the_last_entry() {
        let frame = |x: i32| {
            let mut p = Picture::solid(128, 96, [200, 0, 0, 255]);
            p.parts[0].x = x;
            p.parts[0].y = 0;
            p.parts[0].width = 128;
            p.parts[0].height = 96;
            p.parts.remove(0)
        };
        let base = Picture {
            width: 400,
            height: 100,
            parts: vec![frame(0), frame(130), frame(260)],
        };
        let mut c = Canvas::new(400, 100);
        draw_base(&mut c, &base, 2);
        let px = |c: &Canvas, x: usize| c.rgba[(10 * 400 + x) * 4 + 3];
        assert!(px(&c, 10) > 200);
        assert!(px(&c, 140) > 200);
        assert_eq!(px(&c, 270), 0);
        // A base that is one big picture is drawn whole.
        let whole = Picture::solid(400, 100, [1, 2, 3, 255]);
        let mut c = Canvas::new(400, 100);
        draw_base(&mut c, &whole, 0);
        assert!(px(&c, 270) > 200);
    }

    #[test]
    fn thumb_names_fill_page_then_index() {
        assert_eq!(thumb_name("cg_thumb%d_%d", 2, 17), "cg_thumb2_17");
    }

    #[test]
    fn tags_are_cut_from_picture_names() {
        assert_eq!(picture_name("ev01_001_1t1:s"), "ev01_001_1t1");
        assert_eq!(picture_name("ev01"), "ev01");
    }

    #[test]
    fn switches_follow_their_own_rule() {
        // Cut-in, steam and jerk need the master bit; hair and ahe do not.
        assert!(!switch_on(FX_CUTIN, FX_CUTIN));
        assert!(switch_on(FX_ALL | FX_CUTIN, FX_CUTIN));
        assert!(!switch_on(FX_ALL, FX_JERK));
        assert!(switch_on(FX_AHE, FX_AHE));
        assert!(switch_on(FX_UNDER_HAIR, FX_UNDER_HAIR));
        assert!(!switch_on(FX_ALL, 0));
    }

    #[test]
    fn a_star_name_loads_the_picture() {
        use crate::screens::testkit::{msg, pic_solid, vm_after, Rig};
        let mut r = Rig::new(vm_after(&[msg("x")], &[]), "", (8, 8));
        r.assets.add("a", pic_solid(8, 8, [9, 8, 7, 255]));
        let mut ctx = r.ctx();
        let d = CgDat {
            pages: Vec::new(),
            names: vec!["*a".to_string()],
        };
        let c = compose_variant(&mut ctx, &d, &[0], (8, 8));
        assert!(c.rgba[(8 + 1) * 4 + 3] > 200);
    }

    #[test]
    fn marked_names_turn_flags_on() {
        let d = dat();
        let seen = merged_seen(&d, &[1], &["c".to_string(), "none".to_string()]);
        assert_eq!(seen, vec![1, 0, 1, 0, 0]);
    }

    #[test]
    fn stepping_walks_variants_then_cgs_and_wraps() {
        let d = dat();
        // Everything seen except the second CG of page 1 ("e").
        let seen = vec![1, 1, 1, 1, 0];
        let at = At {
            page: 0,
            cg: 0,
            variant: 0,
        };
        let a = step(&d, &seen, at, true);
        assert_eq!(
            a,
            At {
                page: 0,
                cg: 0,
                variant: 1
            }
        );
        let b = step(&d, &seen, a, true);
        assert_eq!(
            b,
            At {
                page: 0,
                cg: 1,
                variant: 0
            }
        );
        // Across the page.
        let c = step(&d, &seen, b, true);
        assert_eq!(
            c,
            At {
                page: 1,
                cg: 0,
                variant: 0
            }
        );
        // The locked CG is skipped and the walk wraps to the start.
        let w = step(&d, &seen, c, true);
        assert_eq!(
            w,
            At {
                page: 0,
                cg: 0,
                variant: 0
            }
        );
        // Backwards from the start lands on the last picture of the last CG.
        let p = step(&d, &seen, w, false);
        assert_eq!(
            p,
            At {
                page: 1,
                cg: 0,
                variant: 0
            }
        );
        let q = step(&d, &seen, a, false);
        assert_eq!(
            q,
            At {
                page: 0,
                cg: 0,
                variant: 0
            }
        );
    }

    #[test]
    fn stepping_over_a_locked_variant_skips_it() {
        let d = dat();
        // Only "a" is seen: the first CG has one unlocked variant, and it
        // is the only CG, so forward stays on it.
        let seen = vec![1, 0, 0, 0, 0];
        let at = At {
            page: 0,
            cg: 0,
            variant: 0,
        };
        assert_eq!(step(&d, &seen, at, true), at);
        assert_eq!(step(&d, &seen, at, false), at);
    }

    /// A `cg.dat` of one page with two CGs of one picture each: "a", "b".
    fn tiny_dat() -> Vec<u8> {
        let mut d = vec![0, 0, 0, 0, 1, 2];
        for i in 0u16..2 {
            d.extend([0xFF, 0xFF, 1, 0, 1]);
            d.extend(i.to_le_bytes());
            d.push(0);
        }
        d.extend(2u16.to_le_bytes());
        for n in ["a", "b"] {
            d.extend(n.encode_utf16().flat_map(|u| u.to_le_bytes()));
            d.extend([0, 0]);
        }
        d
    }

    #[test]
    fn locked_slots_draw_nothing_and_seen_ones_open_the_viewer() {
        use crate::screens::testkit::{msg, pic_solid, strip_pic, vm_after, Rig};
        let cfg = "[museum phase - cg]\npage icon0 = tab, 3, 0, 30\n\
                   thumb0 pos = 0, 0\nthumb1 pos = 130, 0\n\
                   [cg viewer]\nexit = exit, 3, 90, 0\n";
        let mut r = Rig::new(vm_after(&[msg("x")], &[]), cfg, (100, 40));
        r.assets.files.insert("cg.dat".into(), tiny_dat());
        r.assets.add("a", pic_solid(100, 40, [200, 0, 0, 255]));
        r.assets.add("tab", strip_pic(10, 5, 3));
        r.assets.add("exit", strip_pic(10, 5, 3));
        // Only "a" is seen.
        r.options.cg_seen = vec![1, 0];
        let mut ctx = r.ctx();
        let g = Gallery::open(&mut ctx).unwrap();
        assert!(g.slot_seen(0));
        assert!(!g.slot_seen(1));
        assert_eq!(g.hit(5, 5), Some(GalleryHit::Thumb(0)));
        assert_eq!(g.hit(135, 5), Some(GalleryHit::Thumb(1)));
        assert_eq!(g.hit(5, 32), Some(GalleryHit::Page(0)));
        assert_eq!(g.hit(280, 90), None);
        let mut canvas = Canvas::new(300, 100);
        g.draw(&mut canvas, None);
        let px = |c: &Canvas, x: usize, y: usize| c.rgba[(y * 300 + x) * 4 + 3];
        // The seen thumbnail (veiled) has pixels; the locked one has none.
        assert!(px(&canvas, 10, 10) > 0);
        assert_eq!(px(&canvas, 150, 10), 0);
        // Seen CGs open the viewer; the viewer closes on a right click.
        let mut v = Viewer::open(&mut ctx, &g, 0).unwrap();
        assert_eq!(
            v.at(),
            At {
                page: 0,
                cg: 0,
                variant: 0
            }
        );
        // With one seen CG, the wheel stays where it is.
        v.input(&mut ctx, Input::Wheel(-1));
        assert_eq!(v.at().cg, 0);
        v.input(&mut ctx, Input::RightDown(1, 1));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
        assert!(Viewer::open(&mut ctx, &g, 1).is_none());
    }
}
