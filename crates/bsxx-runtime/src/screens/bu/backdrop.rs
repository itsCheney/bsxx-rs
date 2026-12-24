//! The background select, and the backdrop it chooses.
//!
//! The first two pages hold the plain backgrounds (the names `random bg`
//! picks from), the others the CG of the gallery's pages. A click on a CG
//! shows its variants. A backdrop is kept as the four bytes a data file
//! holds: a CG flag, then page, place and variant.

use super::super::button::Strip;
use super::super::cg::{inside, layout_strip, variant_stage, Placed, SLOTS};
use super::super::draw::{fill, scale_box};
use super::super::stage::background_names;
use super::{on, points, BuRoom, ScreenCtx};
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::{load_picture, Part, Picture};
use crate::regex::Regex;
use bsxx_format::cgdat::CgDat;
use bsxx_format::layout::Value;
use std::rc::Rc;

/// Pages of plain backgrounds (the first tabs).
const BG_PAGES: usize = 2;

pub(super) const ID_TAB0: u32 = 0x40;
pub(super) const ID_THUMB0: u32 = 0x100;

pub(super) struct Backdrop {
    base: Option<Picture>,
    tabs: Vec<Placed<Strip>>,
    thumb_pos: Vec<(i32, i32)>,
    /// Size of a thumbnail.
    thumb: (u32, u32),
    pub names: Vec<String>,
    cg: Option<(Rc<CgDat>, Vec<u8>)>,
    /// The page shown, and the CG whose variants are shown.
    page: usize,
    variants_of: Option<usize>,
    /// The cells of the page; `None` is a locked one.
    entries: Vec<Option<(Part, [u8; 4])>>,
    /// The chosen backdrop.
    pub current: [u8; 4],
    canvas: Option<(String, Canvas)>,
    /// The colour the backdrop gives the characters.
    pub tint: crate::tint::Adjust,
}

/// The number of plain backgrounds a page shows. Read: the original takes
/// `left % 36` once 36 or fewer are left, so exactly 36 left show none.
fn page_count(total: usize, page: usize) -> usize {
    let left = total.saturating_sub(page * SLOTS);
    if left <= SLOTS {
        left % SLOTS
    } else {
        SLOTS
    }
}

impl Backdrop {
    pub fn load(ctx: &mut ScreenCtx, root: &Value) -> Backdrop {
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
        let cg = ctx
            .assets
            .file("cg.dat")
            .and_then(|b| CgDat::parse(&b).ok())
            .map(|d| (Rc::new(d), ctx.options.cg_seen.clone()));
        Backdrop {
            base: super::picture(ctx, root, "bg_select.base"),
            tabs,
            thumb: super::super::cg::thumb_size(ctx),
            thumb_pos: points(root.get("bg_select.thumb_pos")),
            names: background_names(ctx.assets, ctx.cfg),
            cg,
            page: 0,
            variants_of: None,
            entries: Vec::new(),
            current: [0; 4],
            canvas: None,
            tint: (0, 0),
        }
    }

    pub fn leave(&mut self) {
        self.variants_of = None;
    }

    /// The name of a plain backdrop.
    fn plain_name(&self, b: [u8; 4]) -> Option<&str> {
        let n = b[1] as usize * SLOTS + b[2] as usize;
        self.names.get(n).map(String::as_str)
    }

    /// The pictures of a CG variant.
    fn cg_images(&self, b: [u8; 4]) -> Option<(Rc<CgDat>, Vec<u16>)> {
        let (dat, _) = self.cg.as_ref()?;
        let set = dat
            .pages
            .get(b[1] as usize)?
            .get(b[2] as usize)?
            .variants
            .get(b[3] as usize)?;
        Some((dat.clone(), set.images.clone()))
    }

    fn picture_of(&self, ctx: &mut ScreenCtx, b: [u8; 4], size: (u32, u32)) -> Option<Canvas> {
        if b[0] != 0 {
            let (dat, images) = self.cg_images(b)?;
            return Some(variant_stage(ctx, &dat, &images).compose(size, ctx.options.effects));
        }
        let p = load_picture(ctx.assets, self.plain_name(b)?, size.0, size.1)?;
        let mut c = Canvas::new(size.0, size.1);
        blit(&mut c, &p, 0, 0, 255);
        Some(c)
    }

    /// Makes the backdrop picture. `characters`: one or more are shown, so
    /// a plain background gives way to its blurred twin.
    pub fn compose(&mut self, ctx: &mut ScreenCtx, characters: bool) {
        let b = self.current;
        let size = ctx.size;
        let mut name = if b[0] != 0 {
            self.cg_images(b).and_then(|(dat, images)| {
                dat.names
                    .get(*images.first()? as usize)
                    .map(|n| n.to_string())
            })
        } else {
            self.plain_name(b).map(str::to_string)
        };
        let mut blurred = None;
        if b[0] == 0 && characters {
            let twin = name.as_deref().and_then(|n| blur_name(ctx, n));
            if let Some(twin) = twin {
                if let Some(p) = load_picture(ctx.assets, &twin, size.0, size.1) {
                    let mut c = Canvas::new(size.0, size.1);
                    blit(&mut c, &p, 0, 0, 255);
                    blurred = Some(c);
                    name = Some(twin);
                }
            }
        }
        self.tint = name
            .as_deref()
            .map_or((0, 0), |n| crate::tint::of_background(ctx.cfg, n));
        let key = format!("{b:?} {name:?} {}", ctx.options.effects);
        if self.canvas.as_ref().is_some_and(|c| c.0 == key) {
            return;
        }
        let canvas = blurred.or_else(|| self.picture_of(ctx, b, size));
        self.canvas = canvas.map(|c| (key, c));
    }

    pub fn paint(&self, canvas: &mut Canvas) {
        if let Some((_, c)) = &self.canvas {
            canvas.rgba.clone_from(&c.rgba);
        }
    }

    /// Makes the thumbnails of the page shown.
    pub fn build(&mut self, ctx: &mut ScreenCtx) {
        let size = ctx.size;
        let cells: Vec<Option<[u8; 4]>> = if self.page < BG_PAGES {
            (0..page_count(self.names.len(), self.page))
                .map(|i| Some([0, self.page as u8, i as u8, 0]))
                .collect()
        } else {
            let page = self.page - BG_PAGES;
            let p = page as u8;
            match &self.cg {
                Some((dat, seen)) => match (dat.pages.get(page), self.variants_of) {
                    (Some(cgs), None) => cgs
                        .iter()
                        .take(SLOTS)
                        .enumerate()
                        .map(|(i, cg)| {
                            let v = *dat.unlocked_variants(cg, seen).first()?;
                            Some([1, p, i as u8, v as u8])
                        })
                        .collect(),
                    (Some(cgs), Some(i)) => cgs
                        .get(i)
                        .map(|cg| {
                            dat.unlocked_variants(cg, seen)
                                .into_iter()
                                .take(SLOTS)
                                .map(|v| Some([1, p, i as u8, v as u8]))
                                .collect()
                        })
                        .unwrap_or_default(),
                    (None, _) => Vec::new(),
                },
                None => Vec::new(),
            }
        };
        let (tw, th) = self.thumb;
        self.entries = cells
            .into_iter()
            .map(|b| {
                let b = b?;
                let c = self.picture_of(ctx, b, size)?;
                Some((scale_box(&c, tw, th), b))
            })
            .collect();
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<u32> {
        if let Some(i) = self.tabs.iter().position(|t| on(t, x, y)) {
            return Some(ID_TAB0 + i as u32);
        }
        self.thumb_pos
            .iter()
            .zip(&self.entries)
            .position(|(&(px, py), e)| {
                e.is_some() && inside(x, y, px, py, self.thumb.0, self.thumb.1)
            })
            .map(|i| ID_THUMB0 + i as u32)
    }
}

/// The name of the blurred twin of a background, by the `sfx bg` key of
/// `[main window]` (a pattern, a comma and the replacement).
fn blur_name(ctx: &ScreenCtx, name: &str) -> Option<String> {
    let (pattern, to) = ctx.cfg?.get("main window", "sfx bg")?.rsplit_once(',')?;
    Regex::new(pattern.trim())?.rewrite(name, to.trim())
}

impl BuRoom {
    pub(super) fn click_backdrop(&mut self, ctx: &mut ScreenCtx, id: u32) {
        let back = &mut self.back;
        if (ID_TAB0..ID_TAB0 + 16).contains(&id) {
            let p = (id - ID_TAB0) as usize;
            if p < back.tabs.len() && (p != back.page || back.variants_of.is_some()) {
                back.page = p;
                back.variants_of = None;
                back.build(ctx);
            }
            return;
        }
        let Some(&Some((_, b))) = id
            .checked_sub(ID_THUMB0)
            .and_then(|i| back.entries.get(i as usize))
        else {
            return;
        };
        if b[0] != 0 && back.variants_of.is_none() {
            back.variants_of = Some(b[2] as usize);
            back.build(ctx);
            return;
        }
        back.current = b;
        if back.variants_of.take().is_some() {
            back.build(ctx);
        }
        self.refresh(ctx);
    }

    pub(super) fn draw_backdrop_select(&self, canvas: &mut Canvas, hover: Option<u32>) {
        let b = &self.back;
        if let Some(p) = &b.base {
            blit(canvas, p, 0, 0, 255);
        }
        for (i, t) in b.tabs.iter().enumerate() {
            let frame = if i == b.page {
                3
            } else {
                1 + usize::from(hover == Some(ID_TAB0 + i as u32))
            };
            t.item.draw(canvas, t.x, t.y, frame, 255);
        }
        for (i, (e, &(x, y))) in b.entries.iter().zip(&b.thumb_pos).enumerate() {
            let Some((part, _)) = e else { continue };
            blit_part(canvas, part, x, y, 255);
            if hover != Some(ID_THUMB0 + i as u32) {
                fill(
                    canvas,
                    (x, y, b.thumb.0 as i32, b.thumb.1 as i32),
                    [0, 0, 0, 128],
                );
            }
        }
    }
}
