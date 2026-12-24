//! The buttons of the game menu (`[system button]`): the frames they show
//! and what a click on them does. The pictures and places come from
//! `windows::Windows`; this side owns the pointer state.
//!
//! The screens a button opens are the ones the runtime has (save, load,
//! config, backlog, dress, status).

use super::*;
use crate::screens::config::{FX_ALL, FX_CUTIN};

/// How long the lamp of a used button stays lit.
const LAMP_MS: u64 = 1000;

/// Pointer state of the game menu.
#[derive(Default)]
pub(super) struct MenuState {
    /// The button under the pointer.
    hover: Option<usize>,
    /// The last place of the pointer.
    pointer: (i32, i32),
    /// The button the left press began on.
    press: Option<usize>,
    /// Buttons that show the fired frame until the time.
    lit: Vec<(usize, u64)>,
    /// The voices the voice button plays again (those of the last message).
    pub(super) voice: Vec<String>,
    /// The variables of the information window (day count, time of day),
    /// looked up once.
    info_vars: std::cell::OnceCell<(Option<map::Var>, Option<map::Var>)>,
    /// The variables of the message window's counters.
    counter_vars: std::cell::OnceCell<Vec<Option<map::Var>>>,
    /// Windows that went away because the pointer left their area.
    away: [bool; 4],
    /// When each window last came back.
    back_ms: [u64; 4],
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Skip,
    Voice,
    QuickSave,
    QuickLoad,
    Save,
    Load,
    Config,
    Status,
    Log,
    Dress,
    Auto,
    CutIn,
    Hold,
    /// A view preset: 0 face, 1 bust, 2 hip.
    View(u32),
    /// A button the runtime has no use for (`fire`, `sp strip`).
    Other,
}

fn action(key: &str) -> Action {
    match key {
        "skip" => Action::Skip,
        "voice" => Action::Voice,
        "quick save" => Action::QuickSave,
        "quick load" => Action::QuickLoad,
        "save" => Action::Save,
        "load" => Action::Load,
        "config" => Action::Config,
        "status" => Action::Status,
        "log" => Action::Log,
        "dress" => Action::Dress,
        "auto ex" => Action::Auto,
        "cut in" => Action::CutIn,
        "hold menu" => Action::Hold,
        "view up" => Action::View(0),
        "view middle" => Action::View(1),
        "view down" => Action::View(2),
        _ => Action::Other,
    }
}

impl Session {
    fn button_action(&self, i: usize) -> Action {
        self.ui
            .as_ref()
            .and_then(|ui| ui.buttons().get(i))
            .map_or(Action::Other, |b| action(&b.key))
    }

    /// The button under a screen point. Only buttons of windows that are on
    /// count, and none while a screen is open.
    fn button_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.screens.is_empty() || self.ui_hidden {
            return None;
        }
        let ui = self.ui.as_ref()?;
        ui.buttons()
            .iter()
            .enumerate()
            .rev()
            .find(|(_, b)| b.window().is_some_and(|w| self.window_seen(w)) && b.hit(x, y))
            .map(|(i, _)| i)
    }

    /// Whether a screen point is on a button of the game menu. A host that
    /// also advances the script on a click can skip that click when this
    /// is true.
    pub fn menu_hit(&self, x: i32, y: i32) -> bool {
        self.button_at(x, y).is_some()
    }

    /// The states in which the screens of the menu may open: the engine
    /// stands at a message, a choice or the map.
    pub(super) fn menu_idle(&self) -> bool {
        matches!(self.wait, Wait::Message | Wait::Select | Wait::Map)
    }

    /// Whether a click on the button does anything now. The open gates of
    /// the screens are read (the engine opens them at a message, a choice
    /// or the map, and in a few other modes that are not modelled). The
    /// frame a button shows is a separate rule, see `button_disabled`.
    fn button_usable(&self, action: Action) -> bool {
        if !self.screens.is_empty() {
            return false;
        }
        let replay = self.replay.is_some();
        match action {
            // Skip starts at a message wait with the windows shown; once
            // it runs the button stays usable, as the way to stop it.
            Action::Skip => self.skip || (self.wait == Wait::Message && !self.ui_hidden),
            Action::Voice => !self.menu.voice.is_empty() && self.sound.is_some(),
            Action::QuickSave | Action::Save => self.menu_idle() && !replay,
            Action::QuickLoad => self.menu_idle() && !replay && self.has_quick_save(),
            Action::Load => self.menu_idle() && !replay,
            Action::Config | Action::Log => self.menu_idle(),
            Action::Status => self.status_allowed(),
            Action::Dress => self.dress_allowed(),
            Action::Auto | Action::CutIn | Action::Hold | Action::View(_) => true,
            Action::Other => false,
        }
    }

    /// Whether the button shows its disabled frame (Read: each button class
    /// has its own rule). Skip, auto and voice are disabled only at a choice
    /// and at the custom map, whatever the message state. Quick save, quick
    /// load, save, load and status are disabled while a museum scene
    /// replays, and so is dress unless `[dress screen] enable in replay
    /// mode` is set. The other buttons never show it.
    fn button_disabled(&self, action: Action) -> bool {
        if !self.screens.is_empty() {
            return true;
        }
        let replay = self.replay.is_some();
        match action {
            Action::Skip | Action::Auto | Action::Voice => {
                matches!(self.wait, Wait::Select | Wait::Map)
            }
            Action::QuickSave
            | Action::QuickLoad
            | Action::Save
            | Action::Load
            | Action::Status => replay,
            Action::Dress => replay && !self.dress_in_replay(),
            _ => false,
        }
    }

    /// Whether the window is on and not away.
    pub(super) fn window_seen(&self, w: usize) -> bool {
        self.windows[w] && !self.menu.away[w]
    }

    /// One frame of the windows that hide by themselves (Read): with its
    /// hold switch off a window goes once the pointer is outside `show
    /// area` and `auto hide` ms have passed since it came back. The pointer
    /// in the area brings it back at once, whatever the switch says.
    pub(super) fn auto_hide_step(&mut self) {
        let Some(ui) = &self.ui else { return };
        let (x, y) = self.menu.pointer;
        for w in 1..4 {
            if !self.windows[w] {
                continue;
            }
            let c = ui.cfg.auto_hide(w);
            if c.contains(x, y) {
                if std::mem::take(&mut self.menu.away[w]) {
                    self.menu.back_ms[w] = self.now_ms;
                }
            } else if !self.options.hold[w]
                && self.now_ms.saturating_sub(self.menu.back_ms[w]) >= c.after_ms as u64
            {
                self.menu.away[w] = true;
            }
        }
    }

    /// The windows as the hold switches of a loaded `common.dat` leave
    /// them: one without hold starts away (Read).
    pub(crate) fn holds_loaded(&mut self) {
        self.menu.away = self.options.hold.map(|on| !on);
    }

    /// The values of the message window's counters, None for one whose
    /// effect switch is off.
    pub(super) fn counter_values(&self) -> Vec<Option<i32>> {
        let Some(ui) = &self.ui else {
            return Vec::new();
        };
        let list = &ui.cfg.message.counters;
        let vars = self
            .menu
            .counter_vars
            .get_or_init(|| list.iter().map(|c| self.find_var(&c.variable)).collect());
        let fx = self.options.effects;
        let on = |bit: u32| fx & FX_ALL != 0 && fx & bit != 0;
        list.iter()
            .zip(vars)
            .map(|(c, v)| v.filter(|_| on(c.effect)).and_then(|v| self.var_get(v)))
            .collect()
    }

    /// The frames of the system buttons (0 normal, 1 hover, 2 fired or on,
    /// 3 disabled), in the order of `Windows::buttons`.
    pub(crate) fn menu_frames(&self) -> Vec<u8> {
        let Some(ui) = &self.ui else {
            return Vec::new();
        };
        (0..ui.buttons().len())
            .map(|i| {
                let a = self.button_action(i);
                if self.button_disabled(a) {
                    return 3;
                }
                let on = match a {
                    Action::Skip => self.skip,
                    // Read: frame 2 while a voice plays.
                    Action::Voice => self
                        .sound
                        .as_ref()
                        .is_some_and(|s| s.sound.voices_playing()),
                    Action::Auto => self.auto,
                    Action::View(n) => self.options.dress.view[1] == n,
                    _ => false,
                };
                let lit = self
                    .menu
                    .lit
                    .iter()
                    .any(|&(b, until)| b == i && self.now_ms < until);
                let pressed = self.menu.press == Some(i) && self.menu.hover == Some(i);
                if on || lit || pressed {
                    2
                } else if self.menu.hover == Some(i) {
                    1
                } else {
                    0
                }
            })
            .collect()
    }

    /// The day count and the time of day the information window shows: the
    /// variables its cfg names.
    pub(super) fn info_values(&self) -> (Option<i32>, Option<i32>) {
        let Some(ui) = &self.ui else {
            return (None, None);
        };
        let (day, time) = self.menu.info_vars.get_or_init(|| {
            let c = &ui.cfg.info_extra;
            let find = |n: &Option<String>| n.as_deref().and_then(|n| self.find_var(n));
            (find(&c.date_var), find(&c.time_var))
        });
        (
            day.and_then(|v| self.var_get(v)),
            time.and_then(|v| self.var_get(v)),
        )
    }

    /// The frames of the auto and cut-in lamps.
    pub(crate) fn menu_lamps(&self) -> [u8; 2] {
        [
            u8::from(self.auto),
            u8::from(self.options.effects & (FX_ALL | FX_CUTIN) == (FX_ALL | FX_CUTIN)),
        ]
    }

    pub(super) fn play_sys(&mut self, name: &str) {
        if let Some(side) = &mut self.sound {
            side.sound.sound_play(name, 0);
        }
    }

    /// The pointer or the left button moved over the menu. Returns whether
    /// a button took the event (a press on a button must not reach the
    /// map or the script).
    pub(super) fn menu_input(&mut self, ev: Input) -> bool {
        if let Input::Move(x, y) | Input::Down(x, y) = ev {
            self.menu.pointer = (x, y);
            self.auto_hide_step();
        }
        match ev {
            Input::Move(x, y) => {
                let at = self.button_at(x, y);
                let usable = at.is_some_and(|i| self.button_usable(self.button_action(i)));
                let at = at.filter(|_| usable);
                if at.is_some() && at != self.menu.hover {
                    self.play_sys("check");
                }
                self.menu.hover = at;
                false
            }
            Input::Down(x, y) => {
                let at = self.button_at(x, y);
                self.menu.hover = at.filter(|&i| self.button_usable(self.button_action(i)));
                self.menu.press = at;
                match at {
                    Some(i) => {
                        self.fire(i);
                        true
                    }
                    None => false,
                }
            }
            Input::Up(..) => self.menu.press.take().is_some(),
            _ => false,
        }
    }

    /// A button was pressed and released: do its action, and light its lamp.
    fn fire(&mut self, i: usize) {
        let a = self.button_action(i);
        let window = self.ui.as_ref().and_then(|ui| ui.buttons()[i].window());
        if self.run_action(a, window) {
            self.menu
                .lit
                .retain(|&(b, until)| b != i && until > self.now_ms);
            if matches!(a, Action::QuickSave | Action::QuickLoad | Action::Voice) {
                self.menu.lit.push((i, self.now_ms + LAMP_MS));
            }
        }
    }

    /// Does an action of a button in `window` (None: the game menu), with
    /// the sound of a taken or refused click. Returns whether it was taken.
    fn run_action(&mut self, a: Action, window: Option<usize>) -> bool {
        if !self.button_usable(a) {
            self.play_sys("cancel");
            return false;
        }
        let done = match a {
            Action::Skip => self.skip_button(),
            Action::Voice => {
                let names = self.menu.voice.clone();
                let cfg = self.game_cfg.as_ref();
                if let Some(side) = &mut self.sound {
                    side.sound.stop_voices();
                    for n in &names {
                        let who = crate::screens::config::voice_speaker(cfg, n);
                        side.sound.voice_play(n, who);
                    }
                }
                true
            }
            Action::QuickSave => self.menu_quick_save(),
            Action::QuickLoad => match self.quick_load() {
                Ok(()) => true,
                Err(e) => {
                    self.report(format!("quick load: {e}"));
                    false
                }
            },
            Action::Save => self.open_named("open save"),
            Action::Load => self.open_named("open load"),
            Action::Config => self.open_named("open config"),
            Action::Log => self.open_named("open backlog"),
            Action::Dress => self.open_dress(),
            Action::Status => self.open_status(),
            Action::Auto => {
                self.auto = !self.auto;
                if self.auto {
                    self.skip = false;
                    self.set_auto_deadline();
                } else {
                    self.auto_deadline = None;
                }
                true
            }
            Action::CutIn => {
                self.options.effects ^= FX_CUTIN;
                true
            }
            Action::Hold => {
                // The switch of the window the button sits in.
                let hold = &mut self.options.hold[window.unwrap_or(1)];
                *hold = !*hold;
                true
            }
            Action::View(n) => {
                // The view preset the dress screen also edits; moving the
                // character picture by it is not done.
                self.options.dress.view[1] = n;
                true
            }
            Action::Other => false,
        };
        self.play_sys(if done { "done" } else { "cancel" });
        done
    }

    /// Whether the game menu has the button with this `[system button]` key
    /// (`skip`, `auto ex`, `quick save`, `log` and so on).
    pub fn has_command(&self, key: &str) -> bool {
        self.ui
            .as_ref()
            .is_some_and(|ui| ui.buttons().iter().any(|b| b.key == key))
    }

    /// Whether [`Session::command`] would do anything now.
    pub fn command_usable(&self, key: &str) -> bool {
        self.has_command(key) && self.button_usable(action(key))
    }

    /// Does what a click on that button of the game menu does, for a host
    /// with buttons of its own. Returns whether it was taken.
    pub fn command(&mut self, key: &str) -> bool {
        self.has_command(key) && self.run_action(action(key), None)
    }

    /// Whether skip runs.
    pub fn skipping(&self) -> bool {
        self.skip
    }

    /// Whether auto mode is on.
    pub fn auto_on(&self) -> bool {
        self.auto
    }

    /// Saves the quick slot with a thumbnail of the screen.
    fn menu_quick_save(&mut self) -> bool {
        if self.options.save_dir.is_none() {
            self.report("quick save: the save folder is not set");
            return false;
        }
        let size = crate::screens::saveload::thumbnail_size(
            self.game_cfg(),
            (self.config.width, self.config.height),
        );
        let scene = self.thumbnail_scene();
        let thumbnail = crate::screens::saveload::make_thumbnail(&scene, size);
        match self.quick_save(thumbnail) {
            Ok(()) => true,
            Err(e) => {
                self.report(format!("quick save: {e}"));
                false
            }
        }
    }
}
