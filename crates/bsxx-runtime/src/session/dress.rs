//! The session side of the dress feature: the ways in (F7, the game menu's
//! dress button, the digit keys), the gates they share, and the rebuild of
//! all character pictures after the dress state changed.

use super::*;
use crate::screens::KeyCode;
use bsxx_format::cfg::Config as GameConfig;
use std::collections::HashMap;

/// Windows virtual key code of F7.
pub const KEY_F7: u32 = 0x76;
/// Windows virtual key code of the digit `0`.
const KEY_DIGIT_0: u32 = 0x30;

impl Session {
    /// Whether the game lets the dress screen work while a museum scene
    /// replays (Read: `[dress screen] enable in replay mode`).
    pub(super) fn dress_in_replay(&self) -> bool {
        self.game_cfg()
            .and_then(|c| c.section("dress screen"))
            .is_some_and(|sec| sec.int("enable in replay mode").unwrap_or(0) != 0)
    }

    /// Whether the dress screen may be opened now by the player: no screen
    /// is open (so not from the title), no layer action or transition is
    /// running, and the engine is in the normal, choice or map state.
    pub fn dress_allowed(&self) -> bool {
        if self
            .game_cfg()
            .and_then(|c| c.section("dress screen"))
            .is_none()
        {
            return false;
        }
        // While a museum scene replays the screen only works when the game
        // says so (Read: `enable in replay mode`).
        let replay_ok = self.replay.is_none() || self.dress_in_replay();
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
            || self.pmap.is_some()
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
                    Some(b) => (
                        Some(Rc::new(b.render_tinted(0, self.colour.active()))),
                        None,
                    ),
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
        self.apply_tall_view();
    }

    /// The free-sight settings the tall pictures need: whether the mode is
    /// on, the three default top positions (face, bust, hip) and the ones
    /// of single characters.
    pub(super) fn tall_cfg(&self) -> Option<TallCfg> {
        TallCfg::from_cfg(self.game_cfg())
    }

    /// See [`TallCfg::shift`].
    pub(super) fn tall_shift(
        &self,
        fixed: Option<&TallCfg>,
        kind: u32,
        name: &str,
        first: (u32, i32),
    ) -> i32 {
        fixed.map_or(0, |f| {
            let screen_h = self.config.height as i32;
            f.shift(kind, name, first, screen_h, self.options.dress.view)
        })
    }

    /// Sets the view shift of the tall character pictures of the layers
    /// and of the last commit, and draws the scene again when one moved.
    pub(crate) fn apply_tall_view(&mut self) {
        let fixed = self.tall_cfg();
        let mut changed = false;
        for i in 0..self.layers.slots.len() {
            let s = &self.layers.slots[i];
            let h = first_part(s.picture.as_deref());
            let v = self.tall_shift(fixed.as_ref(), s.kind, &s.name, h);
            if self.layers.slots[i].view_y != v {
                self.layers.slots[i].view_y = v;
                changed |= self.layers.slots[i].is_drawn();
            }
        }
        for i in 0..self.committed.len() {
            let s = &self.committed[i];
            let h = first_part(s.picture.as_deref());
            let v = self.tall_shift(fixed.as_ref(), s.kind, &s.name, h);
            if self.committed[i].view_y != v {
                self.committed[i].view_y = v;
                changed |= self.committed[i].is_drawn();
            }
        }
        if changed {
            self.recompose();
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

/// The `[free-sight screen]` positions the tall pictures use.
#[derive(Clone, Debug)]
pub(crate) struct TallCfg {
    default: [i32; 3],
    per: HashMap<(u32, char), [i32; 3]>,
}

/// Height and y offset of the first part of a picture, which is what the
/// original's tall picture shift looks at.
pub(crate) fn first_part(p: Option<&crate::picture::Picture>) -> (u32, i32) {
    p.and_then(|p| p.first())
        .map_or((0, 0), |p| (p.height, p.y))
}

impl TallCfg {
    pub(crate) fn from_cfg(cfg: Option<&GameConfig>) -> Option<TallCfg> {
        let sec = cfg?.section("free-sight screen")?;
        if sec.int("mode").unwrap_or(0) == 0 {
            return None;
        }
        let triple = |key: &str| -> Option<[i32; 3]> {
            let v = sec.int_list(key);
            if v.is_empty() {
                return None;
            }
            let at = |i: usize| v.get(i).copied().flatten().unwrap_or(0) as i32;
            Some([at(0), at(1), at(2)])
        };
        let mut per = HashMap::new();
        // `pose signature` lists the pose letters that have their own
        // lines, `abc` when it is not set (Read). A line is
        // `fixed position`, the character number (2 digits, 1 to 9) and the
        // letter.
        let letters = sec.get("pose signature").filter(|v| !v.is_empty());
        for no in 1..=9u32 {
            for l in letters.unwrap_or("abc").chars() {
                if !l.is_ascii_lowercase() {
                    break;
                }
                if let Some(t) = triple(&format!("fixed position{no:02}{l}")) {
                    per.insert((no, l), t);
                }
            }
        }
        Some(TallCfg {
            default: triple("fixed position").unwrap_or([0; 3]),
            per,
        })
    }

    /// The vertical shift the view gives a slot. Only character pictures
    /// whose name has `u` as its fifth character (the tall ones) move, and
    /// only when the free-sight mode is on (Read). A preset (0 face, 1 bust,
    /// 2 hip) puts the picture's row `fixed - screen height` at the top of
    /// the screen (Read); the free position `p` (0 to 1) moves the picture
    /// up by `floor((height - screen height) * p)` plus its own y offset
    /// (Read: the original negates the product before it takes the offset
    /// off, so it goes the same way as the presets; the height and the
    /// offset are the first part's).
    pub(crate) fn shift(
        &self,
        kind: u32,
        name: &str,
        first: (u32, i32),
        screen_h: i32,
        view: [u32; 2],
    ) -> i32 {
        if kind != 3 || name.chars().nth(4) != Some('u') {
            return 0;
        }
        // The character number is the 2 digits after `bu` and the pose
        // letter the tenth character; a line of that pair wins over the
        // default (Read).
        let own = name
            .get(2..4)
            .and_then(|n| n.parse::<u32>().ok())
            .zip(name.chars().nth(9))
            .and_then(|k| self.per.get(&k));
        let fixed = *own.unwrap_or(&self.default);
        let [pos, preset] = view;
        match preset {
            0..=2 => screen_h - fixed[preset as usize],
            _ => {
                let p = f32::from_bits(pos).clamp(0.0, 1.0);
                // Read: minus the floor of (height - screen height) * p,
                // minus the picture's own y offset; the height and the
                // offset are the first part's.
                let (h, off_y) = first;
                -(((h as i32 - screen_h) as f32 * p).floor() as i32) - off_y
            }
        }
    }
}
