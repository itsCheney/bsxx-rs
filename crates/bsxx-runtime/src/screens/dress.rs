//! The dress screen: sets the dress stage (0 to 6, a number that selects a
//! costume picture variant) for everybody, for all costumes of one
//! character, or for one costume, and holds the view controls.
//!
//! Everything comes from `bsxx.cfg`: `[dress screen]` (the panels, the
//! buttons, the costume records and their stage buttons), `[bustup
//! setting]` (through [`crate::dress::DressState`]) and `[free-sight
//! screen]` (the view controls). The state is `Options::dress`; the
//! session builds the character pictures again after the screen asks for it
//! (`DressState::request_reload`).
//!
//! Three panels, by the global stage and the selected character:
//!
//! | panel | when | left | right |
//! |---|---|---|---|
//! | landing | global stage 0, no character | modes, character buttons | view controls |
//! | all | global stage 1 to 7 | modes, stage buttons | view controls |
//! | individual | a character is selected | modes, character buttons | costume list, stage list, preview |

use super::button::{self, Strip, SysSound};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::bustup::name_parts;
use crate::compose::{blit, Canvas};
use crate::dress::DressState;
use crate::picture::{load_picture, Picture};
use bsxx_format::cfg::Section;

/// Frames of a button strip: 0 is only the shape, then normal, hover,
/// selected, and (costume buttons) not yet seen.
const NORMAL: usize = 1;
const HOVER: usize = 2;
const SELECTED: usize = 3;
const UNSEEN: usize = 4;

/// Stages a costume record lists.
const STAGES: usize = 7;

/// How far one wheel notch moves the free view position (Guess).
const WHEEL_STEP: f32 = 0.05;

/// A strip with its place.
struct Item {
    strip: Strip,
    x: i32,
    y: i32,
}

/// What the pointer can be over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Char(usize),
    /// The i-th stage button of the all panel.
    State(usize),
    Mode(usize),
    /// A costume record of the selected character.
    Costume(usize),
    /// The i-th stage slot of the selected costume record.
    Level(usize),
    Back,
    Special,
    /// 0 face, 1 bust, 2 hip.
    Preset(usize),
    /// The meter of the free view position.
    Meter,
}

/// One costume record of a character: `chNN dressMM`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    /// Costume number; 0 is the all-costumes record.
    wear: usize,
    /// Number of the `dressNN` picture.
    name: usize,
    /// For each stage the `levelN` picture number; 0 = no such stage.
    levels: [usize; STAGES],
}

/// The view controls of `[free-sight screen]`.
struct ViewControl {
    presets: [Option<Item>; 3],
    knob: Option<Item>,
    /// x0, y0, x1, y1 of the meter.
    region: (i32, i32, i32, i32),
}

/// One drawn button of the current panel.
struct Drawn<'a> {
    hit: Option<Hit>,
    strip: &'a Strip,
    x: i32,
    y: i32,
    frame: usize,
}

pub struct DressScreen {
    base: Picture,
    base2: Option<Picture>,
    modes: Vec<Item>,
    targets: Vec<Item>,
    states: Vec<Item>,
    back: Option<Item>,
    special: Option<Item>,
    /// By the number in `dressNN`.
    costumes: Vec<Option<Item>>,
    /// By `levelN` - 1.
    levels: Vec<Option<Item>>,
    ngng: Vec<usize>,
    records: Vec<Vec<Record>>,
    under_wear: Vec<u32>,
    dress_pos: (i32, i32),
    dress_space: (i32, i32),
    body_pos: (i32, i32),
    show_common: bool,
    /// The live character pictures stay visible behind the panel.
    show_bu: bool,
    view: Option<ViewControl>,
    max_strip: u32,
    size: (u32, u32),
    // State of the screen.
    ch: Option<usize>,
    sel: usize,
    pose: u32,
    preview: Option<Picture>,
    hover: Option<Hit>,
    press: Option<Hit>,
    dragging: bool,
}

fn flag(sec: &Section, key: &str) -> bool {
    sec.int(key).is_some_and(|v| v != 0)
}

fn load_item(ctx: &mut ScreenCtx, sec: &Section, key: &str) -> Option<Item> {
    let f = sec.list(key);
    let name = f.first().filter(|n| !n.is_empty())?;
    let frames = sec.int_list(key).get(1).copied().flatten().unwrap_or(1);
    let at = |i: usize| sec.int_list(key).get(i).copied().flatten().unwrap_or(0) as i32;
    let pic = load_picture(ctx.assets, name, ctx.size.0, ctx.size.1)?;
    Some(Item {
        strip: Strip::split(&pic, frames.max(1) as usize)?,
        x: at(2),
        y: at(3),
    })
}

/// `key0`, `key1`, ... while they exist.
fn numbered(ctx: &mut ScreenCtx, sec: &Section, prefix: &str, from: usize) -> Vec<Item> {
    let mut v = Vec::new();
    for i in from.. {
        match load_item(ctx, sec, &format!("{prefix}{i}")) {
            Some(it) => v.push(it),
            None => break,
        }
    }
    v
}

fn load_records(sec: &Section) -> Vec<Vec<Record>> {
    let mut out = Vec::new();
    for ch in 1.. {
        let mut list = Vec::new();
        for m in 1.. {
            let v = sec.int_list(&format!("ch{ch:02} dress{m:02}"));
            if v.len() < 2 {
                break;
            }
            let n = |i: usize| v.get(i).copied().flatten().unwrap_or(0).max(0) as usize;
            let mut levels = [0; STAGES];
            for (k, l) in levels.iter_mut().enumerate() {
                *l = n(2 + k);
            }
            list.push(Record {
                wear: n(0),
                name: n(1),
                levels,
            });
        }
        if list.is_empty() {
            break;
        }
        out.push(list);
    }
    out
}

impl DressScreen {
    /// Loads the screen from `[dress screen]`. `None` when the game has no
    /// such section or no base picture.
    pub fn open(ctx: &mut ScreenCtx) -> Option<DressScreen> {
        let cfg = ctx.cfg?;
        let sec = cfg.section("dress screen")?;
        let (w, h) = ctx.size;
        let base = load_picture(ctx.assets, sec.get("base")?, w, h)?;
        let base2 = sec
            .get("base2")
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        let modes = numbered(ctx, sec, "mode", 0);
        let targets = numbered(ctx, sec, "target", 0);
        let states = numbered(ctx, sec, "common state", 0);
        let mut costumes = Vec::new();
        for i in 0..100 {
            let it = load_item(ctx, sec, &format!("dress{i:02}"));
            if it.is_none() && i > 0 && costumes.get(i - 1).is_some_and(Option::is_none) {
                break;
            }
            costumes.push(it);
        }
        let mut levels = Vec::new();
        for i in 1..1000 {
            let it = load_item(ctx, sec, &format!("level{i}"));
            if it.is_none() && levels.last().is_some_and(Option::is_none) {
                break;
            }
            levels.push(it);
        }
        let pair = |k: &str| {
            let v = sec.int_list(k);
            (
                v.first().copied().flatten().unwrap_or(0) as i32,
                v.get(1).copied().flatten().unwrap_or(0) as i32,
            )
        };
        let ngng: Vec<usize> = sec
            .int_list("ngng convert table")
            .into_iter()
            .map(|v| v.unwrap_or(0).max(0) as usize)
            .collect();
        let under_wear = (1..=5)
            .map(|n| sec.int(&format!("ch{n} under wear")).unwrap_or(0).max(0) as u32)
            .collect();
        let view = if flag(sec, "enable view control") {
            cfg.section("free-sight screen").map(|fs| {
                let r = fs.int_list("meter region");
                let g = |i: usize| r.get(i).copied().flatten().unwrap_or(0) as i32;
                ViewControl {
                    presets: [
                        load_item(ctx, fs, "face button"),
                        load_item(ctx, fs, "bust button"),
                        load_item(ctx, fs, "hip button"),
                    ],
                    knob: load_item(ctx, fs, "knob"),
                    region: (g(0), g(1), g(2), g(3)),
                }
            })
        } else {
            None
        };
        ctx.options.dress.hide_bustups = false;
        let max_strip = cfg
            .section("bustup setting")
            .and_then(|b| b.int("max strip"))
            .map_or(7, |v| if v == 0 { 6 } else { v.clamp(1, 9) as u32 });
        Some(DressScreen {
            base,
            base2,
            modes,
            targets,
            states,
            back: load_item(ctx, sec, "back button"),
            special: load_item(ctx, sec, "special bu button"),
            costumes,
            levels,
            ngng,
            records: load_records(sec),
            under_wear,
            dress_pos: pair("dress pos"),
            dress_space: pair("dress space"),
            body_pos: pair("whole body pos"),
            show_common: sec.int("show common button").is_none_or(|v| v != 0),
            show_bu: sec.int("show bu").is_none_or(|v| v != 0),
            view,
            max_strip,
            size: ctx.size,
            ch: None,
            sel: 0,
            pose: 0,
            preview: None,
            hover: None,
            press: None,
            dragging: false,
        })
    }

    /// The stage number the i-th stage button stands for.
    fn stage_of(&self, i: usize) -> usize {
        self.ngng.get(i).copied().unwrap_or(i)
    }

    fn records_of(&self, ch: usize) -> &[Record] {
        self.records.get(ch).map_or(&[], Vec::as_slice)
    }

    fn costume_pos(&self, ch: usize, i: usize) -> (i32, i32) {
        let rec = &self.records_of(ch)[i];
        if rec.wear == 0 {
            if let Some(a) = self.costumes.first().and_then(Option::as_ref) {
                return (a.x, a.y);
            }
        }
        (
            self.dress_pos.0 + self.dress_space.0 * i as i32,
            self.dress_pos.1 + self.dress_space.1 * i as i32,
        )
    }

    /// Whether the record is the selected costume's all-costumes entry.
    fn is_all(&self, ch: usize, i: usize) -> bool {
        self.records_of(ch).get(i).is_some_and(|r| r.wear == 0)
    }

    /// Whether the stage `k` of the selected record shows as chosen.
    fn stage_chosen(&self, st: &DressState, ch: usize, k: usize) -> bool {
        let Some(rec) = self.records_of(ch).get(self.sel) else {
            return false;
        };
        if rec.wear == 0 {
            st.stage(ch, 0) as usize == k + 1
        } else {
            st.stage(ch, rec.wear) as usize == k
        }
    }

    fn mode_selected(&self, st: &DressState, i: usize) -> bool {
        match i {
            0 => st.global == 0,
            1 => st.global != 0,
            _ => self.ch.is_none(),
        }
    }

    /// The buttons of the current panel in drawing order, and the index in
    /// that list where the preview picture goes.
    fn drawn<'a>(&'a self, st: &DressState, hover: Option<Hit>) -> (Vec<Drawn<'a>>, usize) {
        let mut v: Vec<Drawn<'a>> = Vec::new();
        let hov = |h: Hit| if hover == Some(h) { HOVER } else { NORMAL };
        let push = |v: &mut Vec<Drawn<'a>>, hit: Option<Hit>, it: &'a Item, frame: usize| {
            v.push(Drawn {
                hit,
                strip: &it.strip,
                x: it.x,
                y: it.y,
                frame,
            })
        };
        let mut preview_at = 0;
        match self.ch {
            None if st.global == 0 => {
                for (i, it) in self.targets.iter().enumerate() {
                    push(&mut v, Some(Hit::Char(i)), it, hov(Hit::Char(i)));
                }
            }
            None => {
                let chosen = st.global as usize - 1;
                for (i, it) in self.states.iter().enumerate() {
                    let f = if self.stage_of(i) == chosen {
                        SELECTED
                    } else {
                        hov(Hit::State(i))
                    };
                    push(&mut v, Some(Hit::State(i)), it, f);
                }
            }
            Some(ch) => {
                if self.show_common {
                    for (i, it) in self.targets.iter().enumerate() {
                        let f = if i == ch { SELECTED } else { hov(Hit::Char(i)) };
                        push(&mut v, Some(Hit::Char(i)), it, f);
                    }
                }
            }
        }
        if self.ch.is_none() || self.show_common {
            for (i, it) in self.modes.iter().enumerate() {
                let f = if self.mode_selected(st, i) {
                    SELECTED
                } else {
                    hov(Hit::Mode(i))
                };
                push(&mut v, Some(Hit::Mode(i)), it, f);
            }
        }
        if let Some(ch) = self.ch {
            preview_at = v.len();
            for (i, rec) in self.records_of(ch).iter().enumerate() {
                let Some(Some(it)) = self.costumes.get(rec.name) else {
                    continue;
                };
                let (x, y) = self.costume_pos(ch, i);
                let f = if !st.is_seen(ch, rec.wear) {
                    UNSEEN
                } else if i == self.sel {
                    SELECTED
                } else {
                    hov(Hit::Costume(i))
                };
                v.push(Drawn {
                    hit: Some(Hit::Costume(i)),
                    strip: &it.strip,
                    x,
                    y,
                    frame: f,
                });
            }
            let cur = self.records_of(ch).get(self.sel);
            if let Some(rec) = cur.filter(|r| st.is_seen(ch, r.wear)) {
                for (k, &l) in rec.levels.iter().enumerate() {
                    let Some(Some(it)) = l.checked_sub(1).and_then(|l| self.levels.get(l)) else {
                        continue;
                    };
                    let f = if self.stage_chosen(st, ch, self.stage_of(k)) {
                        SELECTED
                    } else {
                        hov(Hit::Level(k))
                    };
                    push(&mut v, Some(Hit::Level(k)), it, f);
                }
            }
        }
        if let Some(it) = &self.special {
            push(&mut v, Some(Hit::Special), it, hov(Hit::Special));
        }
        if let Some(it) = &self.back {
            push(&mut v, Some(Hit::Back), it, hov(Hit::Back));
        }
        if self.ch.is_none() {
            if let Some(vc) = &self.view {
                let preset = st.view[1] as usize;
                for (i, it) in vc.presets.iter().enumerate() {
                    if let Some(it) = it {
                        let f = if preset == i {
                            SELECTED
                        } else {
                            hov(Hit::Preset(i))
                        };
                        push(&mut v, Some(Hit::Preset(i)), it, f);
                    }
                }
            }
        }
        (v, preview_at)
    }

    /// The topmost button under the point that can be clicked: the frame is
    /// not a selected or unseen one and the pixel is not clear.
    fn hit_at(&self, st: &DressState, x: i32, y: i32) -> Option<Hit> {
        if self.ch.is_none() {
            if let Some(vc) = &self.view {
                let (x0, y0, x1, y1) = vc.region;
                if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
                    return Some(Hit::Meter);
                }
            }
        }
        let (list, _) = self.drawn(st, None);
        list.iter().rev().find_map(|d| {
            let hit = d.hit?;
            (d.frame < SELECTED && d.strip.pixel(d.frame, x - d.x, y - d.y)[3] > 0).then_some(hit)
        })
    }

    fn view_pos(st: &DressState) -> f32 {
        f32::from_bits(st.view[0]).clamp(0.0, 1.0)
    }

    fn set_view_pos(st: &mut DressState, v: f32) {
        st.view = [v.clamp(0.0, 1.0).to_bits(), 3];
    }

    fn meter_value(&self, y: i32) -> f32 {
        let Some(vc) = &self.view else { return 0.0 };
        let kh = vc.knob.as_ref().map_or(0, |k| k.strip.height as i32);
        let span = (vc.region.3 - vc.region.1 - kh).max(1) as f32;
        ((y - vc.region.1 - kh / 2) as f32 / span).clamp(0.0, 1.0)
    }

    /// Selects a character: its costume list opens on the all entry when
    /// that is on, else on the costume a live picture of the character
    /// wears (and keeps its pose), else on the all entry.
    fn select_char(&mut self, ctx: &mut ScreenCtx, ch: usize) {
        self.ch = Some(ch);
        ctx.options.dress.hide_bustups = self.show_bu;
        self.sel = self.records_of(ch).len().saturating_sub(1);
        self.pose = 0;
        if ctx.options.dress.stage(ch, 0) == 0 {
            let live = ctx.options.dress.live.iter().find_map(|n| {
                let (c, wear) = name_parts(n)?;
                (c == ch).then(|| (wear, n.as_bytes()[8]))
            });
            if let Some((wear, pose)) = live {
                if let Some(i) = self.records_of(ch).iter().position(|r| r.wear == wear) {
                    self.sel = i;
                    self.pose = u32::from(pose.wrapping_sub(b'0')) % 10;
                }
            }
        }
        self.load_preview(ctx);
    }

    /// Looks up the preview picture of the selected costume.
    fn load_preview(&mut self, ctx: &mut ScreenCtx) {
        self.preview = None;
        let Some(ch) = self.ch else { return };
        let Some(rec) = self.records_of(ch).get(self.sel) else {
            return;
        };
        if rec.wear == 0 {
            return;
        }
        let wear = rec.wear;
        let stage = ctx.options.dress.stage(ch, wear) as u32;
        let under = self.under_wear.get(ch).copied().unwrap_or(0);
        let pose = if self.pose == 0 { 1 } else { self.pose };
        let name = |stage: u32, pose: u32| {
            format!(
                "co{:02}{}{:02}{}",
                ch + 1,
                stage.min(9),
                wear % 100,
                pose.min(9)
            )
        };
        let mut tries = vec![name(stage, pose)];
        tries.extend((stage..self.max_strip).map(|s| name(s, pose)));
        for p in 1..=under {
            tries.extend((stage..self.max_strip).map(|s| name(s, p)));
        }
        self.preview = tries
            .iter()
            .find_map(|n| load_picture(ctx.assets, n, ctx.size.0, ctx.size.1));
    }

    fn leave_char(&mut self, ctx: &mut ScreenCtx) {
        self.ch = None;
        self.preview = None;
        ctx.options.dress.hide_bustups = false;
        ctx.options.dress.request_reload();
    }

    fn back(&mut self, ctx: &mut ScreenCtx) {
        if self.ch.is_some() {
            self.leave_char(ctx);
        } else {
            ctx.options.dress.hide_bustups = false;
            ctx.options.dress.request_reload();
            ctx.close(ScreenResult::Resume);
        }
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, hit: Hit) {
        match hit {
            Hit::Char(c) => self.select_char(ctx, c),
            Hit::State(i) => {
                ctx.options.dress.global = self.stage_of(i) as u32 + 1;
                ctx.options.dress.request_reload();
            }
            Hit::Mode(i) => {
                ctx.options.dress.global = u32::from(i == 1);
                if self.ch.is_some() {
                    self.leave_char(ctx);
                } else {
                    ctx.options.dress.request_reload();
                }
            }
            Hit::Costume(i) => {
                let Some(ch) = self.ch else { return };
                self.sel = i;
                let all = self.is_all(ch, i);
                ctx.options.dress.set_stage(ch, 0, u8::from(all));
                self.load_preview(ctx);
            }
            Hit::Level(k) => {
                let Some(ch) = self.ch else { return };
                let Some(rec) = self.records_of(ch).get(self.sel) else {
                    return;
                };
                let (wear, stage) = (rec.wear, self.stage_of(k));
                if wear == 0 {
                    ctx.options.dress.set_stage(ch, 0, stage as u8 + 1);
                } else {
                    ctx.options.dress.set_stage(ch, wear, stage as u8);
                }
                self.load_preview(ctx);
            }
            Hit::Back => self.back(ctx),
            Hit::Special => {
                ctx.options.dress.hide_bustups = false;
                ctx.options.dress.request_reload();
                ctx.close(ScreenResult::Resume);
            }
            Hit::Preset(i) => {
                let st = &mut ctx.options.dress;
                st.view[1] = i as u32;
            }
            Hit::Meter => {}
        }
    }

    fn paint(&self, st: &DressState, canvas: &mut Canvas, hover: Option<Hit>) {
        let base = match (&self.base2, self.ch) {
            (Some(b2), Some(_)) => b2,
            _ => &self.base,
        };
        blit(canvas, base, 0, 0, 255);
        let (list, preview_at) = self.drawn(st, hover);
        for (i, d) in list.iter().enumerate() {
            if i == preview_at {
                self.paint_preview(canvas);
            }
            d.strip.draw(canvas, d.x, d.y, d.frame, 255);
        }
        if preview_at >= list.len() {
            self.paint_preview(canvas);
        }
        if self.ch.is_none() {
            if let Some(vc) = &self.view {
                if let Some(k) = &vc.knob {
                    let span = (vc.region.3 - vc.region.1 - k.strip.height as i32).max(0);
                    let y = vc.region.1 + (Self::view_pos(st) * span as f32).round() as i32;
                    k.strip.draw(canvas, vc.region.0, y, 0, 255);
                }
            }
        }
    }

    fn paint_preview(&self, canvas: &mut Canvas) {
        if let Some(p) = &self.preview {
            let (w, h) = (p.width as i32, p.height as i32);
            let x = self.size.0 as i32 / 2 + self.body_pos.0 - w / 2;
            let y = self.size.1 as i32 / 2 + self.body_pos.1 - h / 2;
            blit(canvas, p, x, y, 255);
        }
    }

    fn point(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) -> Option<Hit> {
        let at = self.hit_at(&ctx.options.dress, x, y);
        if at != self.hover && at.is_some() {
            button::play(ctx, SysSound::Check);
        }
        self.hover = at;
        at
    }
}

impl Screen for DressScreen {
    fn name(&self) -> &str {
        "dress"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => {
                let at = self.point(ctx, x, y);
                if self.dragging && self.ch.is_none() {
                    let v = self.meter_value(y);
                    Self::set_view_pos(&mut ctx.options.dress, v);
                }
                let _ = at;
            }
            Input::Down(x, y) => {
                let at = self.point(ctx, x, y);
                self.press = at;
                if at == Some(Hit::Meter) {
                    self.dragging = true;
                    let v = self.meter_value(y);
                    Self::set_view_pos(&mut ctx.options.dress, v);
                }
            }
            Input::Up(x, y) => {
                self.dragging = false;
                let at = self.point(ctx, x, y);
                if let Some(h) = self.press.take() {
                    if at == Some(h) {
                        self.fire(ctx, h);
                    }
                }
            }
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => self.back(ctx),
            Input::Wheel(d) if self.ch.is_none() && self.view.is_some() => {
                let st = &mut ctx.options.dress;
                let v = Self::view_pos(st) - d.signum() as f32 * WHEEL_STEP;
                Self::set_view_pos(st, v);
            }
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        self.paint(&ctx.options.dress, canvas, self.hover);
    }

    fn buttons(&self) -> Vec<(i32, i32)> {
        let st = DressState::default();
        let (list, _) = self.drawn(&st, None);
        list.iter()
            .map(|d| {
                (
                    d.x + d.strip.width as i32 / 2,
                    d.y + d.strip.height as i32 / 2,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, strip_pic, vm_after, Rig};

    /// Small panel: 20 x 10 buttons. Costume 1 and the all entry are seen,
    /// costume 2 is not. Stage buttons 1 to 4 sit on the right.
    const CFG: &str = "[bustup setting]\nmax strip = 4\n\
        ch1 max wear no = 2\nch1 displayed wear = 1\nch1 nude = 0\n\
        ch2 max wear no = 1\nch2 displayed wear = 1\nch2 nude = 0\n\
        [dress screen]\nbase = base\nbase2 = base2\nshow bu = 1\nshow common button = 1\n\
        enable view control = 1\nwhole body pos = 0, 0\n\
        mode0 = mode, 4, 10, 10\nmode1 = mode, 4, 10, 30\nmode2 = mode, 4, 10, 50\n\
        target0 = who, 4, 10, 80\ntarget1 = who, 4, 10, 100\n\
        common state0 = cs, 4, 10, 80\ncommon state1 = cs, 4, 10, 100\n\
        back button = back, 3, 150, 0\n\
        dress00 = cost, 5, 100, 10\ndress01 = cost, 5\ndress02 = cost, 5\n\
        dress pos = 100, 30\ndress space = 0, 15\n\
        level1 = lv, 4, 100, 100\nlevel2 = lv, 4, 100, 120\nlevel3 = lv, 4, 100, 140\n\
        ngng convert table = 0, 1, 2, 3\n\
        ch1 under wear = 2\n\
        ch01 dress01 = 1, 1, 1, 2, 0, 0, 0, 0, 3\n\
        ch01 dress02 = 2, 2, 1, 0, 0, 0, 0, 0, 3\n\
        ch01 dress03 = 0, 0, 1, 2, 0, 0, 0, 0, 3\n\
        [free-sight screen]\nmeter region = 180, 20, 190, 120\n\
        face button = pre, 4, 150, 20\nbust button = pre, 4, 150, 40\n\
        hip button = pre, 4, 150, 60\nknob = knob, 1, 180, 20\n";

    fn rig() -> Rig {
        let mut r = Rig::new(vm_after(&[msg("x")], &[]), CFG, (200, 140));
        for (n, w, h, f) in [
            ("mode", 20, 10, 4),
            ("who", 20, 10, 4),
            ("cs", 20, 10, 4),
            ("back", 20, 10, 3),
            ("cost", 20, 10, 5),
            ("lv", 20, 10, 4),
            ("pre", 20, 10, 4),
            ("knob", 10, 10, 1),
        ] {
            r.assets.add(n, strip_pic(w, h, f));
        }
        r.assets.add("base", strip_pic(200, 140, 1));
        r.assets.add("base2", strip_pic(200, 140, 1));
        r.options.dress = DressState::from_cfg(r.cfg.as_ref());
        r
    }

    fn click(d: &mut DressScreen, ctx: &mut ScreenCtx, x: i32, y: i32) {
        d.input(ctx, Input::Move(x, y));
        d.input(ctx, Input::Down(x, y));
        d.input(ctx, Input::Up(x, y));
    }

    fn closed(ctx: &mut ScreenCtx) -> bool {
        matches!(ctx.take_request(), Some(ScreenStep::Close(_)))
    }

    #[test]
    fn needs_the_section_and_a_base_picture() {
        let mut r = rig();
        r.assets = Default::default();
        assert!(DressScreen::open(&mut r.ctx()).is_none());
        let mut r = rig();
        r.cfg = None;
        assert!(DressScreen::open(&mut r.ctx()).is_none());
    }

    #[test]
    fn modes_and_stage_buttons_set_the_global_stage() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut d = DressScreen::open(&mut ctx).unwrap();
        // Landing: mode 1 (all) turns the global stage on, clothed first.
        click(&mut d, &mut ctx, 15, 35);
        assert_eq!(ctx.options.dress.global, 1);
        assert!(ctx.options.dress.take_reload());
        // All panel: the second stage button.
        click(&mut d, &mut ctx, 15, 105);
        assert_eq!(ctx.options.dress.global, 2);
        assert!(ctx.options.dress.take_reload());
        // The chosen mode cannot be clicked again; mode 0 turns it off.
        click(&mut d, &mut ctx, 15, 35);
        assert_eq!(ctx.options.dress.global, 2);
        click(&mut d, &mut ctx, 15, 15);
        assert_eq!(ctx.options.dress.global, 0);
    }

    #[test]
    fn a_character_opens_its_costumes() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut d = DressScreen::open(&mut ctx).unwrap();
        click(&mut d, &mut ctx, 15, 105);
        assert_eq!(d.ch, Some(1));
        assert!(ctx.options.dress.hide_bustups);
        // Character 1 (index 0) has records; the all entry is selected.
        click(&mut d, &mut ctx, 15, 85);
        assert_eq!((d.ch, d.sel), (Some(0), 2));
        assert_eq!(d.records_of(0).len(), 3);
        // The unseen costume (wear 2, record 1) does not react.
        click(&mut d, &mut ctx, 105, 50);
        assert_eq!(d.sel, 2);
        // Costume 1 (record 0) at 100,30: choosing it switches the all
        // mode off; its second stage button sets the costume's stage.
        ctx.options.dress.set_stage(0, 0, 3);
        click(&mut d, &mut ctx, 105, 35);
        assert_eq!(d.sel, 0);
        assert_eq!(ctx.options.dress.stage(0, 0), 0);
        click(&mut d, &mut ctx, 105, 125);
        assert_eq!(ctx.options.dress.stage(0, 1), 1);
        // The all entry: its stage button gives k + 1 in element 0 and
        // does not touch the costume's own byte.
        click(&mut d, &mut ctx, 105, 15);
        assert_eq!(ctx.options.dress.stage(0, 0), 1);
        click(&mut d, &mut ctx, 105, 125);
        assert_eq!(ctx.options.dress.stage(0, 0), 2);
        assert_eq!(ctx.options.dress.stage(0, 1), 1);
    }

    #[test]
    fn a_seen_costume_can_be_chosen() {
        let mut r = rig();
        r.options.dress.mark_seen(0, 2);
        let mut ctx = r.ctx();
        let mut d = DressScreen::open(&mut ctx).unwrap();
        click(&mut d, &mut ctx, 15, 85);
        click(&mut d, &mut ctx, 105, 50);
        assert_eq!(d.sel, 1);
        // Only the stages the record has: the second one is missing.
        click(&mut d, &mut ctx, 105, 125);
        assert_eq!(ctx.options.dress.stage(0, 2), 0);
        click(&mut d, &mut ctx, 105, 145);
        assert_eq!(ctx.options.dress.stage(0, 2), 6);
    }

    #[test]
    fn a_picture_on_screen_picks_the_costume_and_the_pose() {
        let mut r = rig();
        r.options.dress.mark_seen(0, 2);
        r.options.dress.live = vec!["bu01f0022a11".to_string()];
        let mut ctx = r.ctx();
        let mut d = DressScreen::open(&mut ctx).unwrap();
        click(&mut d, &mut ctx, 15, 85);
        assert_eq!((d.sel, d.pose), (1, 2));
        // With the all entry on, that wins.
        ctx.options.dress.set_stage(0, 0, 1);
        d.input(&mut ctx, Input::RightDown(1, 1));
        click(&mut d, &mut ctx, 15, 85);
        assert_eq!(d.sel, 2);
    }

    #[test]
    fn back_leaves_the_character_then_the_screen() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut d = DressScreen::open(&mut ctx).unwrap();
        click(&mut d, &mut ctx, 15, 85);
        assert!(!closed(&mut ctx));
        // The back button at 150,0.
        click(&mut d, &mut ctx, 155, 5);
        assert_eq!(d.ch, None);
        assert!(!ctx.options.dress.hide_bustups);
        assert!(ctx.options.dress.take_reload());
        assert!(!closed(&mut ctx));
        // Right click and Tab on the landing panel close and reload.
        d.input(&mut ctx, Input::RightDown(1, 1));
        assert!(closed(&mut ctx));
        assert!(ctx.options.dress.take_reload());
        d.input(&mut ctx, Input::Key(KeyCode::Tab));
        assert!(closed(&mut ctx));
        click(&mut d, &mut ctx, 155, 5);
        assert!(closed(&mut ctx));
    }

    #[test]
    fn the_preview_searches_upward_then_over_poses() {
        let mut r = rig();
        r.assets.add("co010011", strip_pic(20, 20, 1));
        r.assets.add("co012012", strip_pic(10, 30, 1));
        let mut ctx = r.ctx();
        let mut d = DressScreen::open(&mut ctx).unwrap();
        click(&mut d, &mut ctx, 15, 85);
        click(&mut d, &mut ctx, 105, 35);
        let p = d.preview.as_ref().unwrap();
        assert_eq!((p.width, p.height), (20, 20));
        // Stage 1 has no picture with pose 1; the same pose is tried at the
        // stages above, then the other poses from stage 1 up.
        ctx.options.dress.set_stage(0, 1, 1);
        d.load_preview(&mut ctx);
        let p = d.preview.as_ref().unwrap();
        assert_eq!((p.width, p.height), (10, 30));
        // None at all: no preview. The all entry shows none either.
        ctx.options.dress.set_stage(0, 1, 3);
        d.load_preview(&mut ctx);
        assert!(d.preview.is_none());
        click(&mut d, &mut ctx, 105, 15);
        assert!(d.preview.is_none());
    }

    #[test]
    fn view_controls_set_the_preset_and_the_position() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut d = DressScreen::open(&mut ctx).unwrap();
        click(&mut d, &mut ctx, 155, 45);
        assert_eq!(ctx.options.dress.view[1], 1);
        // The meter: the bottom gives 1, the top 0; it is the free preset.
        click(&mut d, &mut ctx, 185, 120);
        assert_eq!(ctx.options.dress.view[1], 3);
        assert_eq!(DressScreen::view_pos(&ctx.options.dress), 1.0);
        click(&mut d, &mut ctx, 185, 20);
        assert_eq!(DressScreen::view_pos(&ctx.options.dress), 0.0);
        d.input(&mut ctx, Input::Wheel(-1));
        assert!((DressScreen::view_pos(&ctx.options.dress) - WHEEL_STEP).abs() < 1e-6);
        // Not on the individual panel.
        click(&mut d, &mut ctx, 15, 85);
        click(&mut d, &mut ctx, 155, 25);
        assert_eq!(ctx.options.dress.view[1], 3);
    }

    #[test]
    fn it_draws_the_panel_for_the_state() {
        let mut r = rig();
        let mut ctx = r.ctx();
        let mut d = DressScreen::open(&mut ctx).unwrap();
        let opts = ctx.options.clone();
        let cfg = None;
        let vm = vm_after(&[msg("x")], &[]);
        let dctx = DrawCtx {
            now_ms: 0,
            size: (200, 140),
            cfg,
            ui: None,
            options: &opts,
            vm: &vm,
        };
        let mut c = Canvas::new(200, 140);
        d.draw(&dctx, &mut c);
        // Landing: the mode strip is drawn, first frame set apart (frame 1
        // has the value 10 in the test strips).
        let at = ((15 * 200 + 15) * 4) as usize;
        assert!(c.rgba[at].abs_diff(30) <= 1, "the chosen mode is frame 3");
        d.input(&mut ctx, Input::Move(15, 35));
        let mut c2 = Canvas::new(200, 140);
        d.draw(&dctx, &mut c2);
        let at = ((35 * 200 + 15) * 4) as usize;
        assert!(c2.rgba[at].abs_diff(20) <= 1, "hover is frame 2");
    }
}
