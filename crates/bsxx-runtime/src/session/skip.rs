//! Skip: how it starts (the Ctrl key, the game menu button, both mouse
//! buttons), what stops it (a click, the right button, unread text, a
//! choice) and the read flags it depends on. The voices of a message are
//! started here too.

use super::*;

/// What the session keeps for skip.
#[derive(Default)]
pub(super) struct SkipState {
    /// One byte per message: 1 once it was shown (the common file keeps
    /// them).
    pub read: Vec<u8>,
    /// Whether the message on screen was read before it was shown.
    pub cur_read: bool,
    /// Skip was started by Ctrl or by both mouse buttons, so it lasts only
    /// while they are held.
    pub by_hold: bool,
    pub ctrl: bool,
    pub left: bool,
    pub right: bool,
    /// Skip and auto as they were when a choice opened; they come back
    /// when it is answered (unless `cease skip` is on).
    pub saved: Option<(bool, bool)>,
}

impl Session {
    /// Whether the message was shown before.
    pub fn message_read(&self, index: usize) -> bool {
        self.sk.read.get(index).is_some_and(|&b| b != 0)
    }

    /// The read flags, one byte per message (what `common.dat` keeps).
    pub fn read_flags(&self) -> &[u8] {
        &self.sk.read
    }

    pub fn set_read_flags(&mut self, flags: &[u8]) {
        self.sk.read = flags.to_vec();
    }

    /// Skip off (and the hold that kept it on).
    pub(super) fn stop_skip(&mut self) {
        self.skip = false;
        self.sk.by_hold = false;
    }

    /// The message opcode is about to show message `index`: unread text
    /// stops skip unless the user allowed skipping it or skip is held with
    /// Ctrl (the switch only limits the skip button; Guess, see
    /// docs/guesses.md), and the message counts as read afterwards (Read).
    pub(super) fn note_message(&mut self, index: usize) {
        let was = self.message_read(index);
        self.sk.cur_read = was;
        if self.skip && !was && !self.options.skip_unread && !self.sk.by_hold && !self.sk.ctrl {
            self.stop_skip();
        }
        if self.sk.read.len() <= index {
            self.sk.read.resize(index + 1, 0);
        }
        self.sk.read[index] = 1;
    }

    /// Whether skip may start at the message that waits now: the text is
    /// read or `skip unread` is on, for the button (Read); a held start
    /// (Ctrl, the mouse chord) always may (Guess).
    fn skip_may_start(&self, held: bool) -> bool {
        held || self.options.skip_unread || self.sk.cur_read
    }

    /// Starts skip at a message wait: the message ends and the voices
    /// stop. `held` ties it to Ctrl or the mouse buttons.
    fn start_skip(&mut self, held: bool) {
        self.skip = true;
        self.sk.by_hold = held;
        if let Some(side) = &mut self.sound {
            side.sound.stop_voices();
        }
        self.end_wait();
    }

    /// The game menu's skip button, or its refusal. Starting needs a
    /// message wait with the windows shown and auto off; pressing it while
    /// skip runs stops skip.
    pub(super) fn skip_button(&mut self) -> bool {
        if self.skip {
            self.stop_skip();
            return true;
        }
        if self.wait != Wait::Message
            || self.auto
            || self.ui_hidden
            || self.ui_revealing()
            || !self.skip_may_start(false)
        {
            return false;
        }
        self.start_skip(false);
        true
    }

    /// Ctrl went down (every key repeat too) or up. Down starts skip at a
    /// message wait; it lasts while Ctrl is held (Read).
    pub fn set_ctrl(&mut self, down: bool) {
        self.sk.ctrl = down;
        if !down || self.skip || !self.screens.is_empty() {
            return;
        }
        self.try_hold_skip();
    }

    /// The mouse buttons that are held now. A left press while the right
    /// button is down starts skip like Ctrl; both held keep it going.
    pub fn set_buttons(&mut self, left: bool, right: bool) {
        self.sk.left = left;
        self.sk.right = right;
    }

    fn try_hold_skip(&mut self) {
        if self.skip || self.wait != Wait::Message || self.replay.is_some() {
            return;
        }
        // Read: the windows come back first, and a message still being
        // shown is finished.
        self.show_windows();
        if self.ui_revealing() {
            if let Some(ui) = &mut self.ui {
                ui.flush(self.now_ms);
            }
        }
        if self.skip_may_start(true) {
            self.start_skip(true);
        }
    }

    /// A left press with the right button held (Read: skip starts).
    pub(super) fn chord_skip(&mut self) -> bool {
        if !self.options.hero.mouse_chords
            || !self.sk.right
            || self.skip
            || self.wait != Wait::Message
        {
            return false;
        }
        self.try_hold_skip();
        self.skip
    }

    /// Every frame: skip that was started by a held key stops when Ctrl and
    /// the mouse buttons are let go (Read).
    pub(super) fn skip_poll(&mut self) {
        if self.skip && self.sk.by_hold && !self.sk.ctrl && !(self.sk.left && self.sk.right) {
            self.stop_skip();
        }
    }

    /// A click or the right button while the script runs (skip, a timed
    /// wait): stops skip and auto (Read). Returns whether either was on.
    pub(super) fn stop_running_skip(&mut self) -> bool {
        let on = self.skip || self.auto;
        self.stop_skip();
        self.auto = false;
        self.auto_deadline = None;
        on
    }

    /// A choice opens: skip and auto stop, and come back after the answer
    /// unless `cease skip` is on (Read).
    pub(crate) fn choice_opens(&mut self) {
        let skip = self.skip && !self.options.cease_skip;
        self.sk.saved = Some((skip, self.auto));
        self.stop_skip();
        self.auto = false;
        self.auto_deadline = None;
    }

    /// The wheel turned down with no screen: shows hidden windows, or goes
    /// on at a finished message (a message still being shown is finished
    /// first) while neither skip nor auto runs (Read).
    pub(super) fn wheel_down(&mut self) {
        if !matches!(self.wait, Wait::Message | Wait::Select | Wait::Map) {
            return;
        }
        if self.skip || self.auto {
            return;
        }
        if self.show_windows() {
            return;
        }
        if self.wait == Wait::Message {
            if self.ui_revealing() {
                // The first notch only shows all of the text (a click
                // during the reveal); the next one goes on.
                if let Some(ui) = &mut self.ui {
                    ui.flush(self.now_ms);
                }
            } else {
                self.end_wait();
            }
        }
    }

    /// Starts the voices of a message and returns the longest length in
    /// milliseconds. Nothing stops here (Read: the voices of the message
    /// before stop when that message ends, or are replaced by a voice with
    /// the same name prefix); while skipping nothing plays (Read: the
    /// manager is told to skip).
    pub(super) fn start_voices(&mut self, voices: &[String]) -> u64 {
        let skip = self.skip;
        let cfg = self.game_cfg.as_ref();
        let Some(side) = &mut self.sound else {
            return 0;
        };
        let mut longest = 0;
        for v in voices {
            longest = longest.max(side.sound.voice_length_ms(v).map_or(0, u64::from));
            if !skip {
                let who = crate::screens::config::voice_speaker(cfg, v);
                side.sound.voice_play(v, who);
            }
        }
        self.menu.voice = voices.to_vec();
        longest
    }
}
