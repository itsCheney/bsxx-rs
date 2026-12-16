//! Hiding the windows (the right button and Tab), and the status screen's
//! ways in (F6, the game menu's status button).

use super::*;
use crate::screens::KeyCode;

/// Windows virtual key code of F6.
pub const KEY_F6: u32 = 0x75;

impl Session {
    /// Whether the windows are hidden until the next click.
    pub fn windows_hidden(&self) -> bool {
        self.ui_hidden
    }

    /// Shows the windows again when they are hidden; returns whether they
    /// were.
    pub(super) fn show_windows(&mut self) -> bool {
        std::mem::replace(&mut self.ui_hidden, false)
    }

    /// Whether a hide or show of the windows is possible now: the engine
    /// stands at a message, a choice or the map, no screen is open and no
    /// layer action runs (Read).
    fn hide_allowed(&self) -> bool {
        self.screens.is_empty()
            && self.pmap.is_none()
            && self.replay.is_none()
            && !self.tasks.running()
            && matches!(self.wait, Wait::Message | Wait::Select | Wait::Map)
    }

    /// The right button or Tab with no screen open. At a message or a
    /// choice or the map it hides the windows, or shows them when they are
    /// hidden (Read). At a message it first clears skip, and when auto was
    /// on it clears that too and stops there, with the windows left as they
    /// are (Read); a choice and the map do not look at auto or skip.
    /// Returns whether the event was used.
    pub(super) fn hide_toggle(&mut self) -> bool {
        if !self.hide_allowed() {
            return false;
        }
        if self.wait == Wait::Message {
            self.skip = false;
            if self.auto {
                self.auto = false;
                self.auto_deadline = None;
                return true;
            }
        }
        self.ui_hidden = !self.ui_hidden;
        true
    }

    /// Whether the status screen may be opened now by the player. The
    /// gates are the dress screen's, and a museum scene replay refuses it
    /// whatever the cfg says (Read).
    pub fn status_allowed(&self) -> bool {
        self.replay.is_none()
            && self.screens.is_empty()
            && !self.quit
            && !self.tasks.running()
            && self.transition.is_none()
            && self.menu_idle()
    }

    /// Opens the status screen (F6, the game menu's button). Returns
    /// whether the key or button was taken. When the game names no layout
    /// file for it, or the file is not there, the engine opens nothing, but
    /// it has already stopped auto and skip and hidden the windows, so that
    /// is what happens here: the next click shows them again (Read: the
    /// screen is registered at start whether or not its layout file exists,
    /// and the open routine stops auto and skip, hides the windows and plays
    /// `done` before the screen reads the layout).
    pub fn open_status(&mut self) -> bool {
        if !self.status_allowed() {
            return false;
        }
        if self.open_named("open status") {
            return true;
        }
        self.auto = false;
        self.skip = false;
        self.auto_deadline = None;
        self.ui_hidden = true;
        self.report("status screen: the layout is not available");
        true
    }

    /// Keys the session itself reacts to when no screen is open: F6 opens
    /// the status screen. Returns whether the key was used.
    pub(super) fn status_key(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Other(KEY_F6) => {
                let on = self.open_status();
                if on {
                    self.play_sys("done");
                }
                on
            }
            _ => false,
        }
    }
}
