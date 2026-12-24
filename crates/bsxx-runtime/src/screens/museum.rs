//! The museum: the title's extra mode.
//!
//! A frame with five mode buttons (BGM, background voices, CG, scenes,
//! standing pictures) and a button back to the title; the mode's own page is
//! drawn inside it. Which buttons work is a bit mask in the script's `@`
//! variable that `mode state` of `[museum phase]` names.
//!
//! The CG mode is the gallery of `cg.rs`; the other modes are rooms
//! ([`Room`]) of their own modules: `bgm`, `bgv`, `scene` and `bu`.

use super::button::{self, Strip, SysSound};
use super::cg::{inside, strip_entry, Gallery, GalleryHit, Placed, Viewer};
use super::{DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, Picture};
use bsxx_format::script::{Script, GLOBAL_TABLE};

pub const MODES: usize = 5;
/// The modes, in the order of the buttons (Read).
pub const MODE_NAMES: [&str; MODES] = ["BGM", "bgv", "CG", "scene", "bu"];
const MODE_SECTIONS: [&str; MODES] = [
    "museum phase - bgm",
    "museum phase - bgv",
    "museum phase - cg",
    "museum phase - scene",
    "museum phase - bu",
];
pub const MODE_BGM: usize = 0;
pub const MODE_BGV: usize = 1;
pub const MODE_CG: usize = 2;
pub const MODE_SCENE: usize = 3;
pub const MODE_BU: usize = 4;

/// The mode of each button: the 2012 engine has no bgv mode (Read).
const KINDS: [usize; MODES] = [MODE_BGM, MODE_BGV, MODE_CG, MODE_SCENE, MODE_BU];
const KINDS_2012: [usize; 4] = [MODE_BGM, MODE_CG, MODE_SCENE, MODE_BU];
/// Hit ids of the original's tables: mode buttons from here, and the way
/// back to the title.
pub const HIT_MODE0: u8 = 0x6b;
pub const HIT_BACK: u8 = 0x7d;

/// The frames of a mode button (Read).
const NORMAL: usize = 0;
const HOVER: usize = 1;
const SELECTED: usize = 2;
const LOCKED: usize = 3;

const FADE_MS: u64 = 500;

/// What the museum keeps between visits (the original keeps it in the
/// museum object for the whole run). Only the scene playlist is saved, in
/// the museum lists of the common file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MuseumMemory {
    /// The mode shown last.
    pub mode: usize,
    pub cg_page: usize,
    pub scene_page: usize,
    /// The scene switch: false plays at once, true adds to the playlist.
    pub scene_add: bool,
    /// The ten playlists (Read: each page button of the overlay is a list
    /// of its own), as positions in `scene.dat`. Empty until first used.
    pub playlist: Vec<Vec<usize>>,
    /// The same scenes as the common file keeps them: page, position on
    /// the page and the extra word. Same shape as `playlist` once
    /// `playlist_ready` is set.
    pub playlist_keys: Vec<Vec<[u32; 3]>>,
    /// False after a common file was loaded, until the scene page has
    /// turned the keys into positions (only it has `scene.dat`).
    pub playlist_ready: bool,
    /// The list the overlay shows and adds to.
    pub playlist_list: usize,
    /// The first row of that list shown (the scroll bar).
    pub playlist_row: usize,
    /// The BGM room's current track (0 based) and whether it plays.
    pub track: Option<usize>,
    pub playing: bool,
}

/// One mode's page, other than the CG gallery. A room draws inside the
/// museum's frame and answers to hit ids of its own.
pub trait Room {
    /// The id of what is under a point.
    fn hit(&self, x: i32, y: i32) -> Option<u32>;

    /// A click on the thing with this id.
    fn click(&mut self, ctx: &mut ScreenCtx, id: u32);

    /// Whether the room covers the museum's own buttons (an overlay).
    fn modal(&self) -> bool {
        false
    }

    /// The pointer went down at a point; returns whether the room holds the
    /// pointer from now on (a slider). Moves then come to [`Room::drag`].
    fn press(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) -> bool {
        let _ = (ctx, x, y);
        false
    }

    fn drag(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) {
        let _ = (ctx, x, y);
    }

    /// The pointer moved; `hover` is what [`Room::hit`] finds there.
    fn pointer(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32, hover: Option<u32>) {
        let _ = (ctx, x, y, hover);
    }

    /// The left button came up.
    fn release(&mut self, ctx: &mut ScreenCtx) {
        let _ = ctx;
    }

    /// The right or middle button; true when the room used it.
    fn button(&mut self, ctx: &mut ScreenCtx, ev: Input) -> bool {
        let _ = (ctx, ev);
        false
    }

    /// A key; true when the room used it.
    fn key(&mut self, ctx: &mut ScreenCtx, key: KeyCode) -> bool {
        let _ = (ctx, key);
        false
    }

    /// Text the input method committed.
    fn text(&mut self, ctx: &mut ScreenCtx, text: &str) {
        let _ = (ctx, text);
    }

    /// Where typed text goes, when the room takes text now.
    fn text_area(&self) -> Option<(i32, i32, i32, i32)> {
        None
    }

    /// The wheel turned over a point; positive is up.
    fn wheel(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32, delta: i32) {
        let _ = (ctx, x, y, delta);
    }

    /// The way back (right click, Tab); true when the room used it
    /// and the museum stays.
    fn back(&mut self, ctx: &mut ScreenCtx) -> bool {
        let _ = ctx;
        false
    }

    /// Whether the room has been left (the museum then goes back to its
    /// first mode).
    fn finished(&self) -> bool {
        false
    }

    /// The museum closes: stop what plays.
    fn leave(&mut self, ctx: &mut ScreenCtx) {
        let _ = ctx;
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>);
}

/// The value of the script's `@` variable of this name (with or without the
/// `@`); 0 when there is no such variable.
pub fn global_value(script: &Script, globals: &[i32], name: &str) -> i32 {
    let want = name.trim().trim_start_matches('@');
    (0..script.string_count(GLOBAL_TABLE))
        .find(|&i| {
            script
                .string(GLOBAL_TABLE, i)
                .is_ok_and(|n| n.trim_start_matches('@') == want)
        })
        .and_then(|i| globals.get(i).copied())
        .unwrap_or(0)
}

/// Whether the mode button is usable under the unlock mask.
pub fn mode_unlocked(state: u32, bit: u32) -> bool {
    state & bit != 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    /// A mode button.
    Mode(usize),
    Back,
    Gallery(GalleryHit),
    /// Something of the current room.
    Room(u32),
}

struct ModeButton {
    strip: Strip,
    x: i32,
    y: i32,
    bit: u32,
}

/// The pictures of a mode's page.
#[derive(Default)]
struct ModeLook {
    base: Option<Picture>,
}

pub struct Museum {
    base: Option<Picture>,
    buttons: Vec<Option<ModeButton>>,
    back: Option<Placed<Strip>>,
    state: u32,
    /// The mode of each button.
    kinds: &'static [usize],
    /// The button chosen.
    mode: usize,
    looks: Vec<Option<ModeLook>>,
    gallery: Option<Gallery>,
    room: Option<Box<dyn Room>>,
    hover: Option<Hit>,
    press: Option<Hit>,
    /// A room holds the pointer (a slider is being dragged).
    held: bool,
    /// Where the pointer was last.
    pointer: (i32, i32),
    opened_ms: u64,
}

impl Museum {
    /// Opens the museum on the mode it was left on (the BGM mode the first
    /// time, Read). `None` when the game has no `[museum phase]`.
    pub fn open(ctx: &mut ScreenCtx) -> Option<Museum> {
        let cfg = ctx.cfg?;
        let sec = cfg.section("museum phase")?;
        let (w, h) = ctx.size;
        let base = sec
            .get("base")
            .and_then(|n| load_picture(ctx.assets, n, w, h));
        let state = sec
            .get("mode state")
            .map(|n| global_value(ctx.vm.script(), &ctx.vm.globals, n))
            .unwrap_or(0) as u32;
        let kinds: &[usize] = match ctx.vm.script().version.0 {
            2 => &KINDS_2012,
            _ => &KINDS,
        };
        let buttons = (0..kinds.len())
            .map(|k| {
                let p = strip_entry(ctx, sec, &format!("mode{k}"))?;
                let bit = sec.int(&format!("mode{k} state")).unwrap_or(0) as u32;
                Some(ModeButton {
                    strip: p.item,
                    x: p.x,
                    y: p.y,
                    bit,
                })
            })
            .collect();
        let back = strip_entry(ctx, sec, "return to title");
        let mut m = Museum {
            base,
            buttons,
            back,
            state,
            kinds,
            mode: 0,
            looks: (0..MODES).map(|_| None).collect(),
            gallery: None,
            room: None,
            hover: None,
            press: None,
            held: false,
            pointer: (0, 0),
            opened_ms: ctx.now_ms,
        };
        let last = ctx.options.museum.mode.min(kinds.len() - 1);
        let first = if m.unlocked(last) { last } else { 0 };
        m.enter_mode(ctx, first);
        Some(m)
    }

    pub fn mode(&self) -> usize {
        self.kinds[self.mode]
    }

    fn unlocked(&self, k: usize) -> bool {
        matches!(self.buttons.get(k), Some(Some(b)) if mode_unlocked(self.state, b.bit))
    }

    /// The frame a mode button shows (Read): locked ones stay on frame 3.
    pub fn button_frame(&self, k: usize, hover: bool) -> usize {
        let Some(Some(b)) = self.buttons.get(k) else {
            return NORMAL;
        };
        if !mode_unlocked(self.state, b.bit) {
            LOCKED
        } else if hover {
            HOVER
        } else if self.mode == k {
            SELECTED
        } else {
            NORMAL
        }
    }

    fn enter_mode(&mut self, ctx: &mut ScreenCtx, k: usize) {
        self.mode = k;
        ctx.options.museum.mode = k;
        self.room = None;
        if self.looks[k].is_none() {
            let (w, h) = ctx.size;
            let base = ctx
                .cfg
                .and_then(|c| c.section(MODE_SECTIONS[self.kinds[k]]))
                .and_then(|s| s.get("base"))
                .and_then(|n| load_picture(ctx.assets, n, w, h));
            self.looks[k] = Some(ModeLook { base });
        }
        match self.mode() {
            MODE_CG => {
                if self.gallery.is_none() {
                    self.gallery = Gallery::open(ctx);
                }
            }
            MODE_BGM => self.room = super::bgm::BgmRoom::open(ctx).map(|r| Box::new(r) as _),
            MODE_BGV => self.room = super::bgv::BgvRoom::open(ctx).map(|r| Box::new(r) as _),
            MODE_SCENE => self.room = scene_room(ctx),
            _ => self.room = super::bu::BuRoom::open(ctx).map(|r| Box::new(r) as _),
        }
    }

    fn modal(&self) -> bool {
        self.room.as_ref().is_some_and(|r| r.modal())
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        if self.modal() {
            return self.room.as_ref()?.hit(x, y).map(Hit::Room);
        }
        for (k, b) in self.buttons.iter().enumerate() {
            if let Some(b) = b {
                if inside(x, y, b.x, b.y, b.strip.width, b.strip.height) {
                    return Some(Hit::Mode(k));
                }
            }
        }
        if let Some(b) = &self.back {
            if inside(x, y, b.x, b.y, b.item.width, b.item.height) {
                return Some(Hit::Back);
            }
        }
        if self.mode() == MODE_CG {
            return self.gallery.as_ref()?.hit(x, y).map(Hit::Gallery);
        }
        self.room.as_ref()?.hit(x, y).map(Hit::Room)
    }

    /// A room that was left (the bu editor's way back) hands the page to
    /// the first mode (Read).
    fn check_finished(&mut self, ctx: &mut ScreenCtx) {
        if self.room.as_ref().is_some_and(|r| r.finished()) {
            self.enter_mode(ctx, MODE_BGM);
        }
    }

    /// Leaves the museum for what is below it.
    fn leave(&mut self, ctx: &mut ScreenCtx) {
        if let Some(r) = &mut self.room {
            r.leave(ctx);
        }
        ctx.close(ScreenResult::Resume);
    }

    fn fire(&mut self, ctx: &mut ScreenCtx, hit: Hit) {
        match hit {
            Hit::Back => {
                button::play(ctx, SysSound::Done);
                self.leave(ctx);
            }
            Hit::Mode(k) => {
                if self.unlocked(k) && k != self.mode {
                    button::play(ctx, SysSound::Done);
                    self.enter_mode(ctx, k);
                }
            }
            Hit::Room(id) => {
                if let Some(r) = &mut self.room {
                    r.click(ctx, id);
                }
                self.check_finished(ctx);
            }
            Hit::Gallery(GalleryHit::Page(i)) => {
                if let Some(g) = &mut self.gallery {
                    g.set_page(ctx, i);
                    ctx.options.museum.cg_page = g.page;
                }
            }
            Hit::Gallery(GalleryHit::Thumb(slot)) => {
                let Some(g) = &self.gallery else { return };
                if g.slot_seen(slot) {
                    if let Some(v) = Viewer::open(ctx, g, slot) {
                        button::play(ctx, SysSound::Done);
                        ctx.push(Box::new(v));
                    }
                }
            }
        }
    }

    fn paint_buttons(&self, canvas: &mut Canvas) {
        for (k, b) in self.buttons.iter().enumerate() {
            if let Some(b) = b {
                let hover = self.hover == Some(Hit::Mode(k));
                b.strip
                    .draw(canvas, b.x, b.y, self.button_frame(k, hover), 255);
            }
        }
        if let Some(b) = &self.back {
            let frame = usize::from(self.hover == Some(Hit::Back));
            b.item.draw(canvas, b.x, b.y, frame, 255);
        }
    }

    fn paint(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        if let Some(b) = &self.base {
            blit(canvas, b, 0, 0, 255);
        }
        let room_hover = match self.hover {
            Some(Hit::Room(id)) => Some(id),
            _ => None,
        };
        if self.mode() == MODE_CG {
            if let Some(g) = &self.gallery {
                g.draw(
                    canvas,
                    self.hover.and_then(|h| match h {
                        Hit::Gallery(g) => Some(g),
                        _ => None,
                    }),
                );
            }
        } else if let (false, Some(Some(look))) = (
            // The scene page draws its base itself, frame by frame.
            self.mode() == MODE_SCENE && self.room.is_some(),
            self.looks.get(self.mode),
        ) {
            if let Some(b) = &look.base {
                blit(canvas, b, 0, 0, 255);
            }
        }
        let modal = self.modal();
        if !modal {
            if let Some(r) = &self.room {
                r.draw(ctx, canvas, room_hover);
            }
        }
        self.paint_buttons(canvas);
        if modal {
            if let Some(r) = &self.room {
                r.draw(ctx, canvas, room_hover);
            }
        }
    }
}

/// The scene mode's room, if the game has the data for it.
fn scene_room(ctx: &mut ScreenCtx) -> Option<Box<dyn Room>> {
    super::scene::SceneGallery::open(ctx).map(|r| Box::new(r) as _)
}

impl Screen for Museum {
    fn name(&self) -> &str {
        "museum"
    }

    fn frame(&mut self, _ctx: &mut ScreenCtx) -> ScreenStep {
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        match ev {
            Input::Move(x, y) => {
                self.pointer = (x, y);
                if self.held {
                    if let Some(r) = &mut self.room {
                        r.drag(ctx, x, y);
                    }
                }
                let at = self.hit_at(x, y);
                if at != self.hover && at.is_some() {
                    button::play(ctx, SysSound::Check);
                }
                self.hover = at;
                if let Some(r) = &mut self.room {
                    let room = match at {
                        Some(Hit::Room(id)) => Some(id),
                        _ => None,
                    };
                    r.pointer(ctx, x, y, room);
                }
            }
            Input::Down(x, y) => {
                self.pointer = (x, y);
                self.hover = self.hit_at(x, y);
                self.press = self.hover;
                if let Some(r) = &mut self.room {
                    self.held = r.press(ctx, x, y);
                }
                if let Some(h) = self.press.take() {
                    self.fire(ctx, h);
                }
            }
            Input::Up(x, y) => {
                self.hover = self.hit_at(x, y);
                self.held = false;
                if let Some(r) = &mut self.room {
                    r.release(ctx);
                }
            }
            Input::Wheel(d) => {
                // Read: the museum passes the wheel on only for the CG
                // viewer, the scene playlist and the bu editor's background
                // and character screens; the sound rooms ignore it.
                let (x, y) = self.pointer;
                if let Some(r) = &mut self.room {
                    r.wheel(ctx, x, y, d);
                }
            }
            Input::RightDown(..)
            | Input::RightUp(..)
            | Input::MiddleDown(..)
            | Input::MiddleUp(..)
                if self.room.as_mut().is_some_and(|r| r.button(ctx, ev)) => {}
            Input::Key(k) if self.room.as_mut().is_some_and(|r| r.key(ctx, k)) => {}
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => {
                if self.room.as_mut().is_some_and(|r| r.back(ctx)) {
                    self.check_finished(ctx);
                    return;
                }
                self.leave(ctx);
            }
            _ => {}
        }
    }

    fn text(&mut self, ctx: &mut ScreenCtx, text: &str) {
        if let Some(r) = &mut self.room {
            r.text(ctx, text);
        }
    }

    fn text_area(&self) -> Option<(i32, i32, i32, i32)> {
        self.room.as_ref()?.text_area()
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        let elapsed = ctx.now_ms.saturating_sub(self.opened_ms);
        if elapsed >= FADE_MS {
            self.paint(ctx, canvas);
            return;
        }
        // Cross-fade from what is under the museum.
        let mut shown = canvas.clone();
        self.paint(ctx, &mut shown);
        let t = (elapsed * 255 / FADE_MS) as u32;
        for (d, s) in canvas.rgba.iter_mut().zip(&shown.rgba) {
            *d = ((*d as u32 * (255 - t) + *s as u32 * t + 127) / 255) as u8;
        }
    }

    /// The buttons: the five modes, then the way back.
    fn buttons(&self) -> Vec<(i32, i32)> {
        let mut out: Vec<(i32, i32)> = self
            .buttons
            .iter()
            .map(|b| match b {
                Some(b) => (
                    b.x + b.strip.width as i32 / 2,
                    b.y + b.strip.height as i32 / 2,
                ),
                None => (-1, -1),
            })
            .collect();
        out.push(match &self.back {
            Some(b) => (
                b.x + b.item.width as i32 / 2,
                b.y + b.item.height as i32 / 2,
            ),
            None => (-1, -1),
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::testkit::{msg, strip_pic, vm_after, Rig};

    /// Five mode buttons of 10 x 5 px side by side and a back button.
    const CFG: &str = "[museum phase]\nmode state = @museum_state\n\
        mode0 = m0, 4, 0, 0\nmode0 state = 0x1\n\
        mode1 = m1, 4, 10, 0\nmode1 state = 0x2\n\
        mode2 = m2, 4, 20, 0\nmode2 state = 0x4\n\
        mode3 = m3, 4, 30, 0\nmode3 state = 0x8\n\
        mode4 = m4, 4, 40, 0\nmode4 state = 0x10\n\
        return to title = back, 2, 50, 0\n";

    fn rig(state: i32) -> Rig {
        let mut vm = vm_after(&[msg("x")], &["@museum_state"]);
        vm.globals[0] = state;
        let mut r = Rig::new(vm, CFG, (100, 40));
        for k in 0..MODES {
            r.assets.add(&format!("m{k}"), strip_pic(10, 5, 4));
        }
        r.assets.add("back", strip_pic(10, 5, 2));
        r
    }

    fn click(m: &mut Museum, ctx: &mut ScreenCtx, x: i32, y: i32) {
        m.input(ctx, Input::Move(x, y));
        m.input(ctx, Input::Down(x, y));
        m.input(ctx, Input::Up(x, y));
    }

    #[test]
    fn buttons_follow_the_unlock_bits() {
        // Bits 1 and 4: BGM and CG.
        let mut r = rig(0x5);
        let mut ctx = r.ctx();
        let m = Museum::open(&mut ctx).unwrap();
        assert_eq!(m.mode(), 0);
        // The open mode is selected, an unlocked one is plain, the rest
        // are locked on frame 3, also under the pointer.
        assert_eq!(m.button_frame(0, false), SELECTED);
        assert_eq!(m.button_frame(2, false), NORMAL);
        assert_eq!(m.button_frame(2, true), HOVER);
        for k in [1, 3, 4] {
            assert_eq!(m.button_frame(k, false), LOCKED);
            assert_eq!(m.button_frame(k, true), LOCKED);
        }
    }

    #[test]
    fn nothing_unlocked_locks_every_button() {
        let mut r = rig(0);
        let mut ctx = r.ctx();
        let m = Museum::open(&mut ctx).unwrap();
        assert!((0..MODES).all(|k| m.button_frame(k, false) == LOCKED));
        let mut r = rig(-1);
        let mut ctx = r.ctx();
        let m = Museum::open(&mut ctx).unwrap();
        assert!((1..MODES).all(|k| m.button_frame(k, false) == NORMAL));
    }

    #[test]
    fn a_locked_button_does_not_switch_the_mode() {
        let mut r = rig(0x5);
        let mut ctx = r.ctx();
        let mut m = Museum::open(&mut ctx).unwrap();
        click(&mut m, &mut ctx, 12, 2);
        assert_eq!(m.mode(), 0);
        click(&mut m, &mut ctx, 22, 2);
        assert_eq!(m.mode(), MODE_CG);
        assert_eq!(m.button_frame(2, false), SELECTED);
        assert!(ctx.take_request().is_none());
    }

    #[test]
    fn the_2012_engine_has_no_bgv_mode() {
        let mut r = rig(-1);
        let mut script = r.vm.script().clone();
        script.version = (2, 0);
        let globals = r.vm.globals.clone();
        r.vm = bsxx_vm::Vm::new(script).unwrap();
        r.vm.globals = globals;
        let mut ctx = r.ctx();
        let mut m = Museum::open(&mut ctx).unwrap();
        click(&mut m, &mut ctx, 12, 2);
        assert_eq!(m.mode(), MODE_CG);
        click(&mut m, &mut ctx, 22, 2);
        assert_eq!(m.mode(), MODE_SCENE);
    }

    #[test]
    fn the_way_back_closes_and_so_do_right_click_and_tab() {
        let mut r = rig(-1);
        let mut ctx = r.ctx();
        let mut m = Museum::open(&mut ctx).unwrap();
        click(&mut m, &mut ctx, 52, 2);
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
        m.input(&mut ctx, Input::RightDown(0, 30));
        assert!(matches!(
            ctx.take_request(),
            Some(ScreenStep::Close(ScreenResult::Resume))
        ));
    }

    #[test]
    fn the_scene_page_shows_the_frames_of_its_scenes_only() {
        let cfg = "[museum phase]\nmode state = @museum_state\n\
            mode3 = m3, 4, 0, 50\nmode3 state = 0x8\n\
            [museum phase - scene]\nbase = frames\n\
            page icon0 = m0, 3, 0, 30\nthumb0 pos = 0, 0\nthumb1 pos = 20, 0\n";
        let mut vm = vm_after(&[msg("x")], &["@museum_state"]);
        vm.globals[0] = 0x8;
        let mut r = Rig::new(vm, cfg, (100, 60));
        r.options.museum.mode = MODE_SCENE;
        r.assets.add("m0", strip_pic(10, 5, 3));
        r.assets.add("m3", strip_pic(10, 5, 4));
        // A frame for each of the two slots; the page has one scene.
        let mut base = Picture::solid(10, 10, [0, 0, 200, 255]);
        let mut second = base.parts[0].clone();
        second.x = 20;
        base.parts.push(second);
        r.assets.add("frames", base);
        r.assets
            .files
            .insert("scene.dat".into(), b"0,0,S1,,p,l\n".to_vec());
        let mut ctx = r.ctx();
        let m = Museum::open(&mut ctx).unwrap();
        assert_eq!(m.mode(), MODE_SCENE);
        let options = ctx.options.clone();
        let dctx = DrawCtx {
            now_ms: FADE_MS,
            size: (100, 60),
            cfg: None,
            ui: None,
            options: &options,
            vm: &*ctx.vm,
        };
        let mut canvas = Canvas::new(100, 60);
        m.draw(&dctx, &mut canvas);
        let alpha = |x: usize| canvas.rgba[(5 * 100 + x) * 4 + 3];
        assert!(alpha(5) > 200);
        assert_eq!(alpha(25), 0);
    }

    #[test]
    fn the_unlock_mask_is_read_by_name() {
        let r = rig(0x14);
        let sc = r.vm.script();
        assert_eq!(global_value(sc, &r.vm.globals, "@museum_state"), 0x14);
        assert_eq!(global_value(sc, &r.vm.globals, "museum_state"), 0x14);
        assert_eq!(global_value(sc, &r.vm.globals, "@other"), 0);
        assert!(mode_unlocked(0x14, 0x4));
        assert!(!mode_unlocked(0x14, 0x2));
    }
}
