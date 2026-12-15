//! Input as a window delivers it: a left press, a key press. A window has
//! no idea what the script waits for, so these decide between the game
//! menu, a choice, the map and a plain click for the script.

use super::*;
use crate::screens::{Input, KeyCode};

impl Session {
    /// The left button went down at a screen point. With a screen open the
    /// screen gets it; else a press on a button of the game menu does its
    /// action, a press on a choice picks it, a press on a map icon ends the
    /// map phase, and any other press is a click for the script.
    pub fn left_down(&mut self, x: i32, y: i32) {
        if self.screen_open() {
            self.input(Input::Down(x, y));
            return;
        }
        if self.menu_input(Input::Down(x, y)) {
            self.apply_tall_view();
            return;
        }
        if self.chord_skip() {
            return;
        }
        match self.wait {
            Wait::Select => {
                self.select_input(Input::Down(x, y));
                if let Some(k) = self.choice_at(x, y) {
                    self.choose(k);
                }
            }
            Wait::Map => self.map_input(Input::Down(x, y)),
            _ => {
                self.click();
            }
        }
    }

    /// The left button went up.
    pub fn left_up(&mut self, x: i32, y: i32) {
        self.input(Input::Up(x, y));
    }

    /// A key went down. Enter and Space are a click for the script when no
    /// screen is open; every other key goes to [`Session::input`].
    pub fn key_down(&mut self, key: KeyCode) {
        let advance = matches!(key, KeyCode::Enter | KeyCode::Space);
        if advance && !self.screen_open() && self.wait != Wait::Select && self.wait != Wait::Map {
            self.click();
        } else {
            self.input(Input::Key(key));
        }
    }
}
