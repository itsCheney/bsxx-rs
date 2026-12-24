//! The session's side of the Lua host: start-up, what a call into Lua may
//! use, what is done after it, and the custom info windows.

use super::*;
use crate::lua::windows::InfoWindows;
use crate::lua::{LuaCtx, LuaHost, LuaRequest};

/// The Lua state and what belongs to it.
#[derive(Default)]
pub(super) struct LuaSide {
    pub(super) host: Option<LuaHost>,
    pub(super) windows: InfoWindows,
    /// The pointer as the last input gave it, -1 when unknown.
    pub(super) pointer: Option<(i32, i32)>,
    /// The left button is held.
    pub(super) mouse_down: bool,
    /// The display holds the picture of a closed screen until the next
    /// commit.
    pub(super) held: bool,
}

impl Session {
    /// Makes the Lua state when the game embeds a `boot` script, runs it and
    /// loads the custom info windows.
    pub(super) fn start_lua(&mut self) {
        if self.assets.embed("boot").is_none() {
            return;
        }
        let mut host = match LuaHost::new((self.config.width, self.config.height)) {
            Ok(h) => h,
            Err(e) => {
                self.report(format!("lua: {e}"));
                return;
            }
        };
        host.state.achievements = self.achievement_entries();
        self.lua.host = Some(host);
        self.with_lua(|h, c| h.load(c, "boot"));
        let windows = self.with_lua(InfoWindows::load);
        self.lua.windows = windows.unwrap_or_default();
    }

    /// Runs `f` with the Lua state; `None` when the game has none.
    pub(super) fn with_lua<R>(
        &mut self,
        f: impl FnOnce(&mut LuaHost, &mut LuaCtx) -> R,
    ) -> Option<R> {
        let host = self.lua.host.as_mut()?;
        let mut ctx = LuaCtx {
            now_ms: self.now_ms,
            size: (self.config.width, self.config.height),
            assets: self.assets.as_mut(),
            cfg: self.game_cfg.as_ref(),
            vm: &mut self.vm,
            db: &mut self.db,
            options: &mut self.options,
            sound: self.sound.as_mut().map(|s| &mut s.sound),
            ui: self.ui.as_ref(),
            rng: self.rng.as_mut(),
            mouse_down: self.lua.mouse_down,
            unlocked: &self.achievements,
        };
        let r = f(host, &mut ctx);
        self.apply_lua_requests();
        Some(r)
    }

    /// Does what the calls into Lua left for the session.
    pub(super) fn apply_lua_requests(&mut self) {
        let Some(host) = &mut self.lua.host else {
            return;
        };
        for r in std::mem::take(&mut host.state.requests) {
            match r {
                LuaRequest::Report(t) => self.report(t),
                LuaRequest::UnlockAchievement(id) => self.unlock_achievement(&id),
                LuaRequest::RecReplay(name) => self.mark_scene(&name),
            }
        }
    }

    /// Hands the layers as they are now to `DrawObject`.
    pub(super) fn lua_scene(&mut self) {
        if self.lua.host.is_some() {
            let scene = self.current_display();
            if let Some(h) = &mut self.lua.host {
                h.state.scene = scene;
            }
        }
    }

    pub(super) fn lua_dirty(&mut self) {
        if let Some(h) = &mut self.lua.host {
            h.state.dirty = true;
        }
    }

    /// Follows the pointer and the left button for the scripts.
    pub(super) fn lua_input(&mut self, ev: Input) {
        match ev {
            Input::Move(x, y) | Input::RightDown(x, y) => self.lua.pointer = Some((x, y)),
            Input::Down(x, y) => {
                self.lua.pointer = Some((x, y));
                self.lua.mouse_down = true;
            }
            Input::Up(x, y) => {
                self.lua.pointer = Some((x, y));
                self.lua.mouse_down = false;
            }
            _ => {}
        }
    }

    /// The custom info windows over the scene, redrawn and updated once per
    /// frame. They are off while the other windows are hidden.
    pub(super) fn info_window_step(&mut self) {
        if !self.lua.windows.any_shown()
            || self.ui_hidden
            || self.screen_open()
            || self.pmap.is_some()
        {
            return;
        }
        let scene = self.current_display();
        let mut windows = std::mem::take(&mut self.lua.windows);
        self.with_lua(|h, c| windows.frame(h, c, &scene));
        self.lua.windows = windows;
    }

    /// Whether the button shortcut is on; `None` without Lua.
    pub(crate) fn lua_sys_button(&self) -> Option<bool> {
        self.lua.host.as_ref().map(|h| h.state.sys_button)
    }

    pub(crate) fn set_lua_sys_button(&mut self, on: bool) {
        if let Some(h) = &mut self.lua.host {
            h.state.sys_button = on;
        }
    }

    pub(crate) fn info_windows(&self) -> &InfoWindows {
        &self.lua.windows
    }

    pub(crate) fn info_windows_mut(&mut self) -> &mut InfoWindows {
        &mut self.lua.windows
    }

    /// The custom state on the screen, if any (other screens may be over
    /// it).
    pub(crate) fn open_state(&self) -> Option<&str> {
        self.screens.iter().find_map(|s| s.custom_state())
    }

    /// What `StoreCommonData` or `StorePrivateData` writes; empty without
    /// Lua.
    pub fn lua_store(&mut self, func: &str) -> Vec<u8> {
        self.with_lua(|h, c| h.store(c, func)).unwrap_or_default()
    }

    /// Gives `RestoreCommonData` or `RestorePrivateData` what was stored.
    pub fn lua_restore(&mut self, func: &str, bytes: &[u8]) {
        self.with_lua(|h, c| h.restore(c, func, bytes));
        self.lua_dirty();
    }

    /// What the last `print` calls of the scripts wrote.
    pub fn lua_log(&self) -> &[String] {
        self.lua.host.as_ref().map_or(&[], |h| &h.state.log)
    }
}

#[cfg(test)]
impl Session {
    pub(crate) fn with_lua_for_test(&mut self, code: &str) {
        self.with_lua(|h, c| h.run(c, code));
    }
}
