//! The museum's bu mode: the standing picture editor.
//!
//! A scene (a backdrop, up to five characters, the message window and free
//! messages) under a row of menu buttons. The screens are the character
//! placement (`place`, the one the editor opens in), the background select
//! (`backdrop`), the message editing (`message`, `picker`) and the data store
//! (`store`, `output`). The background voice setting is the museum's voice
//! room shown as an overlay. This module holds the shared state, the scene
//! and the menu.
//!
//! The layout comes from the brace file the `layout` key of
//! `[museum phase - bu]` names.

mod backdrop;
mod message;
mod output;
mod picker;
mod place;
mod store;
#[cfg(test)]
mod tests;
mod text;

use super::bgv::BgvRoom;
use super::button::Strip;
use super::cg::{inside, layout_strip, Placed};
use super::draw::fill;
use super::museum::Room;
use super::view::ViewControl;
use super::{DrawCtx, Input, KeyCode, ScreenCtx};
use crate::compose::{blit, Canvas};
use crate::picture::{load_picture, Picture};
use bsxx_format::layout::{self, Value};

/// The menu entries, in the order of the ids.
const MENU: [&str; 6] = [
    "setting_bgv",
    "bg_select",
    "setting_bu",
    "edit_message",
    "data_store",
    "back_to_thumbs",
];
const ID_VOICE: u32 = 0;
const ID_BG: u32 = 1;
const ID_BU: u32 = 2;
const ID_EDIT: u32 = 3;
const ID_DATA: u32 = 4;
const ID_BACK: u32 = 5;
/// Ids of the voice overlay: its close button, and the room's own ids
/// shifted up.
const ID_VOICE_CLOSE: u32 = 0x7fff;
const ID_VOICE0: u32 = 0x1_0000;

/// The fade of a notice and of a change of the characters, in ms.
const NOTICE_MS: u64 = 500;
const CHANGE_MS: u64 = 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sub {
    Voice,
    Background,
    Characters,
    Message,
    Data,
}

/// The notices of the layout, each shown once per visit of the editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Notice {
    Voice,
    Background,
    Characters,
    Window,
    Free,
    Data,
}

const NOTICES: [&str; 6] = ["bgv", "bg", "bu", "msgwnd", "freemsg", "data"];

struct ShownNotice {
    kind: Notice,
    /// The button that brought it up; `None` until the pointer is over one.
    trigger: Option<u32>,
    since: u64,
    leaving: Option<u64>,
}

pub struct BuRoom {
    menu: Vec<Option<Placed<Strip>>>,
    sub: Sub,
    size: (u32, u32),
    now: u64,
    /// All buttons are hidden (right click).
    hidden: bool,
    right_held: bool,
    middle_held: bool,
    mouse: (i32, i32),
    voice: Option<BgvRoom>,
    view: Option<ViewControl>,
    notice_pics: Vec<Option<Picture>>,
    notice_seen: [bool; NOTICES.len()],
    notice: Option<ShownNotice>,
    hover: Option<u32>,
    /// A copy of the dress state, for drawing and hit tests.
    dress: crate::dress::DressState,
    place: place::Place,
    back: backdrop::Backdrop,
    msg: message::Messages,
    store: store::Store,
    /// The scene before a change, faded into the new one.
    fade: Option<(Canvas, u64)>,
    done: bool,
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
        let menu = MENU
            .iter()
            .map(|k| {
                root.get(&format!("main_menu.{k}"))
                    .and_then(|n| layout_strip(ctx, n))
            })
            .collect();
        let notice_pics = NOTICES
            .iter()
            .map(|k| picture(ctx, &root, &format!("notice.{k}")))
            .collect();
        let view = ctx
            .cfg
            .and_then(|c| c.section("free-sight screen"))
            .map(|s| ViewControl::load(ctx, s));
        // The editor starts with the dress state of a new game.
        ctx.options.dress.new_game();
        let place = place::Place::load(ctx, &root);
        let back = backdrop::Backdrop::load(ctx, &root);
        let msg = message::Messages::load(ctx, &root);
        let store = store::Store::load(ctx, &root);
        let mut room = BuRoom {
            menu,
            sub: Sub::Characters,
            size: ctx.size,
            now: ctx.now_ms,
            hidden: false,
            right_held: false,
            middle_held: false,
            mouse: (0, 0),
            voice: None,
            view,
            notice_pics,
            notice_seen: [false; NOTICES.len()],
            notice: None,
            hover: None,
            dress: ctx.options.dress.clone(),
            place,
            back,
            msg,
            store,
            fade: None,
            done: false,
        };
        room.refresh(ctx);
        room.show_notice(Notice::Characters, None);
        Some(room)
    }

    pub fn sub(&self) -> usize {
        self.sub as usize
    }

    fn show_notice(&mut self, kind: Notice, trigger: Option<u32>) {
        let i = kind as usize;
        if !std::mem::replace(&mut self.notice_seen[i], true) {
            self.notice = Some(ShownNotice {
                kind,
                trigger,
                since: self.now,
                leaving: None,
            });
        }
    }

    /// Changes the screen.
    fn enter(&mut self, ctx: &mut ScreenCtx, sub: Sub) {
        if sub == self.sub {
            return;
        }
        if sub == Sub::Voice {
            if self.voice.is_none() {
                self.voice = BgvRoom::open(ctx);
            }
            if self.voice.is_none() {
                ctx.report("museum bu: no background voice layout");
                return;
            }
        }
        self.msg_close();
        self.back.leave();
        self.store.popup = None;
        self.place.dragging = false;
        let from = self.sub;
        self.sub = sub;
        match sub {
            Sub::Voice => {
                self.store.before_voice = from;
                self.show_notice(Notice::Voice, Some(ID_VOICE));
            }
            Sub::Background => {
                self.back.build(ctx);
                self.show_notice(Notice::Background, Some(ID_BG));
            }
            Sub::Characters => self.show_notice(Notice::Characters, Some(ID_BU)),
            Sub::Message => {
                self.enter_message();
                self.show_notice(Notice::Window, Some(ID_EDIT));
            }
            Sub::Data => {
                self.read_slots(ctx);
                self.show_notice(Notice::Data, Some(ID_DATA));
            }
        }
    }

    /// Loads the pictures the state now asks for.
    fn refresh(&mut self, ctx: &mut ScreenCtx) {
        self.now = ctx.now_ms;
        self.sync_dress(ctx);
        self.load_figures(ctx);
        let shown = self.place.shown_count();
        self.back.compose(ctx, shown > 0);
        // The characters take the colour of the backdrop.
        self.load_figures(ctx);
    }

    /// The scene without any control: what a thumbnail and the image output
    /// show.
    fn scene(&self, ui: Option<&crate::windows::Windows>, effects: u32, colour: [u8; 4]) -> Canvas {
        let mut canvas = Canvas::new(self.size.0, self.size.1);
        fill(
            &mut canvas,
            (0, 0, self.size.0 as i32, self.size.1 as i32),
            [0, 0, 0, 255],
        );
        self.back.paint(&mut canvas);
        self.paint_figures(&mut canvas);
        if self.window_shown() {
            self.paint_window(&mut canvas, ui, effects, colour);
        }
        self.paint_free(&mut canvas, ui);
        canvas
    }

    fn draw_notice(&self, canvas: &mut Canvas, now: u64) {
        let Some(n) = &self.notice else { return };
        let Some(p) = &self.notice_pics[n.kind as usize] else {
            return;
        };
        let part = |from: u64| (now.saturating_sub(from) * 255 / NOTICE_MS).min(255) as u8;
        let alpha = match n.leaving {
            Some(t) => part(n.since).min(255 - part(t)),
            None => part(n.since),
        };
        if alpha == 255 {
            blit(canvas, p, 0, 0, 255);
        } else if alpha > 0 {
            blit(canvas, p, 0, 0, alpha);
        }
    }

    fn menu_hit(&self, x: i32, y: i32) -> Option<u32> {
        self.menu
            .iter()
            .position(|m| m.as_ref().is_some_and(|m| on(m, x, y)))
            .map(|i| i as u32)
    }
}

fn on(p: &Placed<Strip>, x: i32, y: i32) -> bool {
    inside(x, y, p.x, p.y, p.item.width, p.item.height)
}

/// The picture a key of the layout names.
fn picture(ctx: &mut ScreenCtx, root: &Value, path: &str) -> Option<Picture> {
    let n = root.get(path)?.as_str()?;
    load_picture(ctx.assets, n, ctx.size.0, ctx.size.1)
}

/// The strip `{ name, max_state }` of a key, without a place.
fn strip(ctx: &mut ScreenCtx, root: &Value, path: &str) -> Option<Strip> {
    let v = root.get(path)?;
    let frames = v.get("max_state").and_then(Value::as_i64).unwrap_or(1);
    let p = load_picture(ctx.assets, v.get("name")?.as_str()?, ctx.size.0, ctx.size.1)?;
    Strip::split(&p, frames.max(1) as usize)
}

fn points(v: Option<&Value>) -> Vec<(i32, i32)> {
    v.and_then(Value::as_list)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_point)
                .map(|p| (p.0 as i32, p.1 as i32))
                .collect()
        })
        .unwrap_or_default()
}

impl Room for BuRoom {
    fn modal(&self) -> bool {
        true
    }

    fn hit(&self, x: i32, y: i32) -> Option<u32> {
        if self.sub == Sub::Characters && (self.middle_held || self.right_held) {
            return Some(place::ID_POS);
        }
        if self.hidden {
            return None;
        }
        match self.sub {
            Sub::Voice => {
                // The overlay's close button takes the place of the menu,
                // which sits at the same spot.
                let v = self.voice.as_ref()?;
                if v.close_hit(x, y) {
                    return Some(ID_VOICE_CLOSE);
                }
                return v.hit(x, y).map(|h| ID_VOICE0 + h);
            }
            Sub::Message if self.picker_open() => return self.picker_hit(x, y),
            Sub::Data => {
                if let Some(c) = self.command_hit(x, y) {
                    return Some(c);
                }
            }
            _ => {}
        }
        if let Some(m) = self.menu_hit(x, y) {
            return Some(m);
        }
        match self.sub {
            Sub::Voice => None,
            Sub::Data => self.store_hit(x, y),
            Sub::Background => self.back.hit(x, y),
            Sub::Characters => self.place_hit(x, y),
            Sub::Message => self.message_hit(x, y),
        }
    }

    fn click(&mut self, ctx: &mut ScreenCtx, id: u32) {
        self.now = ctx.now_ms;
        match id {
            ID_VOICE_CLOSE => {
                let back = self.store.before_voice;
                self.enter(ctx, back);
            }
            i if i >= ID_VOICE0 => {
                if let Some(v) = self.voice.as_mut() {
                    v.click(ctx, i - ID_VOICE0);
                }
            }
            ID_VOICE => self.enter(ctx, Sub::Voice),
            ID_BG => self.enter(ctx, Sub::Background),
            ID_BU => self.enter(ctx, Sub::Characters),
            ID_EDIT => self.enter(ctx, Sub::Message),
            ID_DATA => self.enter(ctx, Sub::Data),
            ID_BACK => self.done = true,
            _ => match self.sub {
                Sub::Voice => {}
                Sub::Background => self.click_backdrop(ctx, id),
                Sub::Characters => self.click_place(ctx, id),
                Sub::Message => self.click_message(ctx, id),
                Sub::Data => self.click_store(ctx, id),
            },
        }
    }

    fn press(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32) -> bool {
        self.mouse = (x, y);
        self.now = ctx.now_ms;
        if self.hidden {
            // The click only brings the buttons back.
            self.hidden = false;
        }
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

    fn pointer(&mut self, ctx: &mut ScreenCtx, x: i32, y: i32, hover: Option<u32>) {
        self.now = ctx.now_ms;
        let last = std::mem::replace(&mut self.mouse, (x, y));
        if hover != self.hover {
            self.hover = hover;
            if let (Some(h), Some(n)) = (hover, self.notice.as_mut()) {
                // A notice without a button of its own takes the first
                // one the pointer comes to.
                if h != *n.trigger.get_or_insert(h) && n.leaving.is_none() {
                    n.leaving = Some(ctx.now_ms);
                }
            }
        }
        match self.sub {
            Sub::Characters => self.drag_place(ctx, x, y),
            Sub::Message => self.drag_message(x - last.0, y - last.1),
            _ => {}
        }
    }

    fn release(&mut self, _ctx: &mut ScreenCtx) {
        self.place.dragging = false;
        self.release_view();
        self.release_message();
    }

    fn button(&mut self, ctx: &mut ScreenCtx, ev: Input) -> bool {
        match ev {
            Input::RightDown(x, y) => {
                self.mouse = (x, y);
                self.right_held = true;
                self.hidden = !self.hidden;
            }
            Input::RightUp(..) => self.right_held = false,
            Input::MiddleDown(x, y) => {
                self.mouse = (x, y);
                self.middle_held = true;
                if self.sub == Sub::Characters {
                    self.click_place(ctx, place::ID_POS);
                }
            }
            Input::MiddleUp(..) => {
                self.middle_held = false;
                self.place.dragging = false;
            }
            _ => return false,
        }
        true
    }

    fn key(&mut self, ctx: &mut ScreenCtx, key: KeyCode) -> bool {
        self.sub == Sub::Message && self.message_key(ctx, key)
    }

    fn text(&mut self, ctx: &mut ScreenCtx, text: &str) {
        if self.sub == Sub::Message {
            self.message_text(ctx, text);
        }
    }

    fn text_area(&self) -> Option<(i32, i32, i32, i32)> {
        (self.sub == Sub::Message).then(|| self.caret())?
    }

    fn wheel(&mut self, ctx: &mut ScreenCtx, _x: i32, _y: i32, delta: i32) {
        if self.sub == Sub::Characters && !self.hidden {
            self.wheel_view(ctx, delta);
        }
    }

    fn leave(&mut self, ctx: &mut ScreenCtx) {
        if let Some(v) = self.voice.as_mut() {
            v.leave(ctx);
        }
    }

    fn back(&mut self, _ctx: &mut ScreenCtx) -> bool {
        // Only the back button leaves; this hides the buttons.
        self.hidden = !self.hidden;
        true
    }

    fn finished(&self) -> bool {
        self.done
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas, hover: Option<u32>) {
        // The editor covers the museum's frame with its scene.
        let mut scene = self.scene(ctx.ui, ctx.options.effects, ctx.options.window_color);
        if let Some((old, since)) = &self.fade {
            let t = ctx.now_ms.saturating_sub(*since);
            if t < CHANGE_MS {
                let t = (t * 255 / CHANGE_MS) as u32;
                for (d, s) in scene.rgba.iter_mut().zip(&old.rgba) {
                    *d = ((*d as u32 * t + *s as u32 * (255 - t) + 127) / 255) as u8;
                }
            }
        }
        canvas.rgba = scene.rgba;
        if self.hidden {
            return;
        }
        if let (Sub::Voice, Some(v)) = (self.sub, &self.voice) {
            let room = hover
                .and_then(|h| h.checked_sub(ID_VOICE0))
                .filter(|_| hover != Some(ID_VOICE_CLOSE));
            v.draw_overlay(ctx, canvas, room, hover == Some(ID_VOICE_CLOSE));
            self.draw_notice(canvas, ctx.now_ms);
            return;
        }
        match self.sub {
            Sub::Voice => {}
            Sub::Background => self.draw_backdrop_select(canvas, hover),
            Sub::Characters => self.draw_place(ctx, canvas, hover),
            Sub::Message => self.draw_message_edit(ctx, canvas, hover),
            Sub::Data => self.draw_store(canvas, hover),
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
                    | (ID_EDIT, Sub::Message)
                    | (ID_DATA, Sub::Data)
            );
            let frame = if chosen && m.item.len() > 3 {
                3
            } else {
                1 + usize::from(hover == Some(i as u32))
            };
            m.item.draw(canvas, m.x, m.y, frame, 255);
        }
        self.draw_notice(canvas, ctx.now_ms);
    }
}
