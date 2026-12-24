//! Plumbing for engine screens (title, config, save and load, ...).
//!
//! A screen is a full-screen UI the engine runs by itself, outside the
//! script. The session keeps a stack of them. While the stack is not empty
//! the top screen gets the frames and the input, the VM is not fetched from,
//! and the screen is drawn over the scene. The screens themselves live in
//! other modules; this one only holds the trait, the context they get and
//! the registry of named commands.

pub mod backlog;
pub mod bgm;
pub mod bgv;
pub mod bu;
pub mod bu_store;
pub mod button;
pub mod cg;
pub mod config;
pub mod config_classic;
pub mod dialog;
pub mod draw;
pub mod dress;
pub mod freesight;
pub mod museum;
mod rootselect;
pub mod saveload;
pub mod scene;
pub mod stage;
pub mod status;
#[cfg(test)]
pub(crate) mod testkit;
pub mod title;
mod view;

use crate::clock::Rng;
use crate::compose::Canvas;
use crate::lua::screens::{StateScreen, StatusScript};
use crate::lua::{LuaCtx, LuaHost};
use crate::picture::Assets;
use crate::session::Options;
use crate::windows::Windows;
use bsxx_format::cfg::Config;
use bsxx_format::datadb::DataDb;
use bsxx_vm::Vm;

/// A key a screen may care about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCode {
    Enter,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Space,
    Tab,
    PageUp,
    PageDown,
    Ctrl,
    Other(u32),
}

/// One input event. Positions are screen pixels, top-left is (0, 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Move(i32, i32),
    Down(i32, i32),
    Up(i32, i32),
    /// The right button went down.
    RightDown(i32, i32),
    /// The middle button (the wheel) went down.
    MiddleDown(i32, i32),
    /// The middle button came up.
    MiddleUp(i32, i32),
    /// The right button came up.
    RightUp(i32, i32),
    Key(KeyCode),
    Wheel(i32),
}

/// What a screen asks for after a frame.
pub enum ScreenStep {
    Continue,
    /// Put another screen on top of this one; this one stays below.
    Push(Box<dyn Screen>),
    /// Remove this screen (popping the stack) and act on the result.
    Close(ScreenResult),
}

/// What happens when a screen closes.
pub enum ScreenResult {
    /// Go on with what is below: the next screen, or the script.
    Resume,
    /// Close every screen and continue the script at the label of this name.
    JumpLabel(String),
    /// The same, by the number in the label table.
    JumpIndex(u32),
    /// Close every screen and restart the script (as opcode 0x00).
    Reset,
    /// Close every screen, reset the VM like [`ScreenResult::Reset`] and go
    /// on at the label of this name (the title's start button, the config
    /// screen's way back to the title).
    ResetJump(String),
    /// Close every screen and quit.
    Quit,
    /// Replace this screen with another one at the same place of the stack.
    Open(Box<dyn Screen>),
    /// Put the screens aside and run the script from these labels one after
    /// the other (the museum's scene replay). When the last one ends, the
    /// museum opens again.
    Replay(Vec<String>),
}

/// What a screen may use while it runs.
pub struct ScreenCtx<'a> {
    pub now_ms: u64,
    /// Screen size in pixels.
    pub size: (u32, u32),
    pub assets: &'a mut dyn Assets,
    /// The game's `bsxx.cfg`, when it has one.
    pub cfg: Option<&'a Config>,
    /// The windows (their settings and the fonts), when the game has them.
    pub ui: Option<&'a Windows>,
    /// The sound side, when the session has one: button effects and BGM.
    pub sound: Option<&'a mut bsxx_audio::Sound>,
    pub options: &'a mut Options,
    pub rng: &'a mut dyn Rng,
    /// The script's variables and flags are in here.
    pub vm: &'a mut Vm,
    /// What the session knows about the save slots (read-only here).
    pub slots: SlotsView,
    /// The Lua side, when the game has one.
    pub lua: Option<LuaPart<'a>>,
    request: Option<ScreenStep>,
    notes: Vec<String>,
    slot_request: Option<SlotRequest>,
}

/// What a screen needs to call into Lua besides what the context holds.
pub struct LuaPart<'a> {
    pub host: &'a mut LuaHost,
    /// The data tables.
    pub db: &'a mut DataDb,
    /// The achievements unlocked so far.
    pub unlocked: &'a [String],
    /// Where the pointer is, -1 when unknown.
    pub pointer: (i32, i32),
    /// The left button is held.
    pub mouse_down: bool,
}

/// The slot-related state of the session that a data screen shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SlotsView {
    /// The slot saved or loaded last (the data screen opens on its page).
    pub last_slot: u32,
    /// Sort mode of the slot list, 0 to 3.
    pub sort: u32,
}

/// A request to the session that a screen cannot do itself, because it needs
/// the session's state. Done when the call that made it returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotRequest {
    /// Write the session as slot `slot` with this thumbnail (bottom-up BGRA
    /// as stored in the file).
    Save { slot: u32, thumbnail: Vec<u8> },
    /// Load slot `slot`. On success every screen is closed.
    Load { slot: u32 },
    /// The slot list is sorted in this mode now.
    Sort(u32),
}

impl<'a> ScreenCtx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        now_ms: u64,
        size: (u32, u32),
        assets: &'a mut dyn Assets,
        cfg: Option<&'a Config>,
        ui: Option<&'a Windows>,
        sound: Option<&'a mut bsxx_audio::Sound>,
        options: &'a mut Options,
        rng: &'a mut dyn Rng,
        vm: &'a mut Vm,
    ) -> ScreenCtx<'a> {
        ScreenCtx {
            now_ms,
            size,
            assets,
            cfg,
            ui,
            sound,
            options,
            rng,
            vm,
            slots: SlotsView::default(),
            lua: None,
            request: None,
            notes: Vec::new(),
            slot_request: None,
        }
    }

    /// Runs `f` with the Lua state and what its functions use; `None`
    /// without a Lua state.
    pub(crate) fn with_lua<R>(
        &mut self,
        f: impl FnOnce(&mut LuaHost, &mut LuaCtx) -> R,
    ) -> Option<R> {
        let part = self.lua.as_mut()?;
        let mut ctx = LuaCtx {
            now_ms: self.now_ms,
            size: self.size,
            assets: &mut *self.assets,
            cfg: self.cfg,
            vm: &mut *self.vm,
            db: &mut *part.db,
            options: &mut *self.options,
            sound: self.sound.as_deref_mut(),
            ui: self.ui,
            rng: &mut *self.rng,
            mouse_down: part.mouse_down,
            unlocked: part.unlocked,
        };
        Some(f(part.host, &mut ctx))
    }

    /// Reports something the screen does not support; the session shows it
    /// like any other unsupported feature.
    pub fn report(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    pub(crate) fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    /// Asks to close this screen. For `Screen::input`, which returns nothing;
    /// the last request of a call wins.
    pub fn close(&mut self, result: ScreenResult) {
        self.request = Some(ScreenStep::Close(result));
    }

    /// Asks to open a screen on top of this one.
    pub fn push(&mut self, screen: Box<dyn Screen>) {
        self.request = Some(ScreenStep::Push(screen));
    }

    /// Asks the session to save or load a slot, or to note the sort mode.
    /// The last request of a call wins.
    pub fn request_slot(&mut self, r: SlotRequest) {
        self.slot_request = Some(r);
    }

    pub(crate) fn take_slot_request(&mut self) -> Option<SlotRequest> {
        self.slot_request.take()
    }

    pub(crate) fn take_request(&mut self) -> Option<ScreenStep> {
        self.request.take()
    }
}

/// The read-only side of the context, for drawing.
pub struct DrawCtx<'a> {
    pub now_ms: u64,
    pub size: (u32, u32),
    pub cfg: Option<&'a Config>,
    pub ui: Option<&'a Windows>,
    pub options: &'a Options,
    pub vm: &'a Vm,
}

pub trait Screen {
    fn name(&self) -> &str;

    /// Called once when the screen is put on the stack, with what the screen
    /// shows then (the scene and windows, and the screen below if any).
    fn opened(&mut self, scene: &Canvas) {
        let _ = scene;
    }

    /// Called after `opened` when the picture for the thumbnail of a save
    /// slot differs from what is shown.
    fn thumbnail_from(&mut self, scene: &Canvas) {
        let _ = scene;
    }

    /// One frame of the clock. Returns what the screen wants next.
    fn frame(&mut self, ctx: &mut ScreenCtx) -> ScreenStep;

    /// An input event. Ask for a close or a push with `ctx.close` and
    /// `ctx.push`.
    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input);

    /// Text the input method committed.
    fn text(&mut self, ctx: &mut ScreenCtx, text: &str) {
        let _ = (ctx, text);
    }

    /// Where typed text goes (x, y, width, height), when the screen takes
    /// text now.
    fn text_area(&self) -> Option<(i32, i32, i32, i32)> {
        None
    }

    /// Draws over the canvas, which holds the scene. A screen that covers
    /// everything may paint over the scene first.
    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas);

    /// How the screen looks while another screen is on top of it. The
    /// default is the same as `draw`.
    fn draw_below(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        self.draw(ctx, canvas);
    }

    /// The picture that stays on the screen once this screen has closed,
    /// until the script commits another; `None` for the scene as it was.
    fn leftover(&mut self) -> Option<Canvas> {
        None
    }

    /// The script name of a custom state; a slot saved over it keeps it.
    fn custom_state(&self) -> Option<&str> {
        None
    }

    /// Centres of the clickable buttons, in the screen's own order. Only
    /// tools use this (`bsxx-tool snap --title`).
    fn buttons(&self) -> Vec<(i32, i32)> {
        Vec::new()
    }
}

/// The load screen as the title opens it: the save mode button is greyed.
pub fn saveload_screen(ctx: &mut ScreenCtx) -> Option<Box<dyn Screen>> {
    Some(saveload::open_with(saveload::SaveLoadKind::Load, ctx, true))
}

/// The screen a named command (opcode 0x37) opens, if the engine has one.
/// Checked before the host. `title` opens the title screen; `config` (or
/// `open config`) the config screen; `open save` and `open load` the data
/// screen (the argument after a comma, a page, is ignored, as the original
/// does for these two). The argument of `open` is the screen's name (Read).
pub fn open_for(cmd: &str, ctx: &mut ScreenCtx) -> Option<Box<dyn Screen>> {
    if let Some(name) = state_name(cmd) {
        return StateScreen::open(ctx, name).map(|s| Box::new(s) as Box<dyn Screen>);
    }
    let lower = cmd.trim().to_lowercase();
    let mut words = lower.split_whitespace();
    let first = words.next()?;
    let name = if first == "open" {
        words.next()?
    } else {
        first
    };
    let name = name.split(',').next().unwrap_or(name);
    match name {
        "title" => title::TitleScreen::open(ctx).map(|t| Box::new(t) as Box<dyn Screen>),
        "config" => config::open_screen(ctx),
        "backlog" => backlog::Backlog::open(ctx).map(|b| Box::new(b) as Box<dyn Screen>),
        "dress" => dress::DressScreen::open(ctx).map(|d| Box::new(d) as Box<dyn Screen>),
        "status" => open_status(ctx),
        "freesight" => freesight::FreeSight::open(ctx).map(|s| Box::new(s) as Box<dyn Screen>),
        "museum" => museum::Museum::open(ctx).map(|m| Box::new(m) as Box<dyn Screen>),
        "save" if first == "open" => Some(saveload::open(saveload::SaveLoadKind::Save, ctx)),
        "load" if first == "open" => Some(saveload::open(saveload::SaveLoadKind::Load, ctx)),
        _ => None,
    }
}

/// The name of `state <name>`; the word in any case (Read).
pub(crate) fn state_name(cmd: &str) -> Option<&str> {
    let cmd = cmd.trim();
    let word = cmd.get(..6)?;
    let name = cmd[6..].trim();
    (word.eq_ignore_ascii_case("state ") && !name.is_empty()).then_some(name)
}

/// The status screen: the script's when `[status screen] script name` names
/// one, else the one of the layout file.
fn open_status(ctx: &mut ScreenCtx) -> Option<Box<dyn Screen>> {
    let script = ctx
        .cfg
        .and_then(|c| c.get("status screen", "script name"))
        .map(|n| n.trim().to_string());
    match script {
        Some(name) if ctx.lua.is_some() => {
            StatusScript::open(ctx, &name).map(|s| Box::new(s) as Box<dyn Screen>)
        }
        _ => status::StatusScreen::open(ctx).map(|s| Box::new(s) as Box<dyn Screen>),
    }
}
