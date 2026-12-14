//! The session side of the dress feature: the ways in (F7, the game menu's
//! dress button, the digit keys), the gates they share, and the rebuild of
//! all character pictures after the dress state changed.

use super::*;
use crate::screens::button::ButtonObject;
use crate::screens::KeyCode;

/// Windows virtual key code of F7.
pub const KEY_F7: u32 = 0x76;
/// Windows virtual key code of the digit `0`.
const KEY_DIGIT_0: u32 = 0x30;

impl Session {
    /// Whether the dress screen may be opened now by the player: no screen
    /// is open (so not from the title), no layer action or transition is
    /// running, and the engine is in the normal, choice or map state.
    pub fn dress_allowed(&self) -> bool {
        let Some(sec) = self.game_cfg().and_then(|c| c.section("dress screen")) else {
            return false;
        };
        // While a museum scene replays the screen only works when the game
        // says so (Read: `enable in replay mode`).
        let replay_ok = self.replay.is_none() || sec.int("enable in replay mode").unwrap_or(0) != 0;
        replay_ok
            && self.screens.is_empty()
            && !self.quit
            && !self.tasks.running()
            && self.transition.is_none()
    }

    /// Opens the dress screen if the gates allow it; returns whether it did.
    pub fn open_dress(&mut self) -> bool {
        self.dress_allowed() && self.open_named("open dress")
    }

    /// Keys outside the screens: F7 opens the dress screen; a digit key sets
    /// the global stage (0 off, d = stage d-1) in normal play, when the digit
    /// is within the number of stages. Returns whether the key was used.
    pub(super) fn dress_key(&mut self, code: u32) -> bool {
        if code == KEY_F7 {
            return self.open_dress();
        }
        let Some(d) = code
            .checked_sub(KEY_DIGIT_0)
            .filter(|&d| d <= 9 && d <= self.config.outfit_stages)
        else {
            return false;
        };
        if self.map.is_some()
            || self.wait == Wait::Select
            || self.options.dress.is_empty()
            || self.options.dress.global == d
        {
            return false;
        }
        self.options.dress.global = d;
        self.reload_bustups();
        true
    }

    /// The `dress` button of the game menu (`[system button] dress`): its
    /// picture name and its place on the screen. The place is given from the
    /// menu window when `[game menu] sync button pos` is on.
    fn dress_button(&mut self) -> Option<ButtonObject> {
        if !self.windows[1] {
            return None;
        }
        let cfg = self.game_cfg()?;
        let sec = cfg.section("system button")?;
        let f = sec.list("dress");
        let pos = sec.int_list("dress");
        let name = f.first().filter(|n| !n.is_empty())?.to_string();
        let (mut x, mut y) = (
            pos.get(2).copied().flatten()?,
            pos.get(3).copied().flatten()?,
        );
        let menu = cfg.section("game menu");
        if menu.and_then(|m| m.int("sync button pos")) == Some(1) {
            let at = menu.map(|m| m.int_list("base pos")).unwrap_or_default();
            x += at.first().copied().flatten().unwrap_or(0);
            y += at.get(1).copied().flatten().unwrap_or(0);
        }
        ButtonObject::load(self.assets.as_mut(), &name, x as i32, y as i32)
    }

    /// A press or release of the left button while no screen is open: the
    /// game menu's dress button fires on the release over the button the
    /// press began on.
    pub(super) fn menu_pointer(&mut self, ev: Input) {
        let (down, x, y) = match ev {
            Input::Down(x, y) => (true, x, y),
            Input::Up(x, y) => (false, x, y),
            _ => return,
        };
        let hit = self.dress_button().is_some_and(|b| b.contains(x, y));
        if down {
            self.menu_press = hit;
        } else if std::mem::take(&mut self.menu_press) && hit {
            self.open_dress();
        }
    }

    /// Builds every character picture again from its name: the layers and
    /// the committed copy, so the new dress stage shows at once. Hidden
    /// layers stay hidden.
    pub fn reload_bustups(&mut self) {
        for pos in 0..self.layers.slots.len() {
            let s = &self.layers.slots[pos];
            if s.is_free() || s.kind != 3 || !crate::bustup::is_bustup_name(&s.name) {
                continue;
            }
            let (name, state) = (s.name.clone(), s.state);
            self.set_picture(pos, &name);
            if state == State::Hidden && self.layers.slots[pos].state == State::Visible {
                self.layers.slots[pos].state = State::Hidden;
            }
        }
        for i in 0..self.committed.len() {
            let c = &self.committed[i];
            if c.kind != 3 || !crate::bustup::is_bustup_name(&c.name) {
                continue;
            }
            let (id, name) = (c.id, c.name.clone());
            let same = self
                .layers
                .slots
                .iter()
                .find(|l| l.id == id && l.name == name)
                .map(|l| (l.picture.clone(), l.blink.clone()));
            let (picture, blink) = match same {
                Some(v) => v,
                None => match self.fetch_bustup(&name) {
                    Some(b) => (Some(Rc::new(b.render(0))), None),
                    None => (None, None),
                },
            };
            let c = &mut self.committed[i];
            c.picture = picture;
            c.blink = blink;
        }
        self.recompose();
    }

    /// Does what the dress screen asked for during an input or a frame.
    pub(super) fn dress_after(&mut self) {
        if self.options.dress.take_reload() {
            self.reload_bustups();
        }
    }

    /// The key a screen-less session reacts to; true when it was used.
    pub(super) fn plain_key(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Other(code) => self.dress_key(code),
            _ => false,
        }
    }
}
