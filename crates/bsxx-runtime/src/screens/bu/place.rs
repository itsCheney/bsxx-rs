//! The character placement screen: an icon and a show switch for each
//! character, their order, the switch rows of the selected one, the position
//! strip and the view control.

use super::super::config::{FX_CUTIN, FX_STEAM, FX_UNDER_HAIR};
use super::super::view::{set_view_pos, view_pos, ViewHit, WHEEL_STEP};
use super::{on, strip, BuRoom, Strip};
use super::{DrawCtx, ScreenCtx};
use crate::bustup;
use crate::compose::{blit, blit_part, Canvas};
use crate::picture::Picture;
use crate::session::TallCfg;
use bsxx_format::layout::Value;
use std::collections::HashSet;
use std::rc::Rc;

use super::super::cg::{inside, layout_strip, Placed};

pub(super) const ID_ORDER_UP: u32 = 0x10;
pub(super) const ID_ORDER_DOWN: u32 = 0x11;
pub(super) const ID_POS: u32 = 0x12;
/// The effect toggles, in the order of `TOGGLES`.
pub(super) const ID_TOGGLE0: u32 = 0x13;
/// The view presets and then the meter.
pub(super) const ID_VIEW0: u32 = 0x20;
pub(super) const ID_METER: u32 = 0x23;
/// Show switch and icon of the place `k` of the order.
pub(super) const ID_ONOFF0: u32 = 0x50;
pub(super) const ID_ICON0: u32 = 0x60;
/// Switch `i` of row `r` is `(r + 1) << 8 | i`.
pub(super) const ID_SWITCH: u32 = 0x100;

const TOGGLES: [(&str, u32); 3] = [
    ("hair_mode", FX_UNDER_HAIR),
    ("cutin_mode", FX_CUTIN),
    ("steam_mode", FX_STEAM),
];

/// The switch rows.
pub(super) const POSE: usize = 0;
pub(super) const VIEW: usize = 1;
pub(super) const STAGE: usize = 2;
pub(super) const OUTFIT: usize = 3;
pub(super) const UNDER: usize = 4;
pub(super) const FACE: usize = 5;
pub(super) const ROWS: usize = 6;

/// Flag bit of a character that is not shown.
pub(super) const HIDDEN: u32 = 2;

/// Outfit stages when the config gives none.
const STAGES: u32 = 7;

pub(super) struct Chara {
    /// Number in the picture names, from 1.
    pub number: u32,
    pub flags: u32,
    /// -1 to 1, 0 is the middle of the screen.
    pub x: f32,
    /// The selected entry of each switch row (the stage row is taken from
    /// the dress state).
    pub sel: [usize; ROWS],
    wear: Vec<u32>,
    under: usize,
    faces: Vec<Vec<u32>>,
    icon: Option<Strip>,
    /// The picture, and what it was built from.
    figure: Option<(String, u32, crate::tint::Adjust, Rc<Picture>)>,
}

impl Chara {
    pub fn shown(&self) -> bool {
        self.flags & HIDDEN == 0
    }
}

struct Row {
    at: (i32, i32),
    step: (i32, i32),
    per_line: usize,
}

pub(super) struct Place {
    base: Option<Picture>,
    order_up: Option<Placed<Strip>>,
    order_down: Option<Placed<Strip>>,
    onoff: Option<Strip>,
    onoff_at: (i32, i32),
    pointer: Option<Placed<Strip>>,
    switch: Option<Strip>,
    toggles: Vec<Option<Placed<Strip>>>,
    region: (i32, i32, i32, i32),
    rows: Vec<Row>,
    pose_sig: Vec<char>,
    view_sig: Vec<char>,
    ngng: Vec<u32>,
    stages: u32,
    pub chars: Vec<Chara>,
    /// Where the icons are; they stay while the characters change places.
    icon_at: Vec<(i32, i32)>,
    /// Character of each place; place 0 is in front.
    pub order: Vec<usize>,
    pub selected: Option<usize>,
    pub dragging: bool,
    meter: bool,
    /// Names of all pictures, to know which switches have one.
    names: HashSet<String>,
    tall: Option<TallCfg>,
}

fn numbers(v: Option<&Value>) -> Vec<u32> {
    v.and_then(Value::as_list)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_i64)
                .map(|n| n.max(0) as u32)
                .collect()
        })
        .unwrap_or_default()
}

impl Place {
    pub fn load(ctx: &mut ScreenCtx, root: &Value) -> Place {
        let button = |ctx: &mut ScreenCtx, key: &str| {
            root.get(&format!("setting_bu.buttons.{key}"))
                .and_then(|n| layout_strip(ctx, n))
        };
        let mut chars = Vec::new();
        let mut icon_at = Vec::new();
        let list = root.get("setting_bu.characters").and_then(Value::as_list);
        for (i, c) in list.into_iter().flatten().enumerate() {
            let icon = c.get("icon").and_then(|n| layout_strip(ctx, n));
            icon_at.push(icon.as_ref().map_or((0, 0), |p| (p.x, p.y)));
            let number = i as u32 + 1;
            let wear = numbers(c.get("info.wear"));
            // The first outfit that was seen.
            let outfit = wear
                .iter()
                .position(|&w| ctx.options.dress.is_seen(i, w as usize))
                .unwrap_or(0);
            chars.push(Chara {
                number,
                flags: HIDDEN,
                x: 0.0,
                sel: [0, 0, 0, outfit, 0, 0],
                wear,
                under: c
                    .get("info.under_wear")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .max(0) as usize,
                faces: c
                    .get("info.face")
                    .and_then(Value::as_list)
                    .map(|l| l.iter().map(|f| numbers(Some(f))).collect())
                    .unwrap_or_default(),
                icon: icon.map(|p| p.item),
                figure: None,
            });
            set_underwear(ctx, number, 1);
        }
        let rows = root
            .get("setting_bu.switchs")
            .and_then(Value::as_list)
            .map(|l| {
                l.iter()
                    .map(|r| {
                        let pair = |k: &str| {
                            r.get(k)
                                .and_then(Value::as_point)
                                .map_or((0, 0), |p| (p.0 as i32, p.1 as i32))
                        };
                        Row {
                            at: pair("pos"),
                            step: pair("space"),
                            per_line: r
                                .get("repeat_x")
                                .and_then(Value::as_i64)
                                .unwrap_or(1)
                                .max(1) as usize,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let chars_of = |key: &str, or: &str| -> Vec<char> {
            root.get(&format!("setting_bu.{key}"))
                .and_then(Value::as_str)
                .unwrap_or(or)
                .chars()
                .collect()
        };
        let region = numbers(root.get("setting_bu.pos_region"));
        let r = |i: usize| region.get(i).copied().unwrap_or(0) as i32;
        let mut ngng = numbers(root.get("setting_bu.ngng_convert_table"));
        if ngng.is_empty() {
            ngng = (0..STAGES).collect();
        }
        let onoff_at = root
            .get("setting_bu.buttons.on_off_button.pos")
            .and_then(Value::as_point)
            .map_or((0, 0), |p| (p.0 as i32, p.1 as i32));
        Place {
            base: super::picture(ctx, root, "setting_bu.base"),
            order_up: button(ctx, "order_up"),
            order_down: button(ctx, "order_down"),
            onoff: strip(ctx, root, "setting_bu.buttons.on_off_button"),
            onoff_at,
            pointer: button(ctx, "pos_pointer"),
            switch: strip(ctx, root, "setting_bu.buttons.switch"),
            toggles: TOGGLES.iter().map(|t| button(ctx, t.0)).collect(),
            region: (r(0), r(1), r(2), r(3)),
            rows,
            pose_sig: chars_of("pose_signature", "ab"),
            view_sig: chars_of("view_signature", "fu"),
            ngng,
            stages: bustup::cfg_counts(ctx.cfg).1.unwrap_or(STAGES),
            order: (0..chars.len()).collect(),
            chars,
            icon_at,
            selected: None,
            dragging: false,
            meter: false,
            names: ctx.assets.picture_names().into_iter().collect(),
            tall: TallCfg::from_cfg(ctx.cfg),
        }
    }

    pub fn shown_count(&self) -> usize {
        self.chars.iter().filter(|c| c.shown()).count()
    }

    fn wear_of(&self, k: usize, outfit: usize) -> u32 {
        self.chars[k].wear.get(outfit).copied().unwrap_or(0)
    }

    fn table(c: &Chara) -> usize {
        c.number.saturating_sub(1) as usize
    }

    /// Whether an outfit is a base-body one: it has one stage only.
    fn base_body(&self, ctx_dress: &crate::dress::DressState, k: usize) -> bool {
        let wear = self.wear_of(k, self.chars[k].sel[OUTFIT]);
        ctx_dress
            .costume(Self::table(&self.chars[k]), wear as usize)
            .is_some_and(|c| c.base_costume != 0)
    }

    /// The stage row's selection.
    pub fn stage(&self, dress: &crate::dress::DressState, k: usize) -> usize {
        if self.base_body(dress, k) {
            return self.stages.saturating_sub(1) as usize;
        }
        let wear = self.wear_of(k, self.chars[k].sel[OUTFIT]);
        let v = dress.stage_for(Self::table(&self.chars[k]), wear as usize);
        self.ngng.iter().position(|&n| n == v).unwrap_or(0)
    }

    fn underwear(&self, dress: &crate::dress::DressState, k: usize) -> usize {
        if self.base_body(dress, k) {
            0
        } else {
            self.chars[k].sel[UNDER]
        }
    }

    /// The first ten characters of a picture name: the body.
    fn body(
        &self,
        k: usize,
        view: usize,
        stage: usize,
        outfit: usize,
        under: usize,
        pose: usize,
    ) -> String {
        format!(
            "bu{:02}{}{}{:02}{}{}",
            self.chars[k].number,
            self.view_sig.get(view).copied().unwrap_or('f'),
            self.ngng.get(stage).copied().unwrap_or(0),
            self.wear_of(k, outfit),
            under + 1,
            self.pose_sig.get(pose).copied().unwrap_or('a'),
        )
    }

    /// The whole picture name of a character as it is set.
    pub fn picture_name(&self, dress: &crate::dress::DressState, k: usize) -> String {
        let s = self.chars[k].sel;
        let face = self.chars[k]
            .faces
            .get(s[POSE])
            .and_then(|f| f.get(s[FACE]))
            .copied()
            .unwrap_or(1);
        let body = self.body(
            k,
            s[VIEW],
            self.stage(dress, k),
            s[OUTFIT],
            self.underwear(dress, k),
            s[POSE],
        );
        format!("{body}{face:02}")
    }

    /// The number of entries of a row.
    pub fn row_len(&self, k: usize, row: usize) -> usize {
        let c = &self.chars[k];
        match row {
            POSE => self.pose_sig.len(),
            VIEW => self.view_sig.len(),
            STAGE => self.ngng.len().min(self.stages as usize),
            OUTFIT => c.wear.len(),
            UNDER => c.under,
            _ => c.faces.get(c.sel[POSE]).map_or(0, Vec::len),
        }
    }

    /// Whether a switch can be chosen: the picture it stands for exists.
    pub fn enabled(
        &self,
        dress: &crate::dress::DressState,
        k: usize,
        row: usize,
        i: usize,
    ) -> bool {
        let s = self.chars[k].sel;
        let base = self.base_body(dress, k);
        let top = self.stages.saturating_sub(1) as usize;
        let under = self.underwear(dress, k);
        let has = |n: String| self.names.contains(&n);
        match row {
            POSE => has(self.body(k, s[VIEW], top, s[OUTFIT], under, i)),
            STAGE if base => i == top,
            STAGE => has(self.body(k, s[VIEW], i, s[OUTFIT], under, s[POSE])),
            OUTFIT => dress.is_seen(Self::table(&self.chars[k]), self.wear_of(k, i) as usize),
            UNDER if base => i == 0,
            UNDER => has(self.body(k, s[VIEW], 0, s[OUTFIT], i, s[POSE])),
            _ => true,
        }
    }

    /// The entry of a row that shows as chosen.
    fn chosen(&self, dress: &crate::dress::DressState, k: usize, row: usize) -> usize {
        match row {
            STAGE => self.stage(dress, k),
            UNDER => self.underwear(dress, k),
            r => self.chars[k].sel[r],
        }
    }

    fn switch_at(&self, row: usize, i: usize) -> (i32, i32) {
        let r = &self.rows[row];
        let (col, line) = ((i % r.per_line) as i32, (i / r.per_line) as i32);
        let h = self.switch.as_ref().map_or(0, |s| s.height as i32);
        (r.at.0 + col * r.step.0, r.at.1 + line * (h + r.step.1))
    }

    /// Half the travel of the position strip.
    fn half(&self) -> f32 {
        ((self.region.2 - 1).max(2) / 2) as f32
    }

    /// The position value of a pointer place.
    pub fn x_of(&self, mx: i32) -> f32 {
        let m = mx.clamp(self.region.0, self.region.0 + (self.region.2 - 1).max(0));
        (m - self.region.0) as f32 / self.half() - 1.0
    }
}

/// The script variable of a character's underwear (registered as 0x63 plus
/// the character number).
fn set_underwear(ctx: &mut ScreenCtx, number: u32, value: i32) {
    let id = 0x63 + number;
    let entry = ctx
        .vm
        .script()
        .header_entries
        .iter()
        .find(|&&(a, _)| a & 0xFFFF == id)
        .map(|&(a, i)| (a >> 16, i as usize));
    let slot = match entry {
        Some((0x102, i)) => ctx.vm.globals.get_mut(i),
        Some((0x103, i)) => ctx.vm.variables.get_mut(i),
        _ => None,
    };
    if let Some(v) = slot {
        *v = value;
    }
}

impl BuRoom {
    /// Builds the pictures of the shown characters that changed. One that
    /// cannot be built is hidden again.
    pub(super) fn load_figures(&mut self, ctx: &mut ScreenCtx) {
        let tint = self.back.tint;
        let effects = ctx.options.effects;
        for k in 0..self.place.chars.len() {
            if !self.place.chars[k].shown() {
                continue;
            }
            let name = self.place.picture_name(&ctx.options.dress, k);
            let hair = effects & FX_UNDER_HAIR;
            let same = |f: &(String, u32, crate::tint::Adjust, Rc<Picture>)| {
                f.0 == name && f.1 == hair && f.2 == tint
            };
            if self.place.chars[k].figure.as_ref().is_some_and(same) {
                continue;
            }
            let (eyes, stages) = bustup::cfg_counts(ctx.cfg);
            let base = bustup::Options::default();
            let opts = bustup::Options {
                hair: hair != 0,
                hair_suffix: bustup::hair_suffix(ctx.cfg),
                eye_frames: eyes.unwrap_or(base.eye_frames),
                outfit_stages: stages.unwrap_or(base.outfit_stages),
                start_stage: None,
            };
            match bustup::build_bustup(ctx.assets, &name, &opts) {
                Some(b) => {
                    let pic = Rc::new(b.render_tinted(0, tint));
                    self.place.chars[k].figure = Some((name, hair, tint, pic));
                }
                None => {
                    ctx.report(format!("bu mode: no standing picture {name}"));
                    let c = &mut self.place.chars[k];
                    (c.x, c.flags, c.figure) = (0.0, HIDDEN, None);
                    if self.place.selected == Some(k) {
                        self.place.selected = None;
                    }
                }
            }
        }
    }

    /// Where the picture of a character goes: the middle of its canvas is at
    /// its position, and a tall picture follows the view.
    pub(super) fn figure_place(
        &self,
        dress: &crate::dress::DressState,
        k: usize,
    ) -> Option<(i32, i32)> {
        let c = &self.place.chars[k];
        let (name, _, _, pic) = c.figure.as_ref()?;
        let centre = ((c.x + 1.0) * (self.size.0 / 2) as f32) as i32;
        let y = self.place.tall.as_ref().map_or(0, |t| {
            let first = crate::session::first_part(Some(pic.as_ref()));
            t.shift(3, name, first, self.size.1 as i32, dress.view)
        });
        Some((centre - pic.width as i32 / 2, y))
    }

    /// Draws the shown characters from the back to the front.
    pub(super) fn paint_figures(&self, canvas: &mut Canvas) {
        for &k in self.place.order.iter().rev() {
            let c = &self.place.chars[k];
            if let (true, Some((_, _, _, pic)), Some((x, y))) =
                (c.shown(), &c.figure, self.figure_place(&self.dress, k))
            {
                blit(canvas, pic, x, y, 255);
            }
        }
    }

    /// Starts a fade from the scene as it is.
    fn keep_scene(&mut self, ctx: &ScreenCtx) {
        let old = self.scene(ctx.ui, ctx.options.effects, ctx.options.window_color);
        self.fade = Some((old, ctx.now_ms));
    }

    /// Takes over the dress state that pictures and switches are read from
    /// where there is no context.
    pub(super) fn sync_dress(&mut self, ctx: &ScreenCtx) {
        self.dress.clone_from(&ctx.options.dress);
    }

    fn onoff_rect(&self, k: usize) -> (i32, i32, u32, u32) {
        let at = self.place.icon_at[k];
        let (w, h) = self
            .place
            .onoff
            .as_ref()
            .map_or((0, 0), |s| (s.width, s.height));
        (
            at.0 + self.place.onoff_at.0,
            at.1 + self.place.onoff_at.1,
            w,
            h,
        )
    }

    pub(super) fn place_hit(&self, x: i32, y: i32) -> Option<u32> {
        if let Some(v) = self.view.as_ref().and_then(|v| v.hit_at(x, y)) {
            return Some(match v {
                ViewHit::Preset(i) => ID_VIEW0 + i as u32,
                ViewHit::Meter => ID_METER,
            });
        }
        let p = &self.place;
        for (b, id) in [(&p.order_up, ID_ORDER_UP), (&p.order_down, ID_ORDER_DOWN)] {
            if b.as_ref().is_some_and(|b| on(b, x, y)) {
                return Some(id);
            }
        }
        for (i, t) in p.toggles.iter().enumerate() {
            if t.as_ref().is_some_and(|t| on(t, x, y)) {
                return Some(ID_TOGGLE0 + i as u32);
            }
        }
        let (rx, ry, rw, rh) = p.region;
        if inside(x, y, rx, ry, rw.max(0) as u32, rh.max(0) as u32) {
            return Some(ID_POS);
        }
        for (k, &c) in p.order.iter().enumerate().take(p.icon_at.len()) {
            let r = self.onoff_rect(k);
            if inside(x, y, r.0, r.1, r.2, r.3) {
                return Some(ID_ONOFF0 + k as u32);
            }
            let at = p.icon_at[k];
            if let Some(icon) = &p.chars[c].icon {
                if inside(x, y, at.0, at.1, icon.width, icon.height) {
                    return Some(ID_ICON0 + k as u32);
                }
            }
        }
        let (k, sw) = (p.selected?, p.switch.as_ref()?);
        for row in 0..ROWS.min(p.rows.len()) {
            for i in 0..p.row_len(k, row) {
                let at = p.switch_at(row, i);
                if inside(x, y, at.0, at.1, sw.width, sw.height)
                    && p.enabled(&self.dress, k, row, i)
                {
                    return Some(((row as u32 + 1) << 8) | i as u32);
                }
            }
        }
        None
    }

    /// Shows or hides the character of a place of the order.
    fn set_shown(&mut self, ctx: &mut ScreenCtx, k: usize, shown: bool) {
        self.keep_scene(ctx);
        let c = &mut self.place.chars[k];
        c.flags = if shown { 0 } else { HIDDEN };
        self.place.selected = shown.then_some(k);
        self.refresh(ctx);
    }

    fn click_switch(&mut self, ctx: &mut ScreenCtx, k: usize, row: usize, i: usize) {
        if !self.place.enabled(&ctx.options.dress, k, row, i) {
            return;
        }
        self.keep_scene(ctx);
        let table = Place::table(&self.place.chars[k]);
        match row {
            POSE => {
                self.place.chars[k].sel[POSE] = i;
                let n = self.place.row_len(k, FACE);
                let c = &mut self.place.chars[k];
                c.sel[FACE] = c.sel[FACE].min(n.saturating_sub(1));
            }
            VIEW => {
                if self.place.chars[k].sel[VIEW] != i {
                    ctx.options.dress.view[1] = 0;
                }
                self.place.chars[k].sel[VIEW] = i;
            }
            STAGE => {
                let v = self.place.ngng.get(i).copied().unwrap_or(0) as u8;
                let wear = self.place.wear_of(k, self.place.chars[k].sel[OUTFIT]) as usize;
                let base = self.place.base_body(&ctx.options.dress, k);
                if ctx.options.dress.global != 0 {
                    ctx.options.dress.global = u32::from(v) + 1;
                } else if ctx.options.dress.stage(table, 0) == 0 && !base {
                    ctx.options.dress.set_stage(table, wear, v);
                } else {
                    ctx.options.dress.set_stage(table, 0, v + 1);
                }
            }
            OUTFIT => self.change_outfit(ctx, k, i),
            UNDER => {
                self.place.chars[k].sel[UNDER] = i;
                set_underwear(ctx, self.place.chars[k].number, i as i32 + 1);
            }
            _ => self.place.chars[k].sel[FACE] = i,
        }
        self.sync_dress(ctx);
        self.refresh(ctx);
    }

    /// A new outfit keeps the stage and the pose where it has a picture for
    /// them, else takes another pose, then a later stage.
    fn change_outfit(&mut self, ctx: &mut ScreenCtx, k: usize, outfit: usize) {
        let p = &self.place;
        let c = &p.chars[k];
        let (view, pose) = (c.sel[VIEW], c.sel[POSE]);
        let stage = p.stage(&ctx.options.dress, k);
        let poses: Vec<usize> = std::iter::once(pose)
            .chain((0..p.pose_sig.len()).filter(|&i| i != pose))
            .collect();
        let found = (stage..p.ngng.len()).find_map(|s| {
            poses.iter().find_map(|&q| {
                (0..c.under)
                    .find(|&u| p.names.contains(&p.body(k, view, s, outfit, u, q)))
                    .map(|u| (s, q, u))
            })
        });
        let table = Place::table(c);
        let wear = p.wear_of(k, outfit) as usize;
        let ngng = p.ngng.clone();
        let c = &mut self.place.chars[k];
        c.sel[OUTFIT] = outfit;
        if let Some((s, q, u)) = found {
            (c.sel[POSE], c.sel[UNDER]) = (q, u);
            ctx.options
                .dress
                .set_stage(table, wear, ngng.get(s).copied().unwrap_or(0) as u8);
            set_underwear(ctx, self.place.chars[k].number, u as i32 + 1);
        }
        let n = self.place.row_len(k, FACE);
        let c = &mut self.place.chars[k];
        c.sel[FACE] = c.sel[FACE].min(n.saturating_sub(1));
    }

    pub(super) fn click_place(&mut self, ctx: &mut ScreenCtx, id: u32) {
        let selected = self.place.selected;
        match id {
            ID_ORDER_UP | ID_ORDER_DOWN => {
                let Some(k) = selected else { return };
                let at = self.place.order.iter().position(|&c| c == k).unwrap_or(0);
                let to = if id == ID_ORDER_UP {
                    at.checked_sub(1)
                } else {
                    Some(at + 1).filter(|&n| n < self.place.order.len())
                };
                if let Some(to) = to {
                    self.keep_scene(ctx);
                    self.place.order.swap(at, to);
                }
            }
            ID_POS => {
                if selected.is_some() {
                    self.place.dragging = true;
                    let (x, y) = self.mouse;
                    self.drag_place(ctx, x, y);
                }
            }
            i if (ID_TOGGLE0..ID_TOGGLE0 + 3).contains(&i) => {
                self.keep_scene(ctx);
                ctx.options.effects ^= TOGGLES[(i - ID_TOGGLE0) as usize].1;
                self.refresh(ctx);
            }
            i if (ID_VIEW0..ID_METER).contains(&i) => {
                ctx.options.dress.view[1] = i - ID_VIEW0;
                self.sync_dress(ctx);
            }
            ID_METER => {
                self.place.meter = true;
                let (x, y) = self.mouse;
                self.drag_place(ctx, x, y);
            }
            i if (ID_ONOFF0..ID_ICON0).contains(&i) => {
                let Some(&k) = self.place.order.get((i - ID_ONOFF0) as usize) else {
                    return;
                };
                let shown = self.place.chars[k].shown();
                self.set_shown(ctx, k, !shown);
            }
            i if (ID_ICON0..ID_SWITCH).contains(&i) => {
                let Some(&k) = self.place.order.get((i - ID_ICON0) as usize) else {
                    return;
                };
                // The chosen one is hidden, any other is chosen (and shown).
                if selected == Some(k) {
                    self.set_shown(ctx, k, false);
                } else if self.place.chars[k].shown() {
                    self.place.selected = Some(k);
                } else {
                    self.set_shown(ctx, k, true);
                }
            }
            i if i >= ID_SWITCH => {
                if let Some(k) = selected {
                    let (row, i) = ((i >> 8) as usize - 1, (i & 0xff) as usize);
                    if row < ROWS && i < self.place.row_len(k, row) {
                        self.click_switch(ctx, k, row, i);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn drag_place(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) {
        if self.place.meter {
            if let Some(v) = &self.view {
                set_view_pos(&mut ctx.options.dress, v.meter_value(y));
                self.sync_dress(ctx);
            }
        } else if let (true, Some(k)) = (self.place.dragging, self.place.selected) {
            self.place.chars[k].x = self.place.x_of(x);
        }
    }

    pub(super) fn release_view(&mut self) {
        self.place.meter = false;
    }

    pub(super) fn wheel_view(&mut self, ctx: &mut ScreenCtx, delta: i32) {
        let v = view_pos(&ctx.options.dress) - delta.signum() as f32 * WHEEL_STEP;
        set_view_pos(&mut ctx.options.dress, v);
        self.sync_dress(ctx);
    }

    pub(super) fn draw_place(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>) {
        let p = &self.place;
        let over = |id: u32| hover == Some(id);
        if let Some(b) = &p.base {
            blit(canvas, b, 0, 0, 255);
        }
        for (b, id) in [(&p.order_up, ID_ORDER_UP), (&p.order_down, ID_ORDER_DOWN)] {
            if let Some(b) = b {
                b.item
                    .draw(canvas, b.x, b.y, 1 + usize::from(over(id)), 255);
            }
        }
        for (i, t) in p.toggles.iter().enumerate() {
            if let Some(t) = t {
                let set = ctx.options.effects & TOGGLES[i].1 != 0;
                let f = 1 + 2 * usize::from(set) + usize::from(over(ID_TOGGLE0 + i as u32));
                t.item.draw(canvas, t.x, t.y, f, 255);
            }
        }
        for (k, &c) in p.order.iter().enumerate().take(p.icon_at.len()) {
            let chara = &p.chars[c];
            if let Some(icon) = &chara.icon {
                let f = if p.selected == Some(c) {
                    2
                } else {
                    usize::from(over(ID_ICON0 + k as u32))
                };
                let at = p.icon_at[k];
                icon.draw(canvas, at.0, at.1, f, 255);
            }
            if let Some(b) = &p.onoff {
                let r = self.onoff_rect(k);
                let f = 2 * usize::from(!chara.shown()) + usize::from(over(ID_ONOFF0 + k as u32));
                b.draw(canvas, r.0, r.1, f, 255);
            }
        }
        if let (Some(k), Some(sw)) = (p.selected, &p.switch) {
            for row in 0..ROWS.min(p.rows.len()) {
                let chosen = p.chosen(&ctx.options.dress, k, row);
                for i in 0..p.row_len(k, row) {
                    let f = if !p.enabled(&ctx.options.dress, k, row, i) {
                        2
                    } else {
                        usize::from(i == chosen)
                    };
                    let at = p.switch_at(row, i);
                    if let Some(part) = sw.frame(f) {
                        blit_part(canvas, part, at.0, at.1, 255);
                    }
                }
            }
        }
        if let (Some(k), Some(b)) = (p.selected, &p.pointer) {
            let x = b.x + (p.chars[k].x * p.half()).round() as i32;
            let f = usize::from(p.dragging || over(ID_POS));
            b.item.draw(canvas, x, b.y, f, 255);
        }
        if let Some(v) = &self.view {
            let hover = hover.and_then(|h| {
                (ID_VIEW0..ID_METER)
                    .contains(&h)
                    .then(|| ViewHit::Preset((h - ID_VIEW0) as usize))
            });
            v.paint(canvas, &ctx.options.dress, hover);
        }
    }
}
