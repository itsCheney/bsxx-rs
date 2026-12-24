//! The screens a script draws by itself: the custom state of `state <name>`
//! and the status screen of `[status screen] script name`.

use super::dib::{Dib, DibRef};
use super::{bool_of, int_of, Arg, LuaHost};
use crate::compose::Canvas;
use crate::screens::title::LABEL_TITLE;
use crate::screens::{
    dialog, open_for, DrawCtx, Input, KeyCode, Screen, ScreenCtx, ScreenResult, ScreenStep,
};
use crate::transition;
use std::cell::RefCell;
use std::rc::Rc;

/// The transition a custom state opens with: a cross-fade (Read).
const OPEN_TRANSITION: i32 = 2;
const OPEN_MS: u64 = 500;

/// Input codes `doaction` gets (Read).
const DECIDE: i32 = 0x41;
const CANCEL: i32 = 0x42;
const WHEEL_UP: i32 = 0x3c;
const WHEEL_DOWN: i32 = 0x3e;

/// Results of the status screen the engine acts on (Read).
const STATUS_SAVE: i32 = 0x70;
const STATUS_LOAD: i32 = 0x71;
const STATUS_CONFIG: i32 = 0x72;
const STATUS_CLOSE: i32 = 0x7d;
const STATUS_TITLE: i32 = 0x7e;
const STATUS_QUIT: i32 = 0x7f;

fn shared(c: Canvas) -> DibRef {
    Rc::new(RefCell::new(Dib::from_canvas(c)))
}

/// The image as it is shown: the screen has no alpha.
fn present(d: &DibRef) -> Canvas {
    let mut c = d.borrow().canvas.clone();
    for px in c.rgba.chunks_exact_mut(4) {
        px[3] = 255;
    }
    c
}

fn put(canvas: &mut Canvas, d: &DibRef) {
    let d = d.borrow();
    if (d.canvas.width, d.canvas.height) != (canvas.width, canvas.height) {
        return;
    }
    for (to, from) in canvas
        .rgba
        .chunks_exact_mut(4)
        .zip(d.canvas.rgba.chunks_exact(4))
    {
        to[..3].copy_from_slice(&from[..3]);
        to[3] = 255;
    }
}

/// Calls a method of the screen's table. `None` when it is not there, fails
/// or the session has no Lua.
fn method(ctx: &mut ScreenCtx, table: &str, func: &str, args: &[Arg]) -> Option<Vec<mlua::Value>> {
    ctx.with_lua(|host, c| host.call(c, Some(table), func, args))
        .flatten()
}

/// The clicks `PushKey` posted since they were last taken.
fn pushed(ctx: &mut ScreenCtx) -> Vec<bool> {
    ctx.with_lua(|host: &mut LuaHost, _| std::mem::take(&mut host.state.pushed))
        .unwrap_or_default()
}

fn pointer(ctx: &ScreenCtx) -> (i32, i32) {
    ctx.lua.as_ref().map_or((-1, -1), |l| l.pointer)
}

/// A custom state: the script's table draws the whole screen and takes the
/// input.
pub struct StateScreen {
    name: String,
    /// The back buffer the script draws to.
    screen: DibRef,
    /// The picture that was shown, and the one `initialize` drew.
    from: Canvas,
    first: Canvas,
    start_ms: u64,
    stored: i32,
    /// Where the pointer was at the last `update`.
    polled: (i32, i32),
    /// An engine screen is above this one.
    covered: bool,
}

impl StateScreen {
    /// Opens the state of this name: runs `initialize`. `None`, with a
    /// report, when the script is missing or refuses.
    pub fn open(ctx: &mut ScreenCtx, name: &str) -> Option<StateScreen> {
        let found = ctx.with_lua(|host, c| {
            host.state.pushed.clear();
            host.state.objects_changed = false;
            let found = host.ensure_table(c, name);
            (found, host.state.scene.clone())
        });
        let (found, scene) = found?;
        if !found {
            ctx.report(format!("custom state {name}: no script table"));
            return None;
        }
        let init = shared(scene);
        let ok = method(ctx, name, "initialize", &[Arg::Dib(init.clone())]);
        if bool_of(ok.as_ref().and_then(|v| v.first())) != Some(true) {
            ctx.report(format!("custom state {name}: initialize did not succeed"));
            return None;
        }
        let first = present(&init);
        Some(StateScreen {
            name: name.to_string(),
            screen: shared(first.clone()),
            from: first.clone(),
            first,
            start_ms: ctx.now_ms,
            stored: -1,
            polled: (-1, -1),
            covered: false,
        })
    }

    fn opening(&self, now_ms: u64) -> Option<i32> {
        let t = now_ms.saturating_sub(self.start_ms);
        (t < OPEN_MS).then(|| (t * 255 / OPEN_MS) as i32)
    }

    fn action(&mut self, ctx: &mut ScreenCtx, code: i32) -> bool {
        let r = method(ctx, &self.name, "doaction", &[Arg::Int(code)]);
        bool_of(r.as_ref().and_then(|v| v.first())) == Some(true)
    }

    /// One `update` at this pointer position, and `draw` when it asks.
    fn update(&mut self, ctx: &mut ScreenCtx, at: (i32, i32)) {
        self.polled = at;
        let r = method(ctx, &self.name, "update", &[Arg::Int(at.0), Arg::Int(at.1)]);
        let r = r.unwrap_or_default();
        let result = int_of(r.first()).unwrap_or(-1);
        let redraw = bool_of(r.get(1)).unwrap_or(false);
        if redraw || result != self.stored {
            self.stored = result;
            let args = [Arg::Dib(self.screen.clone())];
            method(ctx, &self.name, "draw", &args);
        }
    }

    /// The left button: an action of the script, or a command of the engine
    /// for results from 1000 (Read).
    fn decide(&mut self, ctx: &mut ScreenCtx) {
        match self.stored {
            0..=999 => {
                if self.action(ctx, DECIDE) {
                    ctx.close(ScreenResult::Resume);
                }
            }
            1000.. => {
                let cmd = match self.stored {
                    1000 => "open save",
                    1001 => "open load",
                    1004 => "config",
                    1005 => "open status",
                    1006 => "open backlog",
                    n => {
                        ctx.report(format!("custom state: engine command {n} is not done"));
                        return;
                    }
                };
                self.open_above(ctx, cmd);
            }
            _ => {}
        }
    }

    fn open_above(&mut self, ctx: &mut ScreenCtx, cmd: &str) {
        if let Some(s) = open_for(cmd, ctx) {
            self.covered = true;
            ctx.push(s);
        }
    }

    fn cancel(&mut self, ctx: &mut ScreenCtx) {
        self.action(ctx, CANCEL);
    }
}

impl Screen for StateScreen {
    fn name(&self) -> &str {
        "state"
    }

    fn custom_state(&self) -> Option<&str> {
        Some(&self.name)
    }

    fn opened(&mut self, scene: &Canvas) {
        self.from = scene.clone();
    }

    fn frame(&mut self, ctx: &mut ScreenCtx) -> ScreenStep {
        if self.opening(ctx.now_ms).is_some() {
            return ScreenStep::Continue;
        }
        if std::mem::take(&mut self.covered) {
            // Read: coming back from a system menu repaints everything.
            let args = [Arg::Dib(self.screen.clone()), Arg::Int(1)];
            method(ctx, &self.name, "rebuild", &args);
        }
        for right in pushed(ctx) {
            if right {
                self.cancel(ctx);
            } else {
                self.decide(ctx);
            }
            if let Some(step) = ctx.take_request() {
                return step;
            }
        }
        let at = pointer(ctx);
        self.update(ctx, at);
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        if self.opening(ctx.now_ms).is_some() {
            return;
        }
        match ev {
            Input::Down(x, y) | Input::RightDown(x, y) => {
                // A touch press comes without a move before it: the result
                // is polled where the press is.
                if (x, y) != self.polled {
                    self.update(ctx, (x, y));
                }
                if matches!(ev, Input::Down(..)) {
                    self.decide(ctx);
                } else {
                    self.cancel(ctx);
                }
            }
            Input::Wheel(d) if d > 0 => {
                if !self.action(ctx, WHEEL_UP) {
                    self.open_above(ctx, "open backlog");
                }
            }
            Input::Wheel(d) if d < 0 => {
                self.action(ctx, WHEEL_DOWN);
            }
            _ => {}
        }
    }

    fn draw(&self, ctx: &DrawCtx, canvas: &mut Canvas) {
        match self.opening(ctx.now_ms) {
            Some(p)
                if (canvas.width, canvas.height) == (self.first.width, self.first.height)
                    && self.from.rgba.len() == self.first.rgba.len() =>
            {
                transition::render(OPEN_TRANSITION, p, &self.from, &self.first, None, canvas);
            }
            _ => put(canvas, &self.screen),
        }
    }

    fn leftover(&mut self) -> Option<Canvas> {
        Some(present(&self.screen))
    }
}

/// The status screen a script draws over a picture it builds once per
/// opening.
pub struct StatusScript {
    name: String,
    /// What was shown when the screen opened.
    background: Option<Canvas>,
    /// The background as `build` painted it, and the back buffer.
    built: Option<(Canvas, DibRef)>,
    stored: i32,
    polled: (i32, i32),
}

impl StatusScript {
    /// `None` without the table. `initialize` runs the first time only
    /// (Read).
    pub fn open(ctx: &mut ScreenCtx, name: &str) -> Option<StatusScript> {
        let (found, first) = ctx.with_lua(|host, c| {
            host.state.pushed.clear();
            let found = host.ensure_table(c, name);
            let first = found && !host.state.status_initialized;
            host.state.status_initialized |= found;
            (found, first)
        })?;
        if !found {
            ctx.report(format!("status screen {name}: no script table"));
            return None;
        }
        if first {
            method(ctx, name, "initialize", &[]);
        }
        Some(StatusScript {
            name: name.to_string(),
            background: None,
            built: None,
            stored: -2,
            polled: (-1, -1),
        })
    }

    /// Runs `build` once, on the picture `opened` got.
    fn build(&mut self, ctx: &mut ScreenCtx) {
        if self.built.is_some() {
            return;
        }
        let background = self
            .background
            .clone()
            .unwrap_or_else(|| Canvas::new(ctx.size.0, ctx.size.1));
        let kept = shared(background);
        method(ctx, &self.name, "build", &[Arg::Dib(kept.clone())]);
        let kept = present(&kept);
        self.built = Some((kept.clone(), shared(kept)));
    }

    fn update(&mut self, ctx: &mut ScreenCtx, at: (i32, i32)) {
        self.polled = at;
        let r = method(ctx, &self.name, "update", &[Arg::Int(at.0), Arg::Int(at.1)]);
        let result = int_of(r.as_ref().and_then(|v| v.first())).unwrap_or(-1);
        if result != self.stored {
            if let Some((kept, screen)) = &self.built {
                screen.borrow_mut().canvas = kept.clone();
                let args = [Arg::Dib(screen.clone())];
                method(ctx, &self.name, "draw", &args);
            }
            self.stored = result;
        }
    }

    /// `doaction` with the stored result, then what the result asks of the
    /// engine.
    fn click(&mut self, ctx: &mut ScreenCtx) {
        method(ctx, &self.name, "doaction", &[Arg::Int(self.stored)]);
        let other = match self.stored {
            STATUS_SAVE => "open save",
            STATUS_LOAD => "open load",
            STATUS_CONFIG => "open config",
            STATUS_CLOSE => return ctx.close(ScreenResult::Resume),
            STATUS_QUIT => return ctx.close(ScreenResult::Quit),
            STATUS_TITLE => {
                return ctx.push(Box::new(dialog::Confirm::new(
                    "タイトルへ戻りますか？",
                    dialog::Yes::ResetJump(LABEL_TITLE.to_string()),
                    ctx.size,
                )))
            }
            _ => return,
        };
        if let Some(s) = open_for(other, ctx) {
            ctx.close(ScreenResult::Open(s));
        }
    }

    fn right_click(&mut self, ctx: &mut ScreenCtx) {
        self.stored = STATUS_CLOSE;
        self.click(ctx);
    }
}

impl Screen for StatusScript {
    fn name(&self) -> &str {
        "status"
    }

    fn opened(&mut self, scene: &Canvas) {
        self.background = Some(scene.clone());
    }

    fn frame(&mut self, ctx: &mut ScreenCtx) -> ScreenStep {
        self.build(ctx);
        for right in pushed(ctx) {
            if right {
                self.right_click(ctx);
            } else {
                self.click(ctx);
            }
            if let Some(step) = ctx.take_request() {
                return step;
            }
        }
        let at = pointer(ctx);
        self.update(ctx, at);
        ScreenStep::Continue
    }

    fn input(&mut self, ctx: &mut ScreenCtx, ev: Input) {
        self.build(ctx);
        match ev {
            Input::Down(x, y) => {
                if (x, y) != self.polled {
                    self.update(ctx, (x, y));
                }
                self.click(ctx);
            }
            Input::RightDown(..) | Input::Key(KeyCode::Tab) => self.right_click(ctx),
            _ => {}
        }
    }

    fn draw(&self, _ctx: &DrawCtx, canvas: &mut Canvas) {
        if let Some((_, screen)) = &self.built {
            put(canvas, screen);
        }
    }
}
